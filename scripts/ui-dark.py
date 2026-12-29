#!/usr/bin/env python3
"""Look at every element of every UI case in the dark theme.

  ui-dark.py [--only <prefix>] [--no-dump]

Dumps each case of tests/ui-parity/cases.json with `--theme dark` (opens
windows, needs Docker and the bundle of scripts/ui-parity.sh), then checks each
node against the accepted light scene: the same place and words, and a contrast
with what is under it that is enough, or no less than light's for what is faint
on purpose. The pictures stay in ~/.cache/cpp-tutor/ui-parity/dark.
"""
import json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CACHE = pathlib.Path.home() / ".cache/cpp-tutor"
APP = CACHE / "dist/cpp-tutor.app/Contents/MacOS/cpp-tutor-app"
OUT = CACHE / "ui-parity/dark"
PANEL = {"light": (255, 255, 255), "dark": (0x16, 0x16, 0x16)}
TEXT, LINE = 4.5, 3.0
# Dimming what is dark already shows little; the dialog over it has a border.
DIM = {("help.backdrop", "fill"), ("help", "fill")}


def colour(css):
    if css.startswith("#"):
        return tuple(int(css[i:i + 2], 16) for i in (1, 3, 5)), 1.0
    r, g, b, a = map(float, re.findall(r"[\d.]+", css))
    return (r, g, b), a


def over(css, opacity, under):
    rgb, a = colour(css)
    a *= opacity
    return tuple(o * a + u * (1 - a) for o, u in zip(rgb, under))


def contrast(a, b):
    def light(c):
        parts = [v / 255 for v in c]
        parts = [v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4 for v in parts]
        return .2126 * parts[0] + .7152 * parts[1] + .0722 * parts[2]
    a, b = sorted((light(a), light(b)))
    return (b + .05) / (a + .05)


def under(nodes, i, theme):
    """The colour behind node i: the fills drawn before it, one on another."""
    x, y, w, h = nodes[i]["rect"]
    x, y, back = x + w / 2, y + h / 2, PANEL[theme]
    for n in nodes[:i]:
        nx, ny, nw, nh = n["rect"]
        if n.get("fill") and nx <= x <= nx + nw and ny <= y <= ny + nh:
            back = over(n["fill"], n.get("opacity", 1), back)
    return back


def looks(nodes, theme):
    """Per node: the contrast of its text, of its border and of its fill."""
    for i, n in enumerate(nodes):
        back, opacity, seen = under(nodes, i, theme), n.get("opacity", 1), {}
        inside = over(n["fill"], opacity, back) if n.get("fill") else back
        if n.get("text") and n.get("color"):
            seen["text"] = contrast(over(n["color"], opacity, inside), inside)
        for k, e in enumerate((n.get("border") or {}).get("sides") or [n.get("border")]):
            if e and e["style"] != "none" and e["width"] > 0:
                # A line shows by what is on either side of it.
                sides = [contrast(over(e["color"], opacity, side), side) for side in (back, inside)]
                seen[f"border{k}"] = max(sides)
        if n.get("fill"):
            seen["fill"] = contrast(inside, back)
        yield seen


def ordered(path):
    return sorted(json.loads(path.read_text())["nodes"], key=lambda n: n.get("z", 0))


def main(args):
    only = args[args.index("--only") + 1] if "--only" in args else ""
    cases = [c["id"] for c in json.loads((ROOT / "tests/ui-parity/cases.json").read_text())]
    cases = [c for c in cases if c.startswith(only)]
    OUT.mkdir(parents=True, exist_ok=True)
    checked, bad = 0, {}
    for case in cases:
        if "--no-dump" not in args:
            run = subprocess.run([APP, "--dump-scene", case, "--theme", "dark", "--out", OUT],
                                 capture_output=True, text=True, cwd=ROOT)
            if run.returncode:
                sys.exit(f"{case}: {run.stderr}")
        light = ordered(ROOT / f"tests/ui-parity/reference/{case}.json")
        dark = ordered(OUT / f"{case}.json")
        same = lambda n: (n["id"], n["rect"], n.get("text"), n.get("font"), n.get("opacity"))
        if list(map(same, light)) != list(map(same, dark)):
            bad.setdefault("not in the place, or not the words, of light", []).append(case)
            continue
        for n, was, now in zip(dark, looks(light, "light"), looks(dark, "dark")):
            for part, c in now.items():
                checked += 1
                # A solid button that is off goes hollow in dark (button.rs).
                off = part == "fill" and n["id"] == "vcr.next" and n.get("opacity", 1) < 1
                if (n["id"], part) in DIM or off:
                    continue
                enough = TEXT if part == "text" else LINE
                # A pale fill is a tint: it has to show no less than light's.
                if c < min(enough, was.get(part, 0)) - .05:
                    kind = re.sub(r"\[.*?\]", "[]", n["id"])
                    what = f"{part} of {kind}: {c:.2f}, in light {was.get(part, 0):.2f}"
                    bad.setdefault(what, []).append(case)
    for what, where in bad.items():
        print(f"{what}  ({len(where)}x, {where[0]})")
    print(f"{len(cases)} cases, {checked} looks, {len(bad)} kinds of trouble")
    return bool(bad)


sys.exit(main(sys.argv[1:]))
