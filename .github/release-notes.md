Step through C17 and C++17 programs on your Mac and see the stack, heap, pointers, output and memory errors.

## What's new in 0.2.1

This release is about speed. Your programs show up sooner, and long ones are ready much faster. Times are from an M1 Mac.

**Faster**
- Endless recursion is ready in about 1.2 seconds instead of 19.
- A long recursion such as `fib(22)` is ready in about 1.6 seconds instead of 6.4.
- A short program shows its first step in about 350 milliseconds instead of 430.

**While you wait**
- The call tree opens as soon as your program has been recorded. You can use it while the app still looks for linked shapes, graphs and tables.
- `Analysing…` stands after the tabs until everything has been found.
- When you edit or run again, the app stops working on the old run.

**Crash messages**
- Calls inside the C library now name the library instead of a line in its source code, which you don't have. Your own code still shows its file and line.

**Known problem:** programs that use pthreads do not finish recording. This is not new in 0.2.1.

**Updating from 0.2.0:** quit the app, run the `docker rmi` command under Remove to free the old recorder (about 650 MB), then replace the app. The new version downloads its own recorder on the first run. Run the command before you open the new version: it removes every version of the recorder, the new one too.

## Install

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/). Your programs always run inside Docker, never directly on the Mac.

1. Download the `.dmg` below, open it and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker. On its first run the app downloads its C++ recorder, which takes about 650 MB on disk. You can write code while it downloads.
4. Press **⌘ Enter** to run the example.

## Remove

Delete the app and `~/.cache/cpp-tutor`, then remove the recorder with `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`.
