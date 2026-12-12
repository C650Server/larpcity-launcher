# LARP Launcher

Current release: **4.2.1**

LARP Launcher installs, manages, and launches LarpCity builds on Linux and Windows.

## Features

- OS-specific release filtering for Linux and Windows.
- GPU-aware Windows release selection for NVIDIA, AMD, and Intel hardware.
- Native Windows launching without Proton.
- Linux Proton discovery and setup support.
- Dedicated **Runtimes** tab for optional upscaling, frame-generation, Proton/Wine, and middleware
  runtimes.
- Dedicated **Mods** tab with runtime-style cards, per-mod enable/disable controls, version targeting,
  and direct installation into the selected LARP build's `mods` folder. Mods are unavailable for
  Windows Neo builds.
- Platform-aware runtime installer: DittoSR is available for Windows and Linux Proton builds;
  OptiScaler, NVIDIA Streamline, and MFG Unlocker remain Windows-only and are visibly disabled on Linux.
- Enable controls and original GitHub links for NVIDIA DLSS/DLSS-G, Intel XeSS/XeFG, AMD FSR 4 /
  FidelityFX, DittoSR, DXVK, VKD3D-Proton, Proton, MangoHud, and vkBasalt.
- FSR 4, XeSS/XeFG, FSR 3/FidelityFX, and Proton/VKD3D compatibility cards. These technologies
  are game/driver/compatibility-layer features, so the launcher does not pretend that a standalone
  DLL can install every feature.
- Verified runtime installer for DittoSR, Streamline, OptiScaler, and MFG Unlocker from their
  official GitHub releases, with digest verification, backups, and per-runtime toggles. DittoSR
  installs into the selected LARP build's `bin/dittosr` folder on Windows or Linux Proton.
  Streamline itself can be installed on supported AMD and Intel systems; NVIDIA-only Streamline
  plugins still require their corresponding NVIDIA hardware.
- DLSS is selectable only when the launcher detects an NVIDIA GPU. FSR and Intel XeFG are limited
  to 2× frame generation; choosing a higher multiplier is corrected with a yellow warning. DittoSR
  is an upscaler only and is not offered as a frame-generation backend. DLSS and MVFG expose up to 6×.
- User-provided MFG DLL installation into the selected Windows build.
- Cross-platform save manager with ZIP import/export, date/time-named snapshots, and numeric
  save-name preservation.
- Save snapshots can be restored or sent to another installed version; the destination is backed up first.
- Dedicated Game settings editor for Windows `options.ini` and Linux `~/.config/larp/linux.env`.
- Common Game settings dropdowns for output resolution (including 2560×1080, 3440×1440, 3840×1600,
  and 5120×1440 ultrawide modes), frame rate, upscaling, frame generation,
  HDR, Reflex, texture detail, and memory budgets.
- Release notes, logs, version management, update-over-copy installs, and checksum validation.
- Configurable version storage: choose a folder such as `D:\\LARP` or `/mnt/games/LARP`; regular
  and Neo builds are kept in separate subfolders.
- Add existing LARP installations from **Versions** without copying them; the launcher checks
  `Larp/build.txt`, reads local Git tags when available, offers matching release metadata or a
  custom label, and removes only its registration if the user later removes the entry.
- Blue UI theme with persistent settings, JSON import/export, and configurable log level.
- Modern UI is the fixed launcher layout, with consistent spacing, cards, and status indicators.
- Optional Windows-only LarpCity Neo mode for the experimental C++ builds, with a separate
  `LarpNeo` version store and launch commands.
- In-launcher update checks and one-click updates for the launcher itself.
- Linux Settings button to copy the launcher to `~/.local/bin/larp-launcher`.
- Primary release checks use the original GitHub repositories and automatically fall back to
  `git.larpcity.xyz` when the primary server is unavailable.

