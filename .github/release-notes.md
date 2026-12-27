Step through C17 and C++17 programs on your Mac and see the stack, heap, pointers, output and memory errors.

## What's new in 0.3.0

This release makes arrays, containers, lists, graphs and calls much easier to read, and records programs that 0.2.1 could not.

**See where your variables point**
- Arrays show the names of the variables that point into them, such as `l`, `r`, `mid` or `i`. The rows and columns of tables do too.
- An array used as a stack shows its `top` in every function.
- To turn the names off, choose *Mark indices on arrays* in the command palette.

**More programs work**
- Programs that read input get an input field. The app says when a program read past the end of what you typed.
- Programs that start threads finish recording.

**Clearer memory**
- Containers inside containers show all they hold, also while a loop goes through them.
- When a set, map or heap changes, only the new item lights up, not everything that moved.
- The variable a function returns shows while the function runs. A variable whose line has not run yet says "not set yet".
- `auto [a, b]` shows `a` and `b` as variables.

**Clearer lists, graphs and calls**
- Doubly linked and multilevel lists are drawn as lists, in rows that fit the pane. Trie nodes show their letters.
- The Graph tab keeps to one subject for the whole run and marks the node, cell or edge your program is at.
- Calls are labelled with the values they were given instead of addresses.
- A big call tree opens on the current call, at a size you can read.
- The table view is offered only where a program works a table out.

**Faster:** many long programs with large containers are ready sooner. Near the limit of 200,000 steps they can still take 10 to 30 seconds. You can step through the program meanwhile.

**Updating from an older version:** quit the app, run the `docker rmi` command under Remove to free the old recorder (about 650 MB), then replace the app. The new version downloads its own recorder on the first run. Run the command before you open the new version: it removes every version of the recorder, the new one too.

## Install

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/). Your programs always run inside Docker, never directly on the Mac.

1. Download the `.dmg` below, open it and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker. On its first run the app downloads its C++ recorder, which takes about 650 MB on disk. You can write code while it downloads.
4. Press **⌘ Enter** to run the example.

## Remove

Delete the app and `~/.cache/cpp-tutor`, then remove the recorder with `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`.
