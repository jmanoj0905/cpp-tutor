Step through C17 and C++17 programs on your Mac and see the stack, heap, pointers, output and memory errors.

## What's new in 0.4.0

This release fixes what got in a learner's way in 73 practice programs, and makes the window calmer.

**A calmer window**
- The title bar holds the name and the Visualize button. The file, the language and Open are in the menu bar.
- Functions that wait for a call stay open until you fold them.
- Every variable starts as a plain array or list. Press its `dp` button to see a DP table.
- Lists inside lists take one row each, pairs read `(1, 4)`, and a string is shown as its text.
- **Esc** no longer leaves the run. **⌘ E** goes back to your code.

**Values you can trust**
- A variable declared inside a loop says "not set yet" in each round until its line has run, instead of showing the value of the round before.
- In `for (auto i : a)`, `i` is no longer drawn as an index into the array.
- What has no value yet is never marked as changed, and a function's closing brace is a step only when the function ends.
- Variables that the compiler makes are hidden.

**Clearer trees and graphs**
- **Fit** always shows the whole call tree, and names the running call below it.
- Trees in the heap shrink until all of them show. The end of a word in a trie has a double border.
- In the Graph tab, only the nodes the running function works on are yellow.

**Plainer messages**
- When your code uses something from C++20 or C++23, such as `contains` on a set, the compile error says that cpp-tutor compiles C++17.
- A run that ends early says how: no value returned, an impossible division, or a program that gave up.
- When `main` finishes, the heap says how many blocks were never freed.

**Updating from an older version:** quit the app, run the `docker rmi` command under Remove to free the old recorder (about 650 MB), then replace the app. The new version downloads its own recorder on the first run. Run the command before you open the new version: it removes every version of the recorder, the new one too.

## Install

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/). Your programs always run inside Docker, never directly on the Mac.

1. Download the `.dmg` below, open it and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker. On its first run the app downloads its C++ recorder, which takes about 650 MB on disk. You can write code while it downloads.
4. Press **⌘ Enter** to run the example.

## Remove

Delete the app and `~/.cache/cpp-tutor`, then remove the recorder with `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`.
