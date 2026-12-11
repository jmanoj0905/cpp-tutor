#!/usr/bin/env bash
# Where does Valgrind spend its time tracing one program?
# Usage: scripts/profile-tracer.sh <tracer-image> <program.cpp>
# In a throwaway privileged one-CPU container: installs perf, compiles the
# program and runs Valgrind exactly as run_cpp_backend.py does, under
# `perf record -g`, then prints the inclusive (--children) share of the
# tracer's hot symbols followed by the Valgrind wall seconds.
set -euo pipefail
image="$1"; prog="$2"
docker run --rm -i --privileged --cpus=1 --user root "$image" bash -s <<SCRIPT
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/dev/null
apt-get install -y -qq --no-install-recommends linux-tools-generic >/dev/null 2>&1
perf=\$(ls /usr/lib/linux-tools/*/perf | head -1)
cd /opt/tracer
cat > usercode.cpp <<'PROGRAM'
$(cat "$prog")
PROGRAM
# Same compile and Valgrind argv as run_cpp_backend.py.
g++ -std=\$CPP_TUTOR_CXX_STD -ggdb -gdwarf-2 -O0 -fno-omit-frame-pointer \
  -o usercode.exe usercode.cpp
t0=\$(date +%s.%N)
"\$perf" record -q -g -o /tmp/perf.data -- \
  valgrind/inst/bin/valgrind --tool=memcheck --source-filename=usercode.cpp \
  --trace-filename=usercode.vgtrace ./usercode.exe </dev/null >/dev/null 2>&1 || true
t1=\$(date +%s.%N)
"\$perf" report -i /tmp/perf.data --children --stdio --no-demangle 2>/dev/null \
  | grep -E '^ +[0-9.]+%' \
  | grep -E ' (pg_trace_inst|vgPlain_describe_addr|vgPlain_get_data_description|vgPlain_pg_traverse_global_var|vgModuleLocal_read_elf_debug[a-z_]*|vgPlain_get_filename)$' \
  | awk '{print \$1, \$2, \$NF}' | sort -u -k3,3
python3 -c "print(f'valgrind-seconds {\$t1-\$t0:.1f}')"
SCRIPT
