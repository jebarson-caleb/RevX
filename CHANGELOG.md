# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.3] - 2026-12-19

### Fixed

- The Linux no-install launcher uses Python 3 for release metadata and gives prerequisite guidance before launching. GitHub prerelease archives still require a matching SHA-256 digest. (#33)
- Ubuntu-family one-shot plans warn that erasing the staging disk can partially wipe the system before failing. Arming requires an explicit keep-disk acknowledgment when RevX cannot verify separate staging, even when the plan enables `toram`. (#34)
- Portable desktop windows display the RevX icon, keep the system awake while running, and explain mistyped confirmation phrases without weakening the exact-match gates. (#35)
- The PowerShell launcher recognizes x64 hosts in Windows PowerShell 5.1. (#32)

### Verified

- Disposable Ubuntu UEFI VMs verified the staging safeguards, installer startup, one-shot fallback, and cleanup. A Nobara live VM exercised the Linux no-install launcher without `jq`.

## [0.1.2] - 2026-12-14

### Added

- Windows 11 Setup staging from Linux. RevX reads a user-supplied UDF ISO, verifies copies on an existing FAT32 partition on a separate disk, splits oversize Windows images, and arms Microsoft's boot loader once using its media BCD.
- Support for compatible NixOS live ISOs through the custom ISO picker. RevX uses the ISO's GRUB loader and supplies a staging-volume mount to its systemd initramfs.
- **Restart into installer** in the desktop app. A typed confirmation and firmware readback are required.

### Verified

- Completed Nobara 44 → Windows 11 Education N 25H2 → NixOS 26.11 GNOME in one QEMU/OVMF VM using the desktop app on both source systems. Each installed OS cold-booted with the staging disk disconnected. See [Physical Testing](docs/PHYSICAL_TESTING.md#v012-desktop-switch-verification).
- Standard builds continue to block firmware changes. The Windows 11 target requires Linux, an empty separate FAT32 staging partition, and `wimlib-imagex`. The tested NixOS path requires FAT32 staging and Secure Boot disabled. Physical laptop compatibility needs separate testing.

## [0.1.1] - 2026-12-13

### Added

- Host one-shot boot of a verified official Linux live installer (`nousb boot plan | arm | status | cleanup`). Arming exists only in builds with `real-windows-boot` or `real-linux-boot` and requires the typed phrase `BOOT ONCE INTO <profile>`. Windows uses `bcdedit` `{fwbootmgr} bootsequence`; Linux uses `efibootmgr --create-only` plus `--bootnext`. The persistent boot order is never changed, and any failed step rolls back every completed step.
- Live-boot recipe derived from the ISO's own GRUB configuration (casper and dracut families), with `iso-scan/filename=` and RAM copy when memory allows.
- Desktop "Boot once" view and Tauri commands for the same plan, status, arm, and cleanup flow (arm and cleanup only with the desktop `real-boot` feature).
- `docs/PHYSICAL_TESTING.md`, open-source licenses (Apache-2.0 OR MIT), security policy, code of conduct, contributing guide, and issue/PR templates.

- `scripts/vm/linux_host_boot_rehearsal.py`: a disposable KVM + OVMF rehearsal of the real Linux arm → one boot → return → cleanup cycle, with and without Secure Boot.
- `nousb boot plan custom --iso <path> [--sha256 <hex>]`: one-shot boot of a Linux live ISO you supply. The recipe comes from the ISO's own GRUB configuration (casper and dracut only), missing loaders are blockers, and arming enforces the supplied SHA-256.
- `nousb boot plan windows-11 [--iso <path>]`: a plan-only assessment for Windows Setup as the target. It checks the ISO and the host, creates nothing, and `boot arm` refuses it in every build.
- `nousb image status <profile>`, and download, local-ISO, and custom-ISO controls in the desktop "Boot once" view.
- Native ISO picker in the desktop app. Selecting the custom Linux target opens it automatically.
- Verified a real Ubuntu 26.04.1 → Nobara 44 switch with the packaged Linux desktop in a disposable x86-64 UEFI VM. The installer replaced the virtual Ubuntu disk and Nobara cold-booted with the staging disk detached.

### Fixed

- Windows hosts whose registry has no `PEFirmwareType` (seen on Windows 11 build 26300) were reported as non-UEFI, which blocked every plan. Firmware type now falls back to `%firmware_type%` and `GetFirmwareType`.
- A download that was killed left `download.lock` behind and blocked every later download of that image. `image status` now checks process liveness and reports `downloading: false` for stale, empty, or unparseable locks without modifying files, and download acquisition removes stale locks before acquiring.
- `boot plan` reported `Ready: yes` on Linux hosts without `efibootmgr`, and arming then failed and rolled back. The plan now lists the missing tool as a blocker.
- The plan's copy step printed the staging path without a separator (`/bootNoUSB/...`) when the staging root had no trailing slash.
- `pnpm tauri build` failed because `@tauri-apps/api` (2.11) did not match the `tauri` crate (2.12). The npm package is now pinned to 2.12.3.
- Suppressed Windows console windows for PowerShell and boot tools invoked by the desktop. The change still needs verification in a live Windows desktop session.
- Refresh the boot plan and transaction status after arming or cleanup.

### Changed

- `nousb doctor` reports whether real boot adapters are compiled in.
- The checked-in desktop preview fixture no longer contains local file-system paths.
- Installer profiles are now parsed with `toml` and `serde` instead of a hand-written parser. Unknown fields in a profile are rejected, and a snapshot test pins the parsed contents of every embedded profile. The profile files and `catalog validate` output are unchanged.

## [0.1.0]

- Safe planning, verified acquisition and staging, disposable-VM rehearsal evidence, and simulated execution. No host boot changes.
