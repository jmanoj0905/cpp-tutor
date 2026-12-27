# tracelog binary format, versions 1 to 3

A log consists of one header followed by zero or more records. There is
no record count or trailer. A clean log ends with an `END` record. A log
cut anywhere (watchdog kill, crash, `MAX_STEPS`) remains valid through its
last complete record.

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
| version    | u16 LE   | `1` to `3`                                   |
| arch       | u8       | `1` = amd64, `2` = arm64                     |
| line size  | u8       | `64` (bytes per dirty line)                  |
| header flags | u8     | From version 2. Bit 0 is `HDR_NO_VBITS`. All other bits must be zero. |
| load base  | varint   | runtime base of the main executable's mapping (see "Load base" below) |
| exe path   | string   | path of the traced executable (varint len + UTF-8) |

Version 1 has no flags byte: its load base immediately follows the line size
and its lines always carry V-bits. Version 3 is version 2 plus the STEP's
`saved` field. The Docker recorder and the Rust writer both emit version 3,
with V-bits by default.
Reject bad magic, unknown versions, reserved flags and line sizes other than 64.

When `HDR_NO_VBITS` is set, every mapped byte is treated as defined for
replay, including live allocations before their first write. This is a
display convention. The recording cannot diagnose uninitialized reads.
Unmapped and freed bytes remain inaccessible. A range spanning mapped
and unmapped bytes has partial validity.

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
| flags   | varint (<= 255) | bit 0 (`1`) = first instruction of a superblock; bit 1 (`2`) = this step is a return; bit 2 (`4`, from version 3) = `saved` follows; all other bits are reserved and must be 0 |
| saved   | varint        | only with bit 2: the callee-saved register x19 (arm64) or rbx (amd64). Written at the first STEP and whenever it differs from the last STEP's. GCC keeps the address of a local that is returned by value (NRVO) there, so such a local can only be found with it |
| n_lines | varint        | number of dirty lines that follow |
| lines   | n_lines x 136 or 72 bytes | see below |

Dirty lines are consecutive, with no padding. Each is **136 bytes** with
V-bits or **72 bytes** when `HDR_NO_VBITS` is set.

| offset | size | content |
|--------|------|---------|
| 0      | 8    | `line_addr`: **fixed u64 little-endian** (NOT a varint), 64-byte aligned address of the line |
| 8      | 64   | data bytes of the line after this step |
| 72     | 64   | Omitted with `HDR_NO_VBITS`. Otherwise validity bits (V-bits) for those bytes, one byte per data byte (`0xff` = fully defined, `0x00` = undefined) |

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

`exit_code` (zigzag varint): the program's exit status, or `128 + signal`
for a fatal signal. Written once, last. A run that hit `MAX_STEPS` or was
killed by the watchdog has no `END`.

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

## Replay semantics

The log records facts, not a memory image. A reader rebuilds the program's
memory (bytes plus Memcheck validity) at step `i` by replaying, in log
order, everything up to and including STEP `i`:

- **Seed.** Memory starts as the executable's loaded sections (initialised
  globals, `.rodata`) moved by the load bias. Bytes that are never stored to
  are never in the log. Relocations written by `ld.so` are stores, so they
  are in the first STEP.
- **Events before lines.** The ALLOC/FREE events between STEP `i - 1` and
  STEP `i` apply first, then STEP `i`'s dirty lines. A line holds the state
  at its step, after every event before it.
- **ALLOC** marks `[addr, addr + size)` as mapped (undefined with V-bits) and
  records the block. A fresh malloc/new block's bytes do not change, only
  their validity, so the recorder does not dirty them: the event alone says
  so.
- **FREE** marks the block *unaddressable*; it is no longer a live block.
- **realloc** is a FREE of the old block followed by an ALLOC of kind `3`
  for the new one. The bytes it copies (the smaller of the two sizes) are
  written host-side, so those lines are dirtied and arrive in the next STEP
  with their real bytes and validity. calloc's zeroing is dirtied the same
  way.
- **Dirty lines** overwrite the line's 64 data bytes and any recorded validity bytes.
  Unaddressable bytes read as validity `0x00`; a line that is not readable
  by the client at all is logged with zero data and zero validity.
- **Popped stack keeps its pre-pop validity** (the "Dying stack" rule). When
  an epilogue pops a frame, Memcheck makes its bytes unaddressable. If a
  line holding them is logged in the same step window (a store before the
  `ret` dirtied it), its now-unaddressable bytes carry the validity they had
  just before the pop, not `0x00`. So a `return` step shows the returning
  frame as it was. The saved validity is cleared at each STEP.
- **Stack re-marking.** Memcheck re-marks newly allocated stack as undefined
  without any guest store. So at each written STEP the recorder also dirties
  `[sp - redzone, previous step's sp - redzone)` when the stack grew (red
  zone: 128 bytes on amd64, 0 on arm64). At the first STEP, and at one of
  another thread than the last STEP's, it is everything from `sp - redzone`
  to the top of the stack (capped at 256 KiB, for the
  argv/env the core set up).

## STEP writing and `MAX_STEPS`

Every instrumented IMark in user code (in `--source-filename`) counts toward
`MAX_STEPS` (30000 unless `--rec-max-steps` says otherwise). A STEP record is written only when the line, SP or FP
changed since the last STEP, or `flags` is non-zero (a superblock's first
IMark, so loop back-edges are visible, or a return's last IMark): consecutive
IMarks with the same line, SP and FP and flags 0 are one STEP. A change of
`saved` alone does not write one. So the
IMark budget is spent faster than the STEP count grows. When the count
passes the limit, the recorder writes `MAX_STEPS`, flushes and exits 0, with no
`END`.

## Load base

The header's load base is the runtime address of the main executable's
offset-0 client mapping. For a PIE (`ET_DYN`, linked at 0) it is the load
bias: add it to every DWARF and symbol address. For a non-PIE it is `0`.
It is also `0` if the recorder could not find the mapping; a reader then
infers the bias of a PIE from the first STEP ips (which are all in user
code).

## Interpreting the end of a log

- `END` present: the program finished; the status is in `END`.
- `MAX_STEPS` present: the step budget ran out.
- Neither: the run was cut, by the watchdog, a crash of Valgrind itself or
  a partial write. That holds whether the last record is partial
  (`truncated()`) or the log ends exactly on a record boundary. The engine
  labels both as too long, as the old tracer's `--trace-truncated` did.
