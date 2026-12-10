# LARP Launcher

Current release: **2.2.2**

LARP Launcher installs, manages, and launches LarpCity builds on Linux and Windows.

## Features

- OS-specific release filtering for Linux and Windows.
- GPU-aware Windows release selection for NVIDIA, AMD, and Intel hardware.
- Native Windows launching without Proton.
- Linux Proton discovery and setup support.
- Built-in guides for NVIDIA Streamline, MFG Unlocker, and OptiScaler/OptiFiner.
- User-provided MFG DLL installation into the selected Windows build.
- Cross-platform save manager with ZIP import/export and numeric save-name preservation.
- Release notes, logs, version management, update-over-copy installs, and checksum validation.
- Blue UI theme with persistent settings, JSON import/export, and configurable log level.
- Optional Windows-only LarpCity Neo mode for the experimental C++ builds, with a separate
  `LarpNeo` version store and launch commands.

The launcher does not bundle or download third-party Streamline, MFG Unlocker, or OptiScaler DLLs. Bring your own files and follow their licenses.

## Screenshots

![Versions page](assets/1.png)

![Launcher settings](assets/2.png)

![Launcher logs](assets/3.png)

## LarpCity Neo

On Windows, enable **Settings → Build channel → Use LarpCity Neo** to switch the Versions
page to the experimental C++ repository at `https://git.gtahub.st/gamingwithhomie69/larpcity-neo-full`. Neo releases are installed
separately from regular LarpCity versions and launch through their bundled `series-x.cmd` or
`series-s.cmd` command. Neo is experimental, Windows-only, and should always be installed in
its own `LarpNeo` folder; it does not replace a regular `Larp` install.

## Settings backup

Use **Settings → Export settings** to write `config-export.json` in the launcher data folder,
or **Import settings…** to restore a JSON settings file. The export contains launcher paths,
the active release channel, and log preferences, but never includes game files or third-party DLLs.

## Save manager

Settings includes **Export saves**, **Import saves…**, and **Open save folder** for the selected
installed version. Save archives are ZIP files stored in the launcher data folder. The game save
directory is `<Larp directory>/data/7952987A/saves` on Windows. On Linux it uses
`LARP_HOME/data/7952987A/saves` from `~/.config/larp/linux.env`; when that configuration is
disabled or missing, it defaults to `~/.local/share/larp/data/7952987A/saves/`. Importing
overwrites files with matching names.

Save files such as `0009000000000001` are copied without renaming.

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

Open **Settings → Guides** for the current instructions. In short, personal settings belong in `Larp\\user.ps1` or `user.env`. The launcher can copy a user-selected `MFGUnlocker.dll` or `winmm.dll` into the selected version's `Larp\\mfg` directory and enable `LARP_MFG_UNLOCKER=1`.

## License

GPL-3.0-or-later. LARP game files and third-party DLLs are not included.
