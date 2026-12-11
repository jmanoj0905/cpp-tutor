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
# Exit status: 0 recorded (whatever the program did), 2 compile error,
# 64 usage error.
set -u
LANG_ARG="${1:-}"
VG="${CPP_TUTOR_VALGRIND:-/opt/valgrind/inst/bin/valgrind}"
cd /work || exit 64

case "$LANG_ARG" in
  c)   CC=gcc; STD="-std=${CPP_TUTOR_C_STD:-c17}";   SRC=usercode.c ;;
  cpp) CC=g++; STD="-std=${CPP_TUTOR_CXX_STD:-c++17}"; SRC=usercode.cpp ;;
  *)   echo "usage: record.sh c|cpp" >&2; exit 64 ;;
esac

rm -f usercode.exe run.tlog valgrind.log program.stdout program.stderr gcc.stderr

# Same flags as the old tracer (run_cpp_backend.py).
if ! "$CC" "$STD" -ggdb -gdwarf-2 -O0 -fno-omit-frame-pointer \
      -o usercode.exe "$SRC" 2> gcc.stderr; then
  exit 2
fi

# stdbuf -o0: the guest's stdout is unbuffered, so each write lands in the
# log between the steps that produced it.  --source-filename takes a
# basename.  Leak checking stays off.
stdbuf -o0 "$VG" --tool=memcheck --leak-check=no \
  --source-filename="$SRC" --tracelog=/work/run.tlog \
  --log-file=/work/valgrind.log \
  ./usercode.exe > program.stdout 2> program.stderr
exit 0
