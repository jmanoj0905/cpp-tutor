# tracelog binary format, version 1

Normative contract between the Valgrind recorder (C writer) and the engine
(Rust reader). A log is one header followed by zero or more records, to end of
file. There is no record count and no trailer; a clean log ends with an `END`
record, but a log cut anywhere (watchdog kill, crash, `MAX_STEPS`) is still
valid up to its last complete record.

## Primitive encodings

- **u8 / u16**: fixed width, little-endian.
- **varint** (unsigned LEB128): 7 bits per byte, least-significant group
  first; bit 7 (`0x80`) set means another byte follows. A `u64` takes 1 to 10
  bytes; the 10th byte, if present, must be `0` or `1`. A varint longer than 10
  bytes, or one that overflows a u64, is corruption. Used for every integer field below unless stated otherwise.
- **zigzag varint**: signed value `v` (as i64) is mapped to
  `(v << 1) ^ (v >> 63)` (arithmetic shift) and written as a varint. Sign
  extend `i32` inputs to i64 first. Decoding: `(u >> 1) ^ -(u & 1)`.
- **bytes**: varint length `n`, then `n` raw bytes. The exe path is UTF-8;
  ERROR messages and STDOUT payloads are arbitrary bytes.
- **u64 LE**: fixed 8 bytes, little-endian (used only for line addresses).

## Header

| field      | encoding | value                                        |
|------------|----------|----------------------------------------------|
| magic      | 4 bytes  | `43 50 54 4C` (`"CPTL"`)                     |
| version    | u16 LE   | `1`                                          |
| arch       | u8       | `1` = amd64, `2` = arm64                     |
| line size  | u8       | `64` (bytes per dirty line)                  |
| load base  | varint   | runtime base of the main executable's mapping: the load bias of a PIE (`ET_DYN`, linked at 0), `0` for a non-PIE; also `0` if the recorder could not find the mapping |
| exe path   | string   | path of the traced executable (varint len + UTF-8) |

A reader must reject a wrong magic (`BadMagic`), a version it does not know,
and a line size other than 64.

## Records

Each record is a 1-byte tag followed by its fields, in order, with no padding
or alignment.

### `STEP` (tag 1)

| field   | encoding      | notes |
|---------|---------------|-------|
| ip      | varint        | address of the instruction/line-start being executed |
| sp      | varint        | stack pointer |
| fp      | varint        | frame pointer |
| line    | zigzag varint | source line (signed, must fit in an i32; 0 or negative = unknown) |
| ret_reg | varint        | return-value register (rax / x0) |
| flags   | varint (<= 255) | bit 0 (`1`) = first instruction of a superblock; bit 1 (`2`) = this step is a return; all other bits are reserved and must be 0 |
| n_lines | varint        | number of dirty lines that follow |
| lines   | n_lines x 136 bytes | see below |

Each dirty line is exactly **136 bytes**, concatenated with no separators:

| offset | size | content |
|--------|------|---------|
| 0      | 8    | `line_addr`: **fixed u64 little-endian** (NOT a varint), 64-byte aligned address of the line |
| 8      | 64   | data bytes of the line after this step |
| 72     | 64   | validity bits (V-bits) for those bytes, one byte per data byte (`0xff` = fully defined, `0x00` = undefined) |

The address is fixed-width on purpose: it makes the whole line payload a flat
array of equal-size records, so the reader borrows it as a single slice and
indexes it with no parsing.

### `ALLOC` (tag 2)

`addr` (varint), `size` (varint), `kind` (varint): `0` malloc, `1` new,
`2` new[], `3` realloc.

### `FREE` (tag 3)

`addr` (varint), `kind` (varint): `0` free, `1` delete, `2` delete[].

### `ERROR` (tag 4)

`kind` (varint), `size` (varint), `addr` (varint), `message` (bytes). The
message is raw bytes and is NOT required to be valid UTF-8; consumers decode it
lossily. `kind` codes: `0` other, `1` invalid read, `2` invalid write,
`3` invalid free, `4` uninitialised value use, `5` mismatched free,
`6` overlap. The message carries the text.

### `STDOUT` (tag 5)

`fd` (varint, <= 255), `bytes` (varint length + raw bytes, not necessarily UTF-8).

### `MAX_STEPS` (tag 6)

No fields. Marks that the step limit was reached.

### `END` (tag 7)

`exit_code` (zigzag varint).

## Field ranges

`kind` (ALLOC, FREE, ERROR), `fd` and `flags` must each fit in a u8; a larger
value is corruption and is never masked. `line` and the `END` exit code must fit
in an i32.

## Truncation and corruption

A reader stops at the first record that is cut short (not enough bytes for its
fields, a varint with no terminator, a length running past end of file) or
corrupt (out-of-range field, reserved flag bit, overlong varint) and reports `truncated() == true`; every
earlier record is delivered intact. An unknown tag is treated the same way,
since nothing after it can be framed. Reaching end of file exactly on a record
boundary is a clean end (`truncated() == false`), whether or not `END` was
seen.
