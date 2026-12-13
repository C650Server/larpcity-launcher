# Changelog

## 5.0.2 - 2026-12-13

### Fixed

- Made the bottom-left Build Channel control content-sized instead of stretching across the
  remaining sidebar height.
- Kept the Build Channel control anchored to the bottom of the sidebar in both Modern and Classic
  interfaces.

## 5.0.1 - 2026-12-13

### Fixed

- Replaced the malformed locked-achievement artwork with a clean vector lock icon.
- Made achievement progress bars thinner while keeping their percentage labels readable.

## 5.0.0 - 2026-12-13

### Added

- Added the Modern interface palette with mint/teal accents, rounded panels, and a dedicated
  bottom-left Build channel control.
- Added bundled achievement integration artwork, cross-version achievement tracking, and the
  launcher-managed achievements installation flow.
- Added project and community links in the Info tab with bundled Fluxer and GitHub logos.

### Changed

- Modern mode now applies its palette consistently to navigation, primary actions, cards, runtime
  rows, badges, and status controls, while Classic keeps the existing green appearance.
- Updated the bundled Linux and Windows release builds for the 5.0.0 launcher package.

## 4.3.0 - 2026-12-12

### Changed

- Restoring a save snapshot now asks for confirmation before replacing the current saves.
- The confirmation clearly warns that overwrite deletes the current save and offers **Overwrite**,
  **Create a backup and overwrite**, or **Cancel**.

## 4.2.1 - 2026-12-12

### Changed

- Snapshot actions now use the clearer **Restore save** label.
- New automatic and manual snapshots use readable date/time filenames instead of Unix timestamp
  numbers, while existing snapshots remain available and display their creation date/time.

## 4.2.0 - 2026-12-12

### Changed

- Windows Neo builds now disable the Mods page and force user mods off at launch; the Neo native
  C++ layout is not modified by the regular LARP mod manager.
- The Mods tab now uses runtime-style cards with per-mod enable/disable controls. Disabled DLL/ASI
  files remain in the selected build's `mods` folder with a `.disabled` suffix.

## 4.1.3 - 2026-12-12

### Fixed

- Versions and Saves no longer rescan large LARP folders during every UI repaint when installed
  size metadata is missing.
- Missing installed sizes are calculated in the background and cached, keeping tab navigation and
  dropdown menus responsive while the scan completes.

## 4.1.2 - 2026-12-12

### Fixed

- DittoSR can now be downloaded and installed or updated from the Runtimes page on Windows and
  Linux Proton builds.
- Linux no longer reports that there are no installable third-party DLL runtimes when DittoSR is
  selected. The verified DittoSR files are placed in the selected LARP build's `bin/dittosr`
  folder and passed to LARP through `LARP_DITTOSR_PATH` at launch.

## 4.1.1 - 2026-12-12

### Fixed

