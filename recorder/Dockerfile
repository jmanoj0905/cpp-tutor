# cpp-tutor recorder: stock Valgrind 3.28 + recorder/patches, GCC 13.
# Compiles the user's program and records it to a tracelog (see
# crates/tracelog/FORMAT.md); the Rust engine does all decoding on the host.
# Build: docker build -t cpp-tutor-recorder:dev recorder/

FROM ubuntu:24.04 AS builder
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential automake curl ca-certificates patch bzip2 \
 && rm -rf /var/lib/apt/lists/*

# Same tarball and checksum as tracer/Dockerfile.
ARG VALGRIND_VERSION=3.28.0
ARG VALGRIND_SHA256=9f7a18d128f05d3a80fea53e6953f34aad7200a425ceaee46099a8a798a7dd9c
RUN curl -fsSL -o /tmp/valgrind.tar.bz2 \
      https://sourceware.org/pub/valgrind/valgrind-${VALGRIND_VERSION}.tar.bz2 \
 && echo "${VALGRIND_SHA256}  /tmp/valgrind.tar.bz2" | sha256sum -c - \
 && mkdir -p /src/valgrind \
 && tar xjf /tmp/valgrind.tar.bz2 -C /src/valgrind --strip-components=1 \
 && rm /tmp/valgrind.tar.bz2

# The patch series, applied in file-name order with zero fuzz, against STOCK
# Valgrind (not on top of tracer/patches).
#
# 0001-tracelog-recorder: Memcheck records facts into the tracelog binary
#        format and never decodes a value.
#        - Steps: an IMark's file and line are resolved at translation
#          time, and only IMarks in --source-filename get a helper call
#          (ip, return register RAX/X0, SP, FP RBP/X29, line, flags; 0004
#          adds X19/RBX). Every
#          call counts toward MAX_STEPS (see 0002); a STEP record is written
#          when line, SP or FP changed, at a superblock's first IMark (loop
#          back-edges), or at an Ijk_Ret superblock's last IMark.
#        - Dirty lines: every guest store, guarded store, CAS, LL/SC and
#          dirty-helper memory write marks its 64-byte lines through a
#          helper (all code, libc included), as do post_mem_write
#          (syscalls, signal frames), calloc zeroing and realloc copies.
#          Stack the core or Memcheck re-marks without a store (newly
#          pushed frames plus the red zone; everything above SP at the
#          first step) is marked at each step. Each STEP carries the bytes
#          and validity of its dirty lines, then the set is cleared.
#        - Events: ALLOC/FREE from the malloc replacements (a fresh
#          malloc/new block is undefined by implication, so it is not
#          dirtied), Memcheck errors from MC_(pp_Error) with their
#          addresses (the kinds the old tracer reported), write/writev to
#          fd 1 and 2 from a syscall wrapper, MAX_STEPS, and END with the
#          exit status (128 + signal for a fatal signal, via a small core
#          accessor, since the tool's fini always gets 0).
#        - Dying stack: before an epilogue pops a frame (Memcheck makes
#          it unaddressable), the validity of its still-addressable bytes
#          is saved per line; a line logged later in the same step
#          window gives its now-unaddressable bytes that saved validity,
#          so a return step shows the frame as it was just before the
#          pop. The save is cleared at each STEP (FORMAT.md, "Replay
#          semantics").
#        - Header: the main executable's runtime load base (its offset-0
#          client mapping; 0 for a non-PIE), so the engine can relocate
#          DWARF addresses without guessing.
#        - VG_(needs_var_info) is NOT called; leak checking is off.
#
# 0002-live-recording: --rec-max-steps sets the instruction cap (30000 by
#        default). The log is flushed while the program runs, so the host
#        can show its first steps early, and a failed write ends the run
#        instead of leaving a hole.
#
# 0003-user-text-only: an IMark's file is looked up only for code that may be
#        the program's own. Code mapped from any other file than the
#        executable is a library's and gets no lookup, which saves every run
#        about 20 ms. If the executable is not known, or the code is not
#        mapped from a file, the lookup is done as before.
#
# 0004-saved-register: the log is version 3. A STEP also carries x19 / rbx
#        when it changed: GCC keeps the address of a local that is returned
#        by value there, and nothing else says where such a local is.
#
# 0005-threads: each thread has its own stack. Measuring from one thread's SP
#        to another's marked the gigabytes between them, and never ended.
COPY patches/ /tmp/patches/
RUN set -e; for p in /tmp/patches/*.patch; do \
      echo "applying $p"; patch -p1 --fuzz=0 -d /src/valgrind < "$p"; \
    done

WORKDIR /src/valgrind
RUN ./autogen.sh && ./configure --prefix=/opt/valgrind/inst \
 && make -j"$(nproc)" && make install \
 && cd /opt/valgrind/inst/libexec/valgrind \
 && find . -maxdepth 1 -type f \
      ! -name 'memcheck-*' ! -name 'vgpreload_core-*' \
      ! -name 'vgpreload_memcheck-*' ! -name 'default.supp' \
      ! -name 'getoff-*' -delete \
 && rm -rf /opt/valgrind/inst/include /opt/valgrind/inst/lib/pkgconfig \
           /opt/valgrind/inst/lib/valgrind /opt/valgrind/inst/share

FROM ubuntu:24.04
# g++/gcc 13 for the user's program; libc6-dbg because Valgrind needs it at
# startup; coreutils provides stdbuf. No Python.
# Valgrind only needs the symbol tables, so those stay. Reading the rest cost
# every run about 60 ms. Without it, libc's own frames in an error name the
# library instead of a file and line.
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    g++ gcc libc6-dev libc6-dbg \
 && find /usr/lib/debug -name '*.debug' -exec strip --strip-debug {} + \
 && rm -rf /var/lib/apt/lists/*
COPY --from=builder /opt/valgrind/inst /opt/valgrind/inst
COPY record.sh agent.sh /recorder/
# agent.sh: the warm container's resident job loop (see the script).
RUN chmod 0755 /recorder/record.sh /recorder/agent.sh && useradd -m recorder
# Precompiled first headers: the set covering >= 90% of the corpus's
# programs (scripts/first-includes.sh), plus bits/stdc++.h (129 MB), which
# saves ~500 ms for the contest programs that start with it. record.sh
# builds them with its own compile flags; see the top of record.sh for how
# GCC picks them up.
RUN CPP_TUTOR_CXX_STD=c++17 /recorder/record.sh pch cpp \
      iostream vector cstdio utility string queue memory list bits/stdc++.h \
 && du -sh /opt/pch
# A UTF-8 locale makes GCC quote names as ‘x’, as the old tracer's messages do.
ENV CPP_TUTOR_CXX_STD=c++17 CPP_TUTOR_C_STD=c17 LANG=C.UTF-8
USER recorder
WORKDIR /work
