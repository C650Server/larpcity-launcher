# Changelog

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