- Windows custom LARP installations no longer retain the `\\?\` extended-path prefix when
  resolving scripts, game executables, and imported installation metadata.
- Launcher self-updates now work with archives that place the platform executable inside nested
  directories, including the three-folder layout used by this release.

### Release

- Published Linux and Windows archives with the launcher executable three folders deep to verify
  nested self-update packages.

## 4.1.0 - 2026-12-11

### Added

- Added **Versions → Add existing installation** for registering an existing LARP folder without
  copying or modifying its files.
- Existing installations can use `Larp/build.txt`, local Git metadata, a downloaded release tag,
  or a custom version/name.
- Imported installations are marked separately and can be removed from the launcher without
  deleting the original LARP files.
- Added platform validation and tests for existing Linux installations and build metadata parsing.

## 4.0.0 - 2026-12-11

### Added

- Platform-aware runtime availability: unsupported optional Windows DLL integrations are now
  visibly disabled on Linux instead of offering an install action that cannot work.
- Windows Streamline installation is available independently of GPU vendor; NVIDIA-only plugins
  still remain hardware-specific.
- Windows AMD FSR 4 / FidelityFX runtime copy now describes the Windows support path rather than
  showing Linux-only Proton requirements.

### Changed

- Linux launch environments no longer apply a stale OptiScaler DXGI override from imported or old
  configuration files.
- Linux runtime installation now rejects OptiScaler, Streamline, and MFG Unlocker consistently;
  native Proton/FSR/FSR4/MVFG paths remain available.
- Updated the README and package metadata to 4.0.0.

## 3.1.0 - 2026-12-11

### Changed

- Added a dedicated **Saves** tab with installed-version-style cards for each version.
- Save snapshots now show their date and size and can be restored or deleted from their version card.
- Save imports and restores continue to create an automatic backup before changing game saves.
- Removed the separate Guides tab; the one-click integration installer remains in Game settings.

## 3.0.0 - 2026-12-11

### Added

- Modern UI is now the default launcher appearance, with clearer page hierarchy, cards, status
  indicators, and onboarding guidance.
- Settings now includes an Interface style selector for Modern or the compact Classic layout.
- Existing configuration files remain compatible; missing UI style settings default to Modern.

## 2.5.1 - 2026-12-11

### Added

- Linux Settings button to copy the current launcher to `~/.local/bin/larp-launcher`.
- Yellow Play-page notice with one-click updating when a newer launcher release is available.

### Changed

- Regular and Neo release checks now use the original GitHub repositories as the primary source.
- The matching `git.larpcity.xyz` repository is tried automatically if the primary source is unavailable.
- GitHub repository URLs, including `/releases` links, are now handled correctly.

## 2.5.0 - 2026-12-10

### Added

- Settings now allows choosing a custom parent folder for installed LARP versions, including separate
  `regular` and `neo` subfolders while keeping existing default-folder installations discoverable.

## 2.4.0 - 2026-12-10

### Added

- Optional Windows Game settings installer for Streamline, OptiScaler, and MFG Unlocker.
- Official-release downloads with GitHub SHA-256 verification when a release supplies a digest.
- Backups under `.larp-launcher-backup` before integration DLLs are replaced.
- Managed `user.env` toggles for `LARP_FG_BACKEND=streamline` and `LARP_MFG_UNLOCKER=1`.

### Fixed

- Fixed Windows batch launch commands receiving an extra pair of quotes, which caused `series-s.cmd` and `series-x.cmd` to fail immediately with exit code 1.
- Windows launcher data now uses `%LOCALAPPDATA%` instead of the Linux-style `.local/share` path, with automatic migration of existing launcher data when possible.
- Fixed Windows batch invocation so `cmd.exe` receives the script path without literal backslash-quote characters.

## 2.3.4 - 2026-12-10

### Fixed

- Fixed Windows Play launching for LARP packages that read the game folder from `game-dir.txt`.
- Windows batch scripts are no longer given the game path as an unsupported PowerShell argument.

## 2.3.3 - 2026-12-10

### Fixed

- Fixed Windows Play launching for installations whose paths contain spaces by quoting the batch script and game path as one `cmd.exe` command.
- Added a clear error when the selected Windows or Neo launcher script is missing instead of silently exiting.

## 2.3.2 - 2026-12-10

### Changed

- Regular releases now use `https://git.larpcity.xyz/larpcity/larp`.
- Neo releases now use `https://git.larpcity.xyz/larpcity/larpcity-neo`.
- Neo repository detection supports the new release server path.

### Added

- Ultrawide output resolution choices: 2560×1080, 3440×1440, 3840×1600, and 5120×1440.

## 2.3.1 - 2026-12-10

### Added

- In-launcher update checks and one-click platform-specific launcher updates with checksum verification.
- The updater replaces the running launcher only after it exits, then restarts it automatically on Linux or Windows.

## 2.3.0 - 2026-12-10

### Added

- Dedicated Game settings tab with load, edit, save, reload, and open-file actions.
- Dropdowns for resolution, frame rate, upscaling, frame generation, HDR, Reflex, texture detail,
  and stream/card memory budgets.
- Platform-aware game settings paths: Windows `<Larp build>/options.ini` and Linux
  `~/.config/larp/linux.env`.
- F10 settings guidance for display, upscaling, frame generation, HDR, memory, input, and
  graphics options.
- Delete buttons for saved `PROTONPATH` and `LARP_GAME_EXE` general settings.
- Scrollable Settings and Game settings pages for smaller windows and long configuration files.

## 2.2.2 - 2026-12-10

### Fixed

- Automatically migrate existing configurations from the old GitHub regular and Neo repositories to the new release server.

## 2.2.1 - 2026-12-10

### Changed

- Regular releases now use `https://git.gtahub.st/gamingwithhomie69/larpcity`.
- Neo releases now use `https://git.gtahub.st/gamingwithhomie69/larpcity-neo-full`.
- Release fetching supports GitHub and Forgejo/Gitea repository APIs.

## 2.2.0 - 2026-12-09

### Added

- Cross-platform save manager in Settings.
- ZIP export and import for the selected installed version.
- Open-save-folder action.
- Linux save location support through `~/.config/larp/linux.env` and `LARP_HOME`.
- Default Linux save location at `~/.local/share/larp/data/7952987A/saves/`.
- Preservation of numeric save names such as `0009000000000001`.

### Fixed

- Windows normal-mode installation now recognizes `bin/larp.exe` packages.
- Windows launches `series-x.cmd` and `series-s.cmd` correctly.
- Linux packages cannot be selected as Windows packages, and Windows packages cannot be selected as Linux packages.
- Windows Proton setup remains disabled in the native Windows build.

### Documentation

- README updated with save-manager paths and release information.
