#!/usr/bin/env python3
"""Use the app as a student does: look at a picture, click, look again.

  student.py start <dir>                 open the app; its state is in <dir>
  student.py open  <dir> <program.cpp>   put a program in the editor
  student.py click <dir> <x> <y> "<what I expect>"     (double: the same)
  student.py hover <dir> <x> <y> "<what I expect>"
  student.py scroll <dir> <x> <y> <down> "<what I expect>"
  student.py drag  <dir> <x> <y> <x2> <y2> "<what I expect>"
  student.py key   <dir> <Right|Escape|cmd+k|...> "<what I expect>"
  student.py look  <dir>
  student.py zoom  <dir> <x> <y> <w> <h> a sharp picture of a part
  student.py got   <dir> "<what happened>" yes|no|unsure
  student.py stop  <dir>

Every action prints the path of the new picture, numbered, one pixel to a
point: read x and y off it. <dir>/log.jsonl keeps each action, what was
expected of it and what came. The app is the one in $CARGO_TARGET_DIR (or
~/.cache/cpp-tutor/target); its window needs no focus and the real mouse
stays free.
"""
import json, os, pathlib, shutil, subprocess, sys, time


def app():
    target = os.environ.get("CARGO_TARGET_DIR", "~/.cache/cpp-tutor/target")
    return pathlib.Path(target).expanduser() / "release/cpp-tutor-app"


def log(d, **what):
    with open(d / "log.jsonl", "a") as f:
        f.write(json.dumps(what, ensure_ascii=False) + "\n")


def wait(d, seconds=90):
    end = time.time() + seconds
    while not (d / "did").exists():
        if time.time() > end:
            sys.exit("the app does not answer: it hangs or it crashed")
        time.sleep(0.02)
    answer = (d / "did").read_text()
    (d / "did").unlink()
    return answer


def picture(d):
    n = len(list(d.glob("[0-9]*.png")))
    to = d / f"{n:04}.png"
    shutil.copy(d / "screen.png", to)
    return to


def main():
    if len(sys.argv) < 3 or sys.argv[1] in ("-h", "--help"):
        sys.exit(__doc__)
    what, d, args = sys.argv[1], pathlib.Path(sys.argv[2]).resolve(), sys.argv[3:]
    if what == "start":
        d.mkdir(parents=True, exist_ok=True)
        for old in ("do", "did"):
            (d / old).unlink(missing_ok=True)
        with open(d / "app.log", "w") as out:
            subprocess.Popen([app(), "--drive", d], stdout=out, stderr=out,
                             start_new_session=True)
        wait(d)
        return print(picture(d))
    if what == "got":
        return log(d, got=args[0], as_expected=args[1])
    if what == "zoom":
        x, y, w, h = map(float, args)
        to = d / "zoom.png"
        small = (d / "screen.png").read_bytes()[16:20]
        sharp = (d / "sharp.png").read_bytes()[16:20]
        k = int.from_bytes(sharp, "big") / int.from_bytes(small, "big")
        subprocess.run(["sips", "-c", str(int(h * k)), str(int(w * k)),
                        # 0 0 would be the middle.
                        "--cropOffset", str(max(1, int(y * k))), str(max(1, int(x * k))),
                        str(d / "sharp.png"), "--out", str(to)],
                       check=True, stdout=subprocess.DEVNULL)
        return print(to)
    numbers = {"click": 2, "double": 2, "hover": 2, "scroll": 3, "drag": 4}.get(what)
    if numbers:
        given, expect = args[:numbers], " ".join(args[numbers:])
        line = " ".join([what, *given])
        if what == "scroll":
            line = f"scroll {given[0]} {given[1]} 0 {given[2]}"
    elif what in ("key", "type", "open"):
        given, expect = args[:1], " ".join(args[1:])
        if what == "open":
            given = [str(pathlib.Path(given[0]).resolve())]
        line = f"{what} {given[0]}"
    elif what in ("look", "stop"):
        given, expect = [], ""
        line = "quit" if what == "stop" else what
    else:
        sys.exit(__doc__)
    if numbers and not expect:
        sys.exit("say what you expect to happen, in quotes, at the end")
    part = d / "do.part"
    part.write_text(line)
    part.rename(d / "do")
    answer = wait(d)
    if answer != "ok":
        sys.exit(answer)
    if what == "stop":
        return
    to = picture(d)
    log(d, did=line, expected=expect, picture=to.name)
    print(to)


main()
