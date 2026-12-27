#!/bin/sh
# cpp-tutor recorder: compile /work/usercode.<ext>, then run it under the
# patched Memcheck, writing the tracelog to /work/run.tlog.
#
#   record.sh c|cpp [max]  (stdin is passed through to the program; max is
#                          how many user-code instructions to record,
#                          30000 by default)
#   record.sh pch c|cpp <header>...
#                          image build only: precompile each header into
#                          /opt/pch/<std>/<header>.gch with the same flags
#
# Precompiled headers: GCC uses /opt/pch/<std>/<h>.gch only for a program's
# first #include, and only when the flags match, so a program still sees
# exactly the names it includes. Anywhere else /opt/pch/<std>/<h> leads on to
# the real header. CPP_TUTOR_COMPILE_TRACE=1 adds -H (which
# lists the headers and PCHs used) to gcc.stderr.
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
# Every compile's flags, PCH builds included (a .gch needs them to match).
# Same flags as the old tracer (run_cpp_backend.py).
FLAGS="-ggdb -gdwarf-2 -O0 -fno-omit-frame-pointer"
MODE=record
if [ "${1:-}" = pch ]; then MODE=pch; shift; fi
LANG_ARG="${1:-}"
VG="${CPP_TUTOR_VALGRIND:-/opt/valgrind/inst/bin/valgrind}"
if [ "$MODE" = pch ]; then
  case "$LANG_ARG" in
    c)   CC=gcc; STD="-std=${CPP_TUTOR_C_STD:-c17}";   X=c-header ;;
    cpp) CC=g++; STD="-std=${CPP_TUTOR_CXX_STD:-c++17}"; X=c++-header ;;
    *)   echo "usage: record.sh pch c|cpp <header>..." >&2; exit 64 ;;
  esac
  shift
  DIR="/opt/pch/${STD#-std=}"
  TMP=$(mktemp -d) && mkdir -p "$DIR" || exit 1
  for h in "$@"; do
    mkdir -p "$(dirname "$DIR/$h")" || exit 1
    printf '#include <%s>\n' "$h" > "$TMP/pch.h"
    # shellcheck disable=SC2086
    "$CC" "$STD" $FLAGS -x "$X" -o "$DIR/$h.gch" "$TMP/pch.h" || exit 1
    # What a program that includes it later, or again through another header,
    # gets. Without the file GCC finds the .gch, cannot use it and gives up.
    printf '#include_next <%s>\n' "$h" > "$DIR/$h"
  done
  rm -rf "$TMP"
  exit 0
fi
MAX_STEPS="${2:-30000}"
case "$MAX_STEPS" in
  *[!0-9]*) echo "record.sh: bad instruction limit '$MAX_STEPS'" >&2; exit 64 ;;
esac
cd /work || exit 64
stamp() { echo "$1 $(date +%s%N)" >> /work/timings; }

case "$LANG_ARG" in
  c)   CC=gcc; STD="-std=${CPP_TUTOR_C_STD:-c17}";   SRC=usercode.c ;;
  cpp) CC=g++; STD="-std=${CPP_TUTOR_CXX_STD:-c++17}"; SRC=usercode.cpp ;;
  *)   echo "usage: record.sh c|cpp [max]" >&2; exit 64 ;;
esac

rm -f usercode.exe run.tlog valgrind.log program.stdout program.stderr gcc.stderr timings
stamp start

PCH=""
[ -d "/opt/pch/${STD#-std=}" ] && PCH="-I/opt/pch/${STD#-std=} -Winvalid-pch"
TRACE=""
[ "${CPP_TUTOR_COMPILE_TRACE:-}" = 1 ] && TRACE=-H
# shellcheck disable=SC2086 # word splitting of the flag lists is intended
if ! "$CC" "$STD" $FLAGS $PCH $TRACE -o usercode.exe "$SRC" 2> gcc.stderr; then
  stamp compile_end
  exit 2
fi
stamp compile_end

# stdbuf -o0: the guest's stdout is unbuffered, so each write lands in the
# log between the steps that produced it.  --source-filename takes a
# basename.  Leak checking stays off.  --read-inline-info=no skips the
# inlined-call tables; the user's -O0 code inlines nothing.  In an error
# stack the system libraries' frames have no file:line (see the Dockerfile);
# the program's and Valgrind's own malloc and string replacements do.
stamp valgrind_start
stdbuf -o0 "$VG" --tool=memcheck --leak-check=no --read-inline-info=no \
  --source-filename="$SRC" --tracelog=/work/run.tlog \
  --rec-max-steps="$MAX_STEPS" \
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
VG_FAIL="the 'impossible' happened|VALGRIND INTERNAL ERROR|Assertion '.*' failed|Valgrind's memory management: out of memory|cannot open --tracelog|--tracelog requires|tracelog write failed"
if grep -qE "$VG_FAIL" valgrind.log 2>/dev/null; then
  echo "record.sh: valgrind failed:" >&2
  grep -E "$VG_FAIL" valgrind.log >&2
  exit 3
fi
exit 0
