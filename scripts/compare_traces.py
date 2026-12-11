#!/usr/bin/env python3
"""Compare tracer-corpus output against the committed fixture traces.

Usage: compare_traces.py <fixtures-dir> <out-dir>
                         [--strict | --exact [--noise <baseline2-dir>]]

For every fixture JSON with both "code" and "trace", reads
<out-dir>/<group>__<name>.json (written by tracer-corpus.sh) and prints
  OK|DIFF|FAIL <name> <oldSteps>/<newSteps> <notes>
then a counter. Exit 1 if any row is FAIL; with --strict, also on any DIFF.
Addresses are never compared.

With --exact, a row is OK only when the two traces are identical after
normalize() renames every address by first appearance (so aliasing still
counts); a DIFF's note is the first differing path. Exit 1 on any DIFF.
--noise names a second run of the baseline; paths where the two baseline
runs differ (per-run random stack garbage) are not compared.
"""
import json
import os
import re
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


_ADDR = re.compile(r"0x[0-9a-fA-F]+")


def normalize(trace):
    """Copy of an OPT trace with every hex address renamed A0, A1, ... by
    first appearance. The walk follows list order and the dicts' own key
    order (the tracer's emission order), never sorted keys: sorting
    address-named heap keys would reorder them when addresses shift."""
    names = {}

    def addr(m):
        a = m.group(0).lower()
        if a not in names:
            names[a] = f"A{len(names)}"
        return names[a]

    def walk(v):
        if isinstance(v, str):
            return _ADDR.sub(addr, v)
        if isinstance(v, list):
            return [walk(x) for x in v]
        if isinstance(v, dict):
            return {walk(k): walk(x) for k, x in v.items()}
        return v

    return walk(trace)


def _diffs(a, b, path=""):
    """Yield (path, message) for every difference, in walk order."""
    if type(a) is not type(b):
        yield path, f"{a!r} != {b!r}"
    elif isinstance(a, dict):
        for k in a:
            if k in b:
                yield from _diffs(a[k], b[k], f"{path}.{k}")
            else:
                yield f"{path}.{k}", "only in old"
        for k in b:
            if k not in a:
                yield f"{path}.{k}", "only in new"
    elif isinstance(a, list):
        for i, (x, y) in enumerate(zip(a, b)):
            yield from _diffs(x, y, f"{path}[{i}]")
        if len(a) != len(b):
            yield path, f"length {len(a)} != {len(b)}"
    elif a != b:
        yield path, f"{a!r} != {b!r}"


def exact_diff(old, new, noise=None):
    """None when the traces match after address normalisation, else
    '<path>: <old> != <new>' for the first difference. `noise` is a second
    run of the same baseline: paths where it differs from `old` (stack
    garbage that holds per-run random words) are not compared."""
    n_old = normalize(old)
    skip = ({p for p, _ in _diffs(n_old, normalize(noise))}
            if noise is not None else set())
    for p, msg in _diffs(n_old, normalize(new)):
        if p not in skip:
            return f"{p.lstrip('.')}: {msg}"
    return None


def compare_exact(fixtures_dir: str, out_dir: str, noise_dir=None) -> list:
    rows = []
    for key, old in sorted(_fixtures(fixtures_dir)):
        n_old = len(old.get("trace", []))
        new = _load_new(out_dir, key)
        if new is None:
            rows.append(Row("FAIL", key, n_old, 0,
                            [_classify_err(os.path.join(out_dir,
                                                        key + ".err"))]))
            continue
        noise = _load_new(noise_dir, key) if noise_dir else None
        d = exact_diff(old, new, noise)
        rows.append(Row("DIFF" if d else "OK", key, n_old,
                        len(new.get("trace", [])), [d[:300]] if d else []))
    return rows


def main(argv) -> int:
    strict = "--strict" in argv
    exact = "--exact" in argv
    noise_dir = None
    if "--noise" in argv:
        i = argv.index("--noise")
        noise_dir = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
        exact = True
    args = [a for a in argv if a not in ("--strict", "--exact")]
    if len(args) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    rows = (compare_exact(args[0], args[1], noise_dir) if exact
            else compare(args[0], args[1]))
    counts = {"OK": 0, "DIFF": 0, "FAIL": 0}
    for r in rows:
        print(r)
        counts[r.status] += 1
    print(" ".join(f"{k}={v}" for k, v in counts.items()))
    if counts["FAIL"] or ((strict or exact) and counts["DIFF"]):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
