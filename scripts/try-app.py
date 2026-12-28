#!/usr/bin/env python3
"""Use an installed app as a person would, and keep what it showed.

  try-app.py <app> <dir> [recorder image | none]

Opens the app, waits until Docker has the recorder image (the app downloads a
published one), runs a program it has never seen and steps through it. The
pictures land in <dir>. Fails when the app hangs, or records nothing. With
`none` there is no Docker: it edits, and looks at the menus.
"""
import os, pathlib, shutil, subprocess, sys, time

PROGRAM = """
#include <iostream>
#include <map>
#include <vector>
struct Node { int value; Node *next; };
int main() {
    std::vector<int> v = {3, 1, 2};
    std::map<std::string, int> ages;
    ages["ada"] = 36;
    Node *head = nullptr;
    for (int x : v) head = new Node{x, head};
    std::cout << head->value << "\\n";
    head->next->value = v[0];
    return 0;
}
"""


def runs():
    home = pathlib.Path.home()
    cache = (pathlib.Path(os.environ["LOCALAPPDATA"], "cpp-tutor") if os.name == "nt"
             else pathlib.Path(os.environ.get("XDG_CACHE_HOME") or home / ".cache", "cpp-tutor"))
    return {p.parent.name for p in (cache / "runs").glob("*/status")
            if p.read_text().strip() == "ok" and (p.parent / "run.tlog").exists()}


def main(app, folder, image="cpp-tutor-recorder:dev"):
    d = pathlib.Path(folder).resolve()
    d.mkdir(parents=True, exist_ok=True)
    before, count = runs(), 0
    with open(d / "app.log", "w") as log:
        child = subprocess.Popen([app, "--drive", str(d)], stdout=log, stderr=log)

    def answer(name):
        nonlocal count
        end = time.time() + 120
        while not (d / "did").exists():
            if child.poll() is not None or time.time() > end:
                child.kill()
                sys.exit(f"{name}: the app hangs or crashed ({child.returncode})\n"
                         + (d / "app.log").read_text())
            time.sleep(0.05)
        time.sleep(0.05)
        said = (d / "did").read_text()
        (d / "did").unlink()
        if said != "ok":
            sys.exit(f"{name}: {said}")
        if name != "quit":
            count += 1
            shutil.copy(d / "screen.png", d / f"{count:02}-{name}.png")

    def do(command, name=None):
        part = d / "do.part"
        part.write_text(command)
        part.replace(d / "do")
        answer(name or command.replace(" ", "-"))

    answer("opened")
    docker = image != "none"
    end = time.time() + 900
    while docker and subprocess.run(["docker", "image", "inspect", image], capture_output=True).returncode:
        if time.time() > end:
            sys.exit(f"Docker never got {image}")
        time.sleep(5)
    time.sleep(12 if docker else 3)
    do("look", "ready")
    program = d / "program.cpp"
    program.write_text(f"// {time.time()}{PROGRAM}")
    do(f"open {program}", "open")
    if os.name == "nt" or sys.platform == "linux":
        # The menus in the window; a Mac has them in its menu bar.
        do("click 120 18", "file-menu")
        do("key Escape", "file-menu-closed")
    do("key cmd+Enter", "run")
    if docker:
        time.sleep(5)
        do("look", "recorded")
        seen = {(d / "screen.png").read_bytes()}
        for _ in range(14):
            do("key Right", "step")
            seen.add((d / "screen.png").read_bytes())
        if len(seen) < 10:
            sys.exit(f"14 steps look like {len(seen)}")
    do("key cmd+k", "palette")
    do("key Escape", "closed")
    do("quit")
    child.wait(30)
    new = runs() - before
    print(f"{count} pictures, recorded: {', '.join(sorted(new)) or 'nothing'}")
    return 0 if new or not docker else 1


if len(sys.argv) < 3:
    sys.exit(__doc__)
sys.exit(main(*sys.argv[1:]))
