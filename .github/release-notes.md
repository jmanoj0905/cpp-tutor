Step through C17 and C++17 programs on your Mac and see the stack, heap, pointers, output and memory errors.

## Install

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/). Your programs always run inside Docker, never directly on the Mac.

1. Download the `.dmg` below, open it and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker. On its first run the app downloads its C++ recorder, which takes about 660 MB on disk. You can write code while it downloads.
4. Press **⌘ Enter** to run the example.

## Remove

Delete the app and `~/.cache/cpp-tutor`, then remove the recorder with `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`.
