Step through C17 and C++17 programs on Windows, Linux or a Mac and see the stack, heap, pointers, output and memory errors.

## What's new in 0.6.0

**A dark theme.** The app now opens in dark, with the same meanings as before: yellow is current or just changed, blue is resolved or selected, red is an error.

**Switch it any time.** Press **⌘ K** (**Ctrl K** on Windows and Linux), type `theme` and choose:

- **Theme: Dark**
- **Theme: Light**, the look the app had until now
- **Theme: Same as the system**, which changes along with your computer

The same three are in the **View** menu. The app remembers your choice.

**Also fixed**
- The list of suggestions in the editor has its whole border.
- The tooltip on a DP table's `heat` button describes the shading correctly in both themes.

Windows and Linux are still a preview, so tell us what goes wrong in an [issue](https://github.com/jmanoj0905/cpp-tutor/issues).

## Which file

| Computer | Download |
|---|---|
| Windows, Intel or AMD | `windows-x64-setup.exe` |
| Windows on ARM (Snapdragon) | `windows-arm64-setup.exe` |
| Ubuntu, Debian and the like, Intel or AMD | `linux-x64.deb` |
| Ubuntu, Debian and the like, ARM | `linux-arm64.deb` |
| Any other Linux | `linux-x64.AppImage` or `linux-arm64.AppImage` |
| Mac with Apple silicon | `arm64.dmg` |

The Windows `.zip` files hold the app alone, for a computer where you can't install.

Your programs always run inside Docker, never directly on your computer. On its first run the app downloads its C++ recorder, which takes about 650 MB on disk. You can write code while it downloads.

## Install on Windows

You need Windows 10 (22H2) or 11 and [Docker Desktop](https://docs.docker.com/desktop/setup/install/windows-install/), which sets up WSL 2 for you.

1. Run the `setup.exe`. It needs no administrator.
2. The app has no paid certificate, so Windows may say it "protected your PC". Click **More info**, then **Run anyway**.
3. Start Docker Desktop and wait until it says it is running.
4. Open **CPP-TUTOR** from the Start menu and press **Ctrl Enter** to run the example.

On Windows on ARM the app was tested, but not yet together with Docker: Docker Desktop for ARM is itself an early version.

## Install on Linux

You need Ubuntu 22.04 or Debian 12 or later, or another Linux with glibc 2.35 or later, and [Docker Engine](https://docs.docker.com/engine/install/) or Docker Desktop. Docker from the Snap store can't see the app's folder.

1. Install the package: `sudo apt install ./cpp-tutor-0.6.0-linux-x64.deb`. For the AppImage, `chmod +x` it and run it.
2. If `docker ps` says you have no permission, run `sudo usermod -aG docker $USER` and restart the computer. Docker Desktop and rootless Docker don't need it.
3. Open **CPP-TUTOR** from your applications and press **Ctrl Enter** to run the example.

## Install on a Mac

You need an Apple Silicon Mac with macOS 13 or later, and [OrbStack](https://orbstack.dev) or [Docker Desktop](https://www.docker.com/products/docker-desktop/).

1. Open the `.dmg` and drag **cpp-tutor** to **Applications**.
2. Open it. This release is not signed with an Apple Developer ID, so macOS blocks it the first time. Click **Done**, then go to **System Settings > Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.
3. Start Docker, then press **⌘ Enter** to run the example.

**Updating from 0.5.0:** quit the app and replace it. The recorder is the same, so there is nothing to download.

**Updating from 0.3.0 or 0.4.0:** quit the app and replace it. The recorder has a new name and the same contents, so it is there in a moment.

**Updating from 0.2.1 or older:** quit the app, run the `docker rmi` command under Remove to free the old recorder (about 650 MB), then replace the app.

## Remove

- **Windows:** uninstall CPP-TUTOR in Settings, and delete `%LOCALAPPDATA%\cpp-tutor` and `%APPDATA%\cpp-tutor`.
- **Linux:** `sudo apt remove cpp-tutor`, or delete the AppImage. Then delete `~/.cache/cpp-tutor` and `~/.config/cpp-tutor`.
- **Mac:** delete the app and `~/.cache/cpp-tutor`.

Then remove the recorder: `docker rmi $(docker images -aq ghcr.io/jmanoj0905/cpp-tutor-recorder)`, in PowerShell on Windows.
