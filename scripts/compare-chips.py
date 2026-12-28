#!/usr/bin/env python3
"""Whether x64 and arm64 recordings show a learner the same.

  compare-chips.py dump <dir> [program...]   every step of every program, as JSON lines
  compare-chips.py diff <dir> <dir>          compare two such folders; 1 if they differ

`dump` runs on each kind of computer (it needs Docker and a built
`cpp-tutor`). Addresses differ between chips, so `diff` replaces each with
its order of appearance: two pointers to one cell still have to agree.
"""
import concurrent.futures, json, os, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FRAME = re.compile(r"0x[0-9A-Fa-f]+_(\d+)")
ADDRESS = re.compile(r"0x[0-9A-Fa-f]{5,}")
# Undefined on both, but by each chip's own rules.
SKIP = {"spin", "runaway"}
# Half a million steps of the same few lines, 4 GB as text.
SKIP |= {"bench_10k"}


def programs():
    found = [p for d in ("fixtures", "equivalence") for p in (ROOT / "tests" / d).rglob("*.c*")]
    found += (ROOT / "crates/app/assets/examples").glob("*.cpp")
    found += (ROOT / "crates/engine/tests/data").glob("*.c*")
    return sorted(p for p in found if p.suffix in (".c", ".cpp") and p.stem not in SKIP)


def dump(out, names):
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", "~/.cache/cpp-tutor/target"))
    tool = target.expanduser() / "release/cpp-tutor"
    out.mkdir(parents=True, exist_ok=True)

    def one(p):
        name = "__".join(p.relative_to(ROOT).with_suffix("").parts[1:])
        run = subprocess.run(
            [tool, "show", p, "--all", "--limits", "legacy", "--stdin", "3 1 2 3\n"],
            capture_output=True, text=True, encoding="utf-8")
        (out / f"{name}.jsonl").write_text(run.stdout or f"ERROR {run.stderr}", encoding="utf-8")
        print(name, len(run.stdout.splitlines()), flush=True)

    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        list(pool.map(one, [pathlib.Path(n).resolve() for n in names] or programs()))


def plain(line):
    """What a learner sees of a step, without its addresses."""
    seen = {}

    def strip(v):
        if isinstance(v, dict):
            return {k: strip(x) for k, x in v.items() if k != "rawValue"}
        return [strip(x) for x in v] if isinstance(v, list) else v

    line = json.dumps(strip(json.loads(line))) if line.startswith("{") else line
    # The stack under a function that has yet to make room is the caller's
    # on x64, nobody's on arm64.
    line = FRAME.sub(r"@_\1", line.replace("<UNALLOCATED>", "<UNINITIALIZED>"))
    return ADDRESS.sub(lambda m: seen.setdefault(m[0].lower(), f"@{len(seen)}"), line)


def first_difference(a, b, at=""):
    if type(a) is not type(b):
        return f"{at}: {json.dumps(a)[:120]} | {json.dumps(b)[:120]}"
    if isinstance(a, dict):
        for k in list(a) + [k for k in b if k not in a]:
            if a.get(k) != b.get(k):
                return first_difference(a.get(k), b.get(k), f"{at}.{k}")
    if isinstance(a, list):
        for i, (x, y) in enumerate(zip(a, b)):
            if x != y:
                return first_difference(x, y, f"{at}[{i}]")
        return f"{at}: {len(a)} | {len(b)} entries"
    return f"{at}: {json.dumps(a)[:120]} | {json.dumps(b)[:120]}"


def diff(one, two):
    names = sorted({p.name for d in (one, two) for p in d.glob("*.jsonl")})
    bad = 0
    for name in names:
        a, b = [(d / name).read_text(encoding="utf-8").splitlines() if (d / name).exists() else []
                for d in (one, two)]
        if len(a) != len(b):
            print(f"STEPS {name}: {len(a)} | {len(b)}")
            lines = [[json.loads(l).get("line") for l in side if l.startswith("{")] for side in (a, b)]
            at = next((i for i, (x, y) in enumerate(zip(*lines)) if x != y), None)
            print(f"      first other line at step {at}")
        rows = [i for i, (x, y) in enumerate(zip(a, b)) if plain(x) != plain(y)]
        if rows:
            i = rows[0]
            both = [json.loads(plain(l)) if l.startswith("{") else l for l in (a[i], b[i])]
            print(f"DIFF  {name}: {len(rows)} of {len(a)} steps, first {i}{first_difference(*both)}")
        bad += bool(rows or len(a) != len(b))
    print(f"{len(names) - bad} of {len(names)} programs are the same on both")
    return 1 if bad or not names else 0


if len(sys.argv) >= 3 and sys.argv[1] == "dump":
    dump(pathlib.Path(sys.argv[2]), sys.argv[3:])
elif len(sys.argv) == 4 and sys.argv[1] == "diff":
    sys.exit(diff(*map(pathlib.Path, sys.argv[2:])))
else:
    sys.exit(__doc__)
