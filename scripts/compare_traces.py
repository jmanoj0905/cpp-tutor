#!/usr/bin/env python3
"""Compare tracer-corpus output against the committed fixture traces.

Usage: compare_traces.py <fixtures-dir> <out-dir> [--strict]

For every fixture JSON with both "code" and "trace", reads
<out-dir>/<group>__<name>.json (written by tracer-corpus.sh) and prints
  OK|DIFF|FAIL <name> <oldSteps>/<newSteps> <notes>
then a counter. Exit 1 if any row is FAIL; with --strict, also on any DIFF.
Addresses are never compared.
"""
import json
import os
import sys
from dataclasses import dataclass, field

GARBAGE = ("<UNINITIALIZED>", "<UNALLOCATED>")


@dataclass
class Row:
    status: str
    name: str
    old_steps: int
    new_steps: int
    notes: list = field(default_factory=list)

    def __str__(self):
        return (f"{self.status:<4} {self.name} {self.old_steps}/"
                f"{self.new_steps} {'; '.join(self.notes)}").rstrip()


def _leaves(value, out):
    """Collect scalar leaf values of one encoded value."""
    if not isinstance(value, list) or not value:
        return
    tag = value[0]
    if tag == "C_DATA" and len(value) >= 4:
        v = value[3]
        if not isinstance(v, list):
            out.append(v)
    elif tag == "C_STRUCT":
        for member in value[3:]:
            if isinstance(member, list) and len(member) == 2:
                _leaves(member[1], out)
    elif tag == "C_ARRAY":
        for elem in value[2:]:
            _leaves(elem, out)
    elif tag == "C_MULTIDIMENSIONAL_ARRAY":
        for elem in value[3:]:
            _leaves(elem, out)


def summarize(trace: dict) -> dict:
    points = trace.get("trace", [])
    names = set()
    leaves = []
    events = set()
    for p in points:
        events.add(p.get("event"))
        for fr in p.get("stack_to_render", []):
            for name, val in fr.get("encoded_locals", {}).items():
                names.add((fr.get("func_name", ""), name))
                _leaves(val, leaves)
        for name, val in p.get("globals", {}).items():
            names.add(("<global>", name))
            _leaves(val, leaves)
        for val in p.get("heap", {}).values():
            _leaves(val, leaves)
    garbage = sum(1 for v in leaves if v in GARBAGE)
    return {
        "steps": len(points),
        "stdout": points[-1].get("stdout", "") if points else "",
        "names": names,
        "events": events,
        "garbage": (100.0 * garbage / len(leaves)) if leaves else 0.0,
    }


def _classify_err(path: str) -> str:
    try:
        with open(path, errors="replace") as f:
            text = f.read()
    except OSError:
        return "no-trace"
    if "Assertion" in text:
        return "assert"
    if "error:" in text:
        return "compile"
    return "no-trace"


def _load_new(out_dir: str, key: str):
    path = os.path.join(out_dir, key + ".json")
    try:
        with open(path) as f:
            data = json.load(f)
    except (OSError, ValueError):
        return None
    if not isinstance(data, dict) or not data.get("trace"):
        return None
    return data


def _fixtures(fixtures_dir: str):
    for root, _dirs, files in os.walk(fixtures_dir):
        for fn in sorted(files):
            if not fn.endswith(".json"):
                continue
            path = os.path.join(root, fn)
            try:
                with open(path) as f:
                    data = json.load(f)
            except ValueError:
                continue
            if not isinstance(data, dict) or "code" not in data \
                    or "trace" not in data:
                continue
            rel = os.path.relpath(path, fixtures_dir)[:-len(".json")]
            yield rel.replace(os.sep, "__"), data


def compare(fixtures_dir: str, out_dir: str) -> list:
    rows = []
    for key, old in sorted(_fixtures(fixtures_dir)):
        o = summarize(old)
        new = _load_new(out_dir, key)
        if new is None:
            rows.append(Row("FAIL", key, o["steps"], 0,
                            [_classify_err(os.path.join(out_dir,
                                                        key + ".err"))]))
            continue
        n = summarize(new)
        notes = []
        if o["stdout"] != n["stdout"]:
            notes.append("stdout differs")
        lost = o["names"] - n["names"]
        gained = n["names"] - o["names"]
        if lost:
            notes.append("lost " + ",".join(
                f"{f}:{v}" for f, v in sorted(lost)))
        if gained:
            notes.append("gained " + ",".join(
                f"{f}:{v}" for f, v in sorted(gained)))
        if abs(o["steps"] - n["steps"]) > max(2, 0.1 * o["steps"]):
            notes.append("steps")
        if n["garbage"] - o["garbage"] > 2:
            notes.append(f"garbage {o['garbage']:.0f}%->{n['garbage']:.0f}%")
        if o["events"] != n["events"]:
            notes.append("events " + ",".join(sorted(
                str(e) for e in o["events"] ^ n["events"])))
        rows.append(Row("DIFF" if notes else "OK", key, o["steps"],
                        n["steps"], notes))
    return rows


def main(argv) -> int:
    strict = "--strict" in argv
    args = [a for a in argv if a != "--strict"]
    if len(args) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    rows = compare(args[0], args[1])
    counts = {"OK": 0, "DIFF": 0, "FAIL": 0}
    for r in rows:
        print(r)
        counts[r.status] += 1
    print(" ".join(f"{k}={v}" for k, v in counts.items()))
    if counts["FAIL"] or (strict and counts["DIFF"]):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
