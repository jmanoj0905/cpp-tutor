Step through C17 and C++17 programs on your Mac and see the stack, heap, pointers, output and memory errors.

## What's new in 0.2.0

**Memory**
- Pointers show the exact address they hold, and each arrow ends on that very element or field. Bad pointers (null, freed, past the end) are marked in red and say why.
- References say in plain words what they refer to. Click one to see the address.
- Arrays, vectors, deques and grids carry an index for every element.
- Variables and containers read "not set yet" until their line runs, and "destroyed" once a container is gone. 64-bit numbers, enums and bit fields are exact.

**Code and controls**
- The lines that just ran and run next are tagged, and the code follows along. Rest the pointer on a name to see its value.
- **Over** and **Out** cross or leave a call, and breakpoints have their own buttons.
- Every compile error is listed with its line and a hint, and stays while you fix it.
- A start screen with examples and recent files. Unsaved work is asked about, and kept if the app closes.
- Normal line numbers by default, and settings are remembered.

**Call tree and graphs**
- Calls show what they were passed and what they returned, the same way in the tree, the log and the details.
- Trees keep their shape, doubly linked lists are drawn as a row, and labels no longer overlap.
- Every view has a legend.

**Updating from 0.1.0:** quit the app, run the `docker rmi` command under Remove to free the old recorder (about 660 MB), then replace the app. It downloads its new recorder on the first run.

## Install

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/). Your programs always run inside Docker, never directly on the Mac.

1. Download the `.dmg` below, open it and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker. On its first run the app downloads its C++ recorder, which takes about 660 MB on disk. You can write code while it downloads.
4. Press **⌘ Enter** to run the example.

## Remove

Delete the app and `~/.cache/cpp-tutor`, then remove the recorder with `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`.
