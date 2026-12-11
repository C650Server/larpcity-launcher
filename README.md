# LARP Launcher

Current release: **3.1.0**

LARP Launcher installs, manages, and launches LarpCity builds on Linux and Windows.

## Features

- OS-specific release filtering for Linux and Windows.
- GPU-aware Windows release selection for NVIDIA, AMD, and Intel hardware.
- Native Windows launching without Proton.
- Linux Proton discovery and setup support.
- One-click optional Windows integration installer for NVIDIA Streamline, MFG Unlocker, and
  OptiScaler/OptiFiner in Game settings.
- Optional Windows integration installer for Streamline, OptiScaler, and MFG Unlocker from their
  official GitHub releases, with digest verification, backups, and per-tool Game settings toggles.
- User-provided MFG DLL installation into the selected Windows build.
- Cross-platform save manager with ZIP import/export and numeric save-name preservation.
- Dedicated Game settings editor for Windows `options.ini` and Linux `~/.config/larp/linux.env`.
- Common Game settings dropdowns for output resolution (including 2560×1080, 3440×1440, 3840×1600,
  and 5120×1440 ultrawide modes), frame rate, upscaling, frame generation,
  HDR, Reflex, texture detail, and memory budgets.
- Release notes, logs, version management, update-over-copy installs, and checksum validation.
- Configurable version storage: choose a folder such as `D:\\LARP` or `/mnt/games/LARP`; regular
  and Neo builds are kept in separate subfolders.
- Blue UI theme with persistent settings, JSON import/export, and configurable log level.
- Modern UI is the default; **Settings → Interface style** can switch to the compact Classic layout
  used by older launcher versions.
- Optional Windows-only LarpCity Neo mode for the experimental C++ builds, with a separate
  `LarpNeo` version store and launch commands.
- In-launcher update checks and one-click updates for the launcher itself.
- Linux Settings button to copy the launcher to `~/.local/bin/larp-launcher`.
- Primary release checks use the original GitHub repositories and automatically fall back to
  `git.larpcity.xyz` when the primary server is unavailable.

The launcher does not bundle third-party DLLs. On Windows, **Game settings → Optional Windows
integrations** can download and install a selected tool only after you enable it and press
**Install / update selected tools**. Downloads are taken from the official project repositories,
and a SHA-256 digest is checked when GitHub supplies one. Existing files are moved to
`<Larp build>/.larp-launcher-backup/` before replacement. The launcher writes only its managed
integration block to `user.env`, preserving other user settings.

The supported upstream release pages are [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline/releases),
[OptiScaler](https://github.com/optiscaler/OptiScaler/releases), and
[MFG Unlocker](https://github.com/dashdogy/MFG-Unlocker/releases). OptiScaler and MFG Unlocker
are third-party modifications: do not use them with online or anti-cheat games, and test one
integration at a time. The installer targets regular Windows LARP builds only; Neo and Linux are
not modified by it.

## Launcher updates

The launcher checks for updates automatically at startup. You can also open **Settings → Launcher
updates** to check manually. When one is available, **Update** downloads the platform-specific archive from the public launcher repository,
verifies its GitHub checksum when provided, replaces the running launcher after it exits, and
restarts it automatically. The Play page also shows a yellow update notice with one-click updating.
On Linux, **Settings → Launcher updates → Install launcher to ~/.local/bin** copies the current
binary to `~/.local/bin/larp-launcher` so it can be launched from the user's local application path.
No manual browser download is required.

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

## Save Manager

Open **Saves** in the sidebar to manage saves separately from launcher settings. Each installed
version is shown as a version card, with its snapshots displayed as nested cards showing the
snapshot date, size, and restore/delete actions. The selected version also provides **Export
saves**, **Import saves…**, and **Open save folder**. Imports and restores create an automatic
backup first. Save archives are ZIP files stored in the launcher data folder. The game save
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

## Windows frame generation

Open **Game settings → Optional Windows integrations** for the guided installer. The installer
places Streamline DLLs in `Larp\\bin\\streamline`,
OptiScaler as `Larp\\bin\\dxgi.dll`, and MFG Unlocker as `Larp\\bin\\winmm.dll`. It enables
`LARP_FG_BACKEND=streamline` and/or `LARP_MFG_UNLOCKER=1` in the managed `user.env` block.
The manual Settings flow can still copy a user-selected `MFGUnlocker.dll` or `winmm.dll` into
the selected version's `Larp\\mfg` directory.

## License

GPL-3.0-or-later. LARP game files and third-party DLLs are not included.
