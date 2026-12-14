#!/bin/sh
# cpp-tutor resident job agent: one per warm container, started once with
# `docker exec -i`, so a run costs a line on its stdin instead of a new
# docker exec.
#
# Protocol (one line each way per job):
#   host -> agent   `c` or `cpp`   (the program's stdin is /ctl/stdin)
#   agent -> host   `done <record.sh exit status>`
# On start the agent prints `ready <pid>`; the host spares that pid when it
# kills a cancelled run's guests.
#
# After each job the agent kills every other process in the container
# (kill -1 spares PID 1 and the caller), so a guest's leftover children
# never outlive its run.
set -u
echo "ready $$"
while IFS= read -r lang; do
  /recorder/record.sh "$lang" < /ctl/stdin > /work/record.stdout 2> /work/record.stderr
  st=$?
  kill -KILL -1 2>/dev/null
  echo "done $st"
done
