FROM ubuntu:24.04

# Toolchain: GCC 13 / libstdc++ 13 from 24.04, Valgrind 3.28.0 built from
# stock sources plus the patch series in patches/. python-is-python3 because
# the backend (tracer_service._TRACER_ARGV, local_tracer.run_local) invokes
# `python`; python3-venv for the all-in-one image's backend venv.
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential automake libc6-dbg python3 python-is-python3 python3-venv \
    curl ca-certificates patch bzip2 \
 && rm -rf /var/lib/apt/lists/*

ARG VALGRIND_VERSION=3.28.0
ARG VALGRIND_SHA256=9f7a18d128f05d3a80fea53e6953f34aad7200a425ceaee46099a8a798a7dd9c
RUN curl -fsSL -o /tmp/valgrind.tar.bz2 \
      https://sourceware.org/pub/valgrind/valgrind-${VALGRIND_VERSION}.tar.bz2 \
 && echo "${VALGRIND_SHA256}  /tmp/valgrind.tar.bz2" | sha256sum -c - \
 && mkdir -p /opt/tracer/valgrind \
 && tar xjf /tmp/valgrind.tar.bz2 -C /opt/tracer/valgrind --strip-components=1 \
 && rm /tmp/valgrind.tar.bz2

# The patch series, applied in file-name order with zero fuzz. Paths inside
# each patch are relative to the Valgrind source root.
#
# 0001-opt-valgrind: Philip Guo's OPT tracing hack (originally a vendored
#        Valgrind 3.11.0 tree in opt-cpp-backend), ported to 3.28: the
#        DiEpoch argument the debuginfo queries gained in 3.14, and the
#        header-defined pg_source_filename made extern (GCC >= 10 defaults
#        to -fno-common).
#
# 0002-cpp-stl-dwarf-inheritance: expand C++ STL containers (std::vector,
#        std::string, ...). Stock Valgrind's DWARF reader ignores
#        DW_TAG_inheritance, and its struct walker only accepts constant
#        member offsets. Class types whose data lives in base classes
#        (std::vector -> _Vector_base -> _Vector_impl) therefore rendered as
#        empty structs. This patch (a) reads base-class subobjects as
#        anonymous members and (b) decodes the DW_OP_plus_uconst
#        member-offset expression that gcc emits under -gdwarf-2. Once the
#        members are visible, Valgrind's existing pointer-follows-heap logic
#        emits the element buffer automatically.
#
# 0003-cpp-stl-node-payload: recover node-container payload values
#        (list, forward_list, map/set, unordered_*). A node is reached
#        through its type-erased base (_List_node_base, _Rb_tree_node_base,
#        ...) because that's the pointer's static DWARF type; the actual
#        per-node value lives in the derived node type, which is only
#        reachable by resolving it BY NAME from the enclosing container.
#
# 0004-cpp-byval-param-capture: capture by-value non-trivially-copyable
#        parameters (std::string, std::vector, user classes). The Itanium
#        ABI passes them by invisible reference, so gcc emits their DWARF
#        location as `DW_OP_fbreg K; DW_OP_deref`. Valgrind's analyse_deps
#        classifies stack locals by evaluating the location under fake probe
#        registers; the trailing deref reads unmapped memory and fails, so
#        the variable is dropped. This patch lets analyse_deps elide a final
#        deref to classify the pointer slot (marking the block `indirect`),
#        and derefs the slot at runtime to reach the object.
#
# 0005-cpp-vector-bool-partial-defined: recover partially-defined scalar
#        words. Memcheck's is_mem_defined reports a value error for a read
#        with ANY undefined bit, so the trace printer emitted
#        "<UNINITIALIZED>" and discarded the value. A std::vector<bool> word
#        copied by the container's copy-ctor has its unused high (padding)
#        bits undefined while its live bits are defined; the whole word was
#        lost, rendering every bit as "?". This patch adds a trace-only
#        is_mem_defined variant that emits the concrete value when the region
#        is only PARTIALLY undefined, keeping "<UNINITIALIZED>" for
#        wholly-uninitialized scalars.
#
# 0006-cpp-ub-error-address: put the faulting ADDRESS on memcheck's
#        trace-line error reports, so the UB lens can anchor an error to the
#        exact memory cell rather than only to a source line. This appends
#        " @ 0x<addr>" to the invalid-read/write, invalid-free and
#        mismatched-free reports. The frontend tolerates its absence, so an
#        older image keeps working.
#
# 0007-unions: print union members. gcc emits a union member with no
#        DW_AT_data_member_location, so the DWARF reader took it for a
#        static member and dropped it, and the trace printer asserted every
#        aggregate was a struct. A union is now emitted like a struct with
#        every member at its base address — needed for libstdc++'s SSO
#        std::string (_M_local_buf lives in an anonymous union) and for C
#        unions.
#
# 0008-param-names: mark each frame's formal parameters. Valgrind's DWARF
#        reader treated DW_TAG_formal_parameter and DW_TAG_variable alike, so
#        the trace couldn't tell a parameter from a function-scope local; GCC
#        13 puts both in scope from a function's first step. The flag rides
#        DiVariable -> StackBlock, and each frame gains a "param_names" list
#        that the call tree labels from.
#
# 0009-fast-pointer-classify: classify a printed pointer's target without
#        naming it. The printer called VG_(describe_addr) on every pointer
#        value only to learn heap block vs. client segment, and that call
#        starts with VG_(get_data_description), a search through every
#        variable of every frame and loaded object for a NAME the printer
#        never uses (86-94% of Valgrind time on trie, shortestPathDAG and
#        islands). Null, client-arena and thread-stack targets are now
#        recognised first (stack before arena, so a malloc'd pthread stack
#        stays a stack); only the rest (globals, .rodata) still go
#        through describe_addr. Output is byte-identical.
#
# 0010-static-local-lookup: match function-local statics with the same
#        constant-address evaluator used to collect them. A caller's loop
#        variable can have a PC-dependent location, which would assert
#        during a register-free lookup with the general evaluator.
COPY patches/ /tmp/patches/
RUN set -e; for p in /tmp/patches/*.patch; do \
      echo "applying $p"; patch -p1 --fuzz=0 -d /opt/tracer/valgrind < "$p"; \
    done; rm -rf /tmp/patches

WORKDIR /opt/tracer/valgrind
RUN ./autogen.sh && ./configure --prefix=/opt/tracer/valgrind/inst \
 && make -j"$(nproc)" && make install

# Python driver scripts — the fast-changing layer, copied after the compile
# so editing them rebuilds in seconds.
COPY opt-cpp-backend/run_cpp_backend.py \
     opt-cpp-backend/vg_to_opt_trace.py \
     opt-cpp-backend/step_limits.py \
     /opt/tracer/

ENV CPP_TUTOR_CXX_STD=c++17 CPP_TUTOR_C_STD=c17

RUN useradd netuser && chown -R netuser /opt/tracer
WORKDIR /opt/tracer