The launcher does not bundle third-party DLLs. Open **Runtimes** and enable the safety switch before
selecting a runtime. DittoSR can be downloaded and installed into the selected LARP build on both
Windows and Linux Proton. On Linux, Streamline, OptiScaler, and MFG Unlocker remain grayed out
because they are Windows-only integrations. Every downloadable GitHub package must provide GitHub's
SHA-256 asset digest or a matching `.sha256` sidecar; the launcher verifies the package before
extraction. Existing files are moved to
`<Larp build>/.larp-launcher-backup/` before replacement. The launcher writes only its managed
integration block to `user.env`, preserving other user settings.

The supported upstream sources are [NVIDIA DLSS](https://github.com/NVIDIA/DLSS),
[NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline),
[Intel XeSS](https://github.com/intel/xess),
[DittoSR](https://github.com/Vancete/DittoSR),
[AMD FidelityFX SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK),
[OptiScaler](https://github.com/OptiScaler/OptiScaler),
[DXVK](https://github.com/doitsujin/dxvk),
[VKD3D-Proton](https://github.com/HansKristian-Work/vkd3d-proton),
[Proton](https://github.com/ValveSoftware/Proton),
[MangoHud](https://github.com/flightlessmango/MangoHud),
[vkBasalt](https://github.com/DadSchoorse/vkBasalt), and
[MFG Unlocker](https://github.com/dashdogy/MFG-Unlocker). OptiScaler and MFG Unlocker
are third-party modifications: do not use them with online or anti-cheat games, and test one
integration at a time. The Windows installer targets regular Windows LARP builds only; Neo is not
modified by it. Linux keeps DXVK/VKD3D-Proton and the FSR/FSR4/MVFG paths managed by Proton and
the game instead of installing these optional Windows DLL integrations.

## Launcher updates

The launcher checks for updates automatically at startup. You can also open **Settings → Launcher
updates** to check manually. When one is available, **Update** downloads the platform-specific archive from the public launcher repository,
verifies its GitHub checksum when provided, replaces the running launcher after it exits, and
restarts it automatically. The Play page also shows a yellow update notice with one-click updating.
On Linux, **Settings → Launcher updates → Install launcher to ~/.local/bin** copies the current
binary to `~/.local/bin/larp-launcher` so it can be launched from the user's local application path.
The updater finds the platform launcher by filename anywhere inside the ZIP, including release
packages where it is nested three folders deep. No manual browser download is required.

## Screenshots

![Versions page](assets/1.png)

![Launcher settings](assets/2.png)

![Launcher logs](assets/3.png)

## LarpCity Neo

On Windows, enable **Settings → Build channel → Use LarpCity Neo** to switch the Versions
page to the experimental C++ repository. Neo checks
`https://github.com/larpcity/larpcity-neo` first and automatically falls back to
`https://git.larpcity.xyz/larpcity/larpcity-neo`. Regular LARP checks
`https://github.com/larpcity/larp` first and falls back to
`https://git.larpcity.xyz/larpcity/larp`. Neo releases are installed
separately from regular LarpCity versions and launch through their bundled `series-x.cmd` or
`series-s.cmd` command. Neo is experimental, Windows-only, and should always be installed in
its own `LarpNeo` folder; it does not replace a regular `Larp` install.

## Settings backup

Use **Settings → Export settings** to write `config-export.json` in the launcher data folder,
or **Import settings…** to restore a JSON settings file. The export contains launcher paths,
the active release channel, and log preferences, but never includes game files or third-party DLLs.
Use **Settings → Version storage** to choose where new LARP versions are installed. Leave it empty
to use the platform default. The launcher automatically adds `regular` and `neo` subfolders and
continues discovering versions in the previous/default folder, so changing this setting does not
hide existing installations.
On Windows the launcher data is stored in `%LOCALAPPDATA%\\larp-launcher` and configuration in
`%APPDATA%\\larp-launcher`; older `.local\\share` and `.config` launcher folders are migrated
automatically when possible.

## Existing installations

Open **Versions → Add existing installation** and choose either the installation folder itself or
the parent folder containing `Larp/` (or `LarpNeo/`). The launcher validates the platform launcher
files, reads `Larp/build.txt`, and checks local Git metadata when the folder is a checkout. The
version dialog also lists downloaded release tags so an existing folder can use the release name,
notes, date, and release page URL; **Custom version** is available for private or modified builds.
Imported folders are registered through a small `version.json` marker in the launcher’s versions
store. The original LARP folder is never copied, modified, or deleted by this feature.

## Save Manager

Open **Saves** in the sidebar to manage saves separately from launcher settings. Each installed
version is shown as a version card, with its snapshots displayed as nested cards showing the
snapshot date and time, size, and **Restore save**/**Delete snapshot** actions. The selected
version also provides **Export saves**, **Import saves…**, **Open save folder**, and **Open
exports folder**. Imports and restores create an automatic backup first. Save archives are ZIP files stored in the launcher data folder. The game save
directory is `<Larp directory>/data/7952987A/saves` on Windows. On Linux it uses
`LARP_HOME/data/7952987A/saves` from `~/.config/larp/linux.env`; when that configuration is
disabled or missing, it defaults to `~/.local/share/larp/data/7952987A/saves/`. Importing
overwrites files with matching names.

Save files such as `0009000000000001` are copied without renaming.

## Game settings

Open **Game settings** in the sidebar. The common controls edit `options.ini` inside the selected
Windows LARP build, or `~/.config/larp/linux.env` (the same path under `XDG_CONFIG_HOME`) on Linux.
Advanced values remain available in the raw editor. Stop the game before saving; most file-based
changes apply on the next launch. `PROTONPATH` and `LARP_GAME_EXE` are managed in **Settings**,
where their saved values can also be deleted.

## Build

### Linux

```bash
cargo build --release
```

The binary is written to `target/release/larp-launcher`.

### Windows

On Windows:

```powershell
cargo build --release
```

The GitHub Actions workflow also builds the Windows release automatically. A GNU cross-build from Linux is:

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Runtimes

Open **Runtimes** to enable the runtime entries that apply to the current platform. On Windows,
the verified installer places Streamline DLLs in `Larp\\bin\\streamline`, OptiScaler as
`Larp\\bin\\dxgi.dll`, and MFG Unlocker as `Larp\\bin\\winmm.dll`. It enables
`LARP_FG_BACKEND=streamline` and/or `LARP_MFG_UNLOCKER=1` in the managed `user.env` block.
The manual Windows flow can still copy a user-selected `MFGUnlocker.dll` or `winmm.dll` into the
selected version's `Larp\\mfg` directory.

On Linux, OptiScaler, Streamline, and MFG Unlocker are unavailable in the current LARP build.
DXVK and VKD3D-Proton are kept as Proton-managed runtimes; the launcher does not overwrite the
Steam compatibility tool. Enabling MangoHud sets `MANGOHUD=1`, and enabling vkBasalt
sets `ENABLE_VKBASALT=1`; those layers must already be installed by the distribution or from their
verified upstream release. FSR4 can be enabled when current Proton/VKD3D, Mesa, GPU, and game
compatibility requirements are met. On Linux AMD systems, native DLSS is not available: the Game
settings page hides that backend and converts old `LARP_UPSCALER=dlss` /
`LARP_FRAME_GENERATOR=dlss` selections to AMD `fsr`.

DLSS, XeSS, and FidelityFX entries are availability controls and source links. DittoSR is the
exception: its verified upstream package can be installed into `bin/dittosr`, and Linux launches
pass the selected folder through `LARP_DITTOSR_PATH`. The launcher never silently injects
proprietary or game-specific DLLs. The Runtimes page uses a per-runtime checkbox and an Install /
update selected action where a verified package exists.

## License

GPL-3.0-or-later. LARP game files and third-party DLLs are not included.
