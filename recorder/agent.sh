#!/bin/sh
# cpp-tutor resident job agent: one per warm container, started once with
# `docker exec -i`, so a run costs a line on its stdin instead of a new
# docker exec.
#
# Protocol (one line each way per command):
#   host -> agent   `c` or `cpp`, then optionally the instruction limit:
#                   run /ctl/usercode.<ext> with /ctl/stdin
#   agent -> host   `done <record.sh exit status>`, or `done 65` when the
#                   shared files could not be opened and nothing ran
#   host -> agent   `clean`: empty /work (the host has copied the results)
#   agent -> host   `cleaned`
# On start the agent empties /work and prints `ready <pid>`; the host spares
# that pid when it kills a cancelled run's guests.
#
# Only the container creates or deletes files in /work, and the host only
# overwrites files in /ctl. On OrbStack, re-creating a name in the guest just
# after the host deleted it fails with ENOENT.
#
# After each job the agent kills every other process in the container
# (kill -1 spares PID 1 and the caller), so a guest's leftover children
# never outlive its run.
set -u
clean() { find /work -mindepth 1 -delete 2>/dev/null; }
clean
echo "ready $$"
while read -r lang max; do
  if [ "$lang" = clean ]; then
    clean
    echo cleaned
    continue
  fi
  # A failed redirection makes the shell report 2, record.sh's status for a
  # compile error, so check the shared files first. `true`, not `:`: a failed
  # redirection on a special builtin would end the agent.
  if ! cp "/ctl/usercode.$lang" /work/ 2>/dev/null \
     || ! true < /ctl/stdin \
     || ! true > /work/record.stdout \
     || ! true 2> /work/record.stderr; then
    echo "done 65"
    continue
  fi
  /recorder/record.sh "$lang" ${max:+"$max"} < /ctl/stdin > /work/record.stdout 2> /work/record.stderr
  st=$?
  kill -KILL -1 2>/dev/null
  echo "done $st"
done
