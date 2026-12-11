# DiskScope

DiskScope is a terminal-first Linux disk health monitor: a CrystalDiskInfo for
the command line. It combines sysfs enumeration, SMART data (via
`smartctl`/`nvme-cli`), a health analyzer, SQLite history and a keyboard-driven
TUI.

## Repository layout

```
src/
  main.rs            entry point: CLI dispatch, TUI launch
  lib.rs             library root (all business logic is testable here)
  config.rs          XDG config loading/validation, defaults
  device/
    model.rs         DeviceInfo, DiskType, Interface
    detector.rs      sysfs + udev + smartctl --scan detection
  smart/
    model.rs         SmartData, SmartAttribute, NvmeSmart, normalized kinds
    runner.rs        CommandRunner abstraction (system / fake for tests)
    reader.rs        smartctl / nvme-cli invocation + permission handling
    sata.rs          smartctl JSON -> SATA model
    nvme.rs          smartctl / nvme-cli JSON -> NVMe model
  health.rs          attribute interpretation, contextual findings
  wear.rs            centralized SSD wear interpretation (lifetime remaining,
                     wear consumed, NVMe percentage used, unknown)
  alerts.rs          threshold + delta rules, alert engine
  history.rs         SQLite persistence (XDG data dir), pruning, diffs
  cli/
    mod.rs           clap definition, command execution, exit codes
    output.rs        text tables and JSON envelopes
  tui/
    mod.rs           terminal lifecycle
    app.rs           TUI state machine, key handling
    theme.rs         color themes and ASCII mascots
    ui.rs            ratatui rendering
tests/               end-to-end CLI tests with fake sysfs/smartctl
packaging/           PKGBUILD, Debian packaging, install/uninstall scripts
docs/                architecture, SMART reference, troubleshooting
```

## Design principles

- **Read-only.** DiskScope never writes to a disk, never formats, never
  changes firmware or device settings. Only read commands are issued
  (`smartctl -a`, `nvme smart-log`), plus SQLite writes in the user's XDG data
  directory.
- **No silent zeros.** Every SMART field is `Option<T>`; absent data renders as
  `n/a`/gray, never `0`.
- **Contextual health.** A single nonzero attribute is a warning, not a
  death sentence. Critical status comes from the drive's own SMART verdict,
  multiple correlated indicators, or configured hard thresholds.
- **No privilege escalation.** DiskScope never calls `sudo` itself. When
  SMART access is denied it explains the problem and suggests how the user may
  grant access (sudo, capabilities, group).
- **Distro-agnostic.** Only `smartctl`/`nvme-cli` are optional runtime
  dependencies; everything else uses standard Linux interfaces.
- **Testable without hardware.** Parsers consume recorded smartctl JSON;
  the detector accepts a fake sysfs root; the reader accepts a fake command
  runner; CLI tests use a fake `smartctl` script.

## Development roadmap

| Step | Scope | Status |
| --- | --- | --- |
| 1 | Device detection (sysfs/udev) | done |
| 2 | SATA SMART parsing | done |
| 3 | NVMe SMART parsing (smartctl + nvme-cli) | done |
| 4 | Health analysis & findings | done |
| 5 | CLI (text + JSON, exit codes) | done |
| 6 | TUI (dashboard, detail, history) | done |
| 7 | SQLite history | done |
| 8 | Alert engine | done |
| 9 | Packaging (Arch, Debian, installer) | done |
| 10 | Documentation & tests | done |
