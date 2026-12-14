#!/bin/sh
# cpp-tutor recorder: compile /work/usercode.<ext>, then run it under the
# patched Memcheck, writing the tracelog to /work/run.tlog.
#
#   record.sh c|cpp        (stdin is passed through to the program)
#
# Outputs in /work:
#   usercode.exe        the executable (kept: the engine reads its DWARF)
#   gcc.stderr          compiler diagnostics (non-empty on a compile error)
#   run.tlog            the trace log (see crates/tracelog/FORMAT.md)
#   valgrind.log        Valgrind's own messages
#   program.stdout/.stderr  the program's raw output (also in the log)
#   timings             `<stage> <ns>` lines (monotonic within the run) at
#                       start, compile_end, valgrind_start, record_end
# Exit status: 0 recorded (whatever the program did, a crash included),
# 2 compile error, 3 Valgrind itself failed (no log header, or an internal
# error in valgrind.log), 64 usage error.
set -u
LANG_ARG="${1:-}"
VG="${CPP_TUTOR_VALGRIND:-/opt/valgrind/inst/bin/valgrind}"
cd /work || exit 64
stamp() { echo "$1 $(date +%s%N)" >> /work/timings; }

case "$LANG_ARG" in
  c)   CC=gcc; STD="-std=${CPP_TUTOR_C_STD:-c17}";   SRC=usercode.c ;;
  cpp) CC=g++; STD="-std=${CPP_TUTOR_CXX_STD:-c++17}"; SRC=usercode.cpp ;;
  *)   echo "usage: record.sh c|cpp" >&2; exit 64 ;;
esac

rm -f usercode.exe run.tlog valgrind.log program.stdout program.stderr gcc.stderr timings
stamp start

# Same flags as the old tracer (run_cpp_backend.py).
if ! "$CC" "$STD" -ggdb -gdwarf-2 -O0 -fno-omit-frame-pointer \
      -o usercode.exe "$SRC" 2> gcc.stderr; then
  stamp compile_end
  exit 2
fi
stamp compile_end

# stdbuf -o0: the guest's stdout is unbuffered, so each write lands in the
# log between the steps that produced it.  --source-filename takes a
# basename.  Leak checking stays off.  --read-inline-info=no skips the
# inlined-call tables of libc's debuginfo (~80 ms of startup); the user's
# -O0 code inlines nothing, and error stacks keep their file:line.
stamp valgrind_start
stdbuf -o0 "$VG" --tool=memcheck --leak-check=no --read-inline-info=no \
  --source-filename="$SRC" --tracelog=/work/run.tlog \
  --log-file=/work/valgrind.log \
  ./usercode.exe > program.stdout 2> program.stderr
stamp record_end

# Valgrind's own exit status is the program's (139 for a segfault), so it
# can't tell a recorder failure apart. Check the outputs instead: the log
# header is flushed at startup (magic, version, arch, line size, load base,
# exe path: at least 10 bytes), and core/tool failures leave their banner in the log.
if [ ! -f run.tlog ] || [ "$(wc -c < run.tlog)" -lt 10 ]; then
  echo "record.sh: no tracelog header" >&2
  exit 3
fi
# (Only valgrind.log: the program's own stderr may say anything.)
VG_FAIL="the 'impossible' happened|VALGRIND INTERNAL ERROR|Assertion '.*' failed|Valgrind's memory management: out of memory|cannot open --tracelog|--tracelog requires"
if grep -qE "$VG_FAIL" valgrind.log 2>/dev/null; then
  echo "record.sh: valgrind failed:" >&2
  grep -E "$VG_FAIL" valgrind.log >&2
  exit 3
fi
exit 0
