# cpp-tutor

A Rust desktop visualizer for C17 and C++17, for Windows, Linux and Apple Silicon Macs. Step through a program to see the stack, heap, globals, references, output and memory errors. Explore recursive calls, linked structures, priority queues, graphs and dynamic programming tables.

## Install

Pick the file for your computer from [Releases](https://github.com/jmanoj0905/cpp-tutor/releases). Windows and Linux are in the newest pre-release.

| Computer | File | Also needs |
|---|---|---|
| Windows 10 (22H2) or 11 | `windows-x64-setup.exe`, or `windows-arm64-setup.exe` on ARM | Docker Desktop |
| Ubuntu 22.04, Debian 12 or later | `linux-x64.deb` or `linux-arm64.deb` | Docker Engine or Docker Desktop |
| Another Linux with glibc 2.35 or later | `linux-x64.AppImage` or `linux-arm64.AppImage` | Docker Engine or Docker Desktop |
| Apple Silicon Mac, macOS 13 or later | `arm64.dmg` | Docker Desktop or OrbStack |

The apps are not signed. On Windows, click **More info > Run anyway** if SmartScreen stops the setup. On a Mac, allow the first launch in **System Settings > Privacy & Security > Open Anyway**. On Linux, your user has to be allowed to use Docker: with Docker Engine, usually by being in the `docker` group. With Docker running, the first launch also downloads the recorder image (about 650 MB on disk).

## Build from source

Install stable Rust with Cargo and Docker, and start Docker.

On a Mac, also install the Xcode command line tools. Then, from the repository root, run

```sh
./run.sh
```

The first run builds the Linux recorder image and the macOS app. Later runs reuse the image and Cargo build cache. To build without opening a window, use `./install.sh`. The unsigned bundle is at `~/.cache/cpp-tutor/dist/cpp-tutor.app`. You can copy it to Applications.

On Windows and Linux, build the recorder and start the app:

```sh
docker build -t cpp-tutor-recorder:dev recorder/
cargo run --release --locked -p cpp-tutor-app
```

`scripts/package-windows.sh` and `scripts/package-linux.sh` make the installers. Rebuild the image after recorder changes and restart the app.

The editor works offline. **Visualize runs C and C++ in Docker**, including compilation. The desktop does not require a web server, Python, Node or a browser. Stopping Docker never switches execution to your own computer.

## Try a program

On Windows and Linux, press **Ctrl** where this says **⌘**.

1. Open the app and pick an example, use **Open**, or paste your own code. A `.c` file is C and everything else is C++, which the **Language** menu can change. Then press **⌘ Enter**.
2. Step with **←** and **→**, cross a call with **↓** and leave it with **↑**, or drag the timeline. The line tagged **ran** has just run and **next** runs next. Click a line to set a breakpoint, or click it again to remove it, and jump between breakpoints with **⇧ ←** and **⇧ →**. Rest the pointer on a name to see its value.
3. Inspect the **Memory** view or press **T** for the **Call Tree** (as a tree or a log). Every pointer shows its exact address, with an arrow to what it points at. Linked lists, trees and tries are drawn at the top of the heap, and DP tables inside their variable once you press its **dp** button. The functions that wait for a call stay open below it until you fold them. Programs that use a graph also get a **Graph** tab. **Legend** explains the colours and marks of the view you are in. Clicking a node inspects it without moving playback.
4. **Esc** closes the active popup or stops recording, and **⌘ E** returns to the code. **⌘ K** opens commands and settings, and **?** lists the shortcuts. The app is dark; the **View** menu has a light theme, and one that goes with the system.

Try [recursive Fibonacci](tests/fixtures/recursion/fib.cpp), [Dijkstra](tests/fixtures/graph/dijkstra.cpp) or [edit distance](tests/fixtures/dp/edit-distance.cpp). Source and output can remain in the local recording cache at `~/.cache/cpp-tutor/runs` (`%LOCALAPPDATA%\cpp-tutor\runs` on Windows). Avoid using secrets.

## Development

```sh
export CARGO_TARGET_DIR="$HOME/.cache/cpp-tutor/target"
cargo test --release --locked --workspace
cargo run --release --locked -p cpp-tutor-cli -- show tests/fixtures/recursion/fib.cpp --step 2
```

The [Rust workspace](crates/README.md) contains the recorder client, binary trace format, replay engine, analysis and layout code, CLI and egui desktop. The [recorder](recorder/Dockerfile) uses GCC and patched Valgrind to produce the binary log. Steps show while the program is still being recorded, up to 200,000 of them.

After pulling a change under `recorder/`, rebuild the recorder image: `docker build -t cpp-tutor-recorder:dev recorder/`. An app and an image from different versions do not work together.

## Original web app

The previous React, FastAPI and Docker application, hosted deployment files and VS Code extension are preserved on [legacy-web](https://github.com/jmanoj0905/cpp-tutor/tree/legacy-web) at `eb2aa6b`. Use a separate checkout to run it alongside the desktop.

```sh
git fetch origin legacy-web
git worktree add --detach ../cpp-tutor-web FETCH_HEAD
cd ../cpp-tutor-web
git submodule update --init --recursive
./run.sh
```

See the [comparison results and known differences](MIGRATION.md) before comparing step numbers between versions.
