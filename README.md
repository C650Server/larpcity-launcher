# LARP Launcher

LARP Launcher installs, manages, and launches LarpCity builds on Linux and Windows.

## Features

- OS-specific release filtering for Linux and Windows.
- GPU-aware Windows release selection for NVIDIA, AMD, and Intel hardware.
- Native Windows launching without Proton.
- Linux Proton discovery and setup support.
- Built-in guides for NVIDIA Streamline, MFG Unlocker, and OptiScaler/OptiFiner.
- User-provided MFG DLL installation into the selected Windows build.
- Release notes, logs, version management, update-over-copy installs, and checksum validation.

The launcher does not bundle or download third-party Streamline, MFG Unlocker, or OptiScaler DLLs. Bring your own files and follow their licenses.

![LARP Launcher](assets/1.png)
![LARP Launcher](assets/2.png)
![LARP Launcher](assets/3.png)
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
