# NoUSB OS Switcher

Boot an official OS installer once, without a USB stick, and always fall back to the OS you already have.

NoUSB downloads a pinned official installer image, verifies its exact size, SHA-256, and vendor signature, and plans every change before making it. On a Windows or Linux UEFI PC it can then select that installer for **exactly one boot**, using the firmware's own one-shot mechanism (UEFI `BootNext` / Windows `bcdedit bootsequence`). Your default boot entry and boot order are never changed, so the next reboot returns to your current OS.

> **Status: pre-release, physical testing.** Default builds and standard release archives support inspection, verification, planning, and simulation. Use a release archive labeled `boot-enabled` or explicitly build the real boot backend to arm a one-time installer boot. Elevation, a passing preflight, and a typed confirmation phrase are required. See [Physical Testing](docs/PHYSICAL_TESTING.md).

## What works today

| | Default build | `real-*-boot` build |
| --- | --- | --- |
| Inspect firmware, Secure Boot, encryption, ESP, boot entries (read-only) | yes | yes |
| Download and verify Ubuntu 24.04.4 and Fedora 44 (size, SHA-256, OpenPGP) | yes | yes |
| `nousb boot plan`: exact files, firmware entry, GRUB config, blockers | yes | yes |
| Use an ISO you already have (`--iso`), including compatible casper, dracut, and NixOS live ISOs | plan only | yes |
| Windows 11 as the target (`boot plan windows-11`) | plan only | from Linux with a separate empty FAT32 staging partition |
| `nousb boot arm`: one-shot boot into the live installer | refused | Windows/Linux UEFI, typed phrase |
| `nousb boot cleanup`: remove the entry and every staged file | refused | yes |
| Guided TUI (`nousb tui`) and desktop app (Tauri) | yes | desktop needs `real-boot` |
| Disposable-VM evidence (QEMU/OVMF one-shot, fallback, power-loss matrix) | yes | yes |

The v0.1.2 desktop app completed **Nobara 44 → Windows 11 25H2 → NixOS 26.11** in a disposable UEFI VM. Use the boot-enabled archive for the OS you are currently running. Open **Boot once**, select the target and ISO, and review the preflight before arming. Use **Restart into installer** after the app confirms the one-time entry. The official installer handles disk selection, partitioning, and installation. [Hardware requirements and VM verification](docs/PHYSICAL_TESTING.md#v012-desktop-switch-verification)

## Launch RevX without installing it

Run the command for the OS you are currently using. The launcher fetches the most recently published GitHub release, including prereleases, verifies the archive's SHA-256, opens RevX, and removes the temporary files when you close the app. Both commands are for x86-64 PCs. Windows needs WebView2.

**Linux terminal**

You need Python 3, WebKitGTK 4.1, and a graphical session. If a library is missing, install `libwebkit2gtk-4.1-0` on Ubuntu/Debian or `webkit2gtk4.1` on Fedora. For a terminal-only check, pass `-- --doctor` after `bash -c "$launcher"`. The check only needs the terminal tools and Python 3.

```bash
launcher=$(curl -fsSL --proto '=https' --proto-redir '=https' https://raw.githubusercontent.com/jebarson-caleb/RevX/main/scripts/launch.sh) &&
  bash -c "$launcher"
```

**Windows PowerShell**

```powershell
$launcher = Invoke-RestMethod -Uri 'https://raw.githubusercontent.com/jebarson-caleb/RevX/main/scripts/launch.ps1' -ErrorAction Stop
& ([scriptblock]::Create($launcher))
```

### Help test RevX on a real PC

Have a backed-up x86-64 UEFI PC running Linux or Windows? Run the command for your current OS to open the latest boot-enabled RevX release. In **Boot once**, select your target OS and ISO, review the preflight, and follow the typed confirmations. [Physical testing guide](https://github.com/jebarson-caleb/RevX/blob/main/docs/PHYSICAL_TESTING.md)

**Ubuntu / Casper erase-disk testing:** Stage the ISO on a separate, unencrypted physical disk and leave that disk intact in the installer. This applies to Ubuntu Desktop, Ubuntu Server, and Ubuntu-family custom ISOs: even when `toram` succeeds, erasing the staging disk can fail after Ubuntu has already wiped boot or filesystem signatures and left the current OS unbootable. An 8 GiB machine boots Ubuntu 24.04.4 Desktop without `toram`.

**Linux (Bash)**

```bash
launcher=$(curl -fsSL --proto '=https' --proto-redir '=https' https://raw.githubusercontent.com/jebarson-caleb/RevX/main/scripts/launch.sh) &&
  bash -c "$launcher" -- --boot-enabled
```

**Windows (PowerShell)**

```powershell
& ([scriptblock]::Create((irm 'https://raw.githubusercontent.com/jebarson-caleb/RevX/main/scripts/launch.ps1' -ErrorAction Stop))) -BootEnabled
```

Share your PC model, current OS, target OS, and what happened, even if it worked. Use GitHub Issues for launcher problems. [Physical test report](https://github.com/jebarson-caleb/RevX/issues/new?template=physical_test_report.yml) · [GitHub Issues](https://github.com/jebarson-caleb/RevX/issues)

After rebooting back into the original OS, use the same boot-enabled command to open RevX and use **Clean up**. The Linux launcher keeps RevX state in `${XDG_DATA_HOME:-$HOME/.local/share}/NoUSB`. Windows uses `%LOCALAPPDATA%\NoUSB`. Set `NOUSB_PROJECT_DIR` to resume state from an existing RevX workspace.

## Physical testing, short version

```sh
cargo build --release -p nousb --features real-windows-boot     # or real-linux-boot
nousb image download ubuntu-24.04-desktop                        # or: --iso <copy you already have>
nousb boot plan ubuntu-24.04-desktop                             # must say "Ready: yes"
nousb boot arm ubuntu-24.04-desktop "<exact phrase from the plan>"  # elevated, same staging root
# reboot, try the live system, reboot back, then:
nousb boot cleanup "CLEAN UP NOUSB BOOT"
```

## Quick Start

```sh
cargo run -p nousb -- doctor
cargo run -p nousb -- tui
cargo run -p nousb -- system inspect
cargo run -p nousb -- catalog list
cargo run -p nousb -- catalog validate
cargo run -p nousb -- workflow assess ubuntu-24.04-desktop
cargo run -p nousb -- workflow assess-fake windows-bitlocker ubuntu-24.04-desktop
cargo run -p nousb -- --json image manifest ubuntu-24.04-desktop
cargo run -p nousb -- image probe ubuntu-24.04-desktop
cargo run -p nousb -- vm doctor
cargo run -p nousb -- vm rehearse windows-bcd-bootsequence ubuntu-24.04-desktop
cargo run -p nousb -- vm qemu plan-smoke
cargo run -p nousb -- vm qemu plan-ubuntu-netboot
cargo run -p nousb -- vm qemu plan-ubuntu-full-ram
cargo run -p nousb -- vm qemu plan-ubuntu-uefi-full-ram
cargo run -p nousb -- vm qemu plan-runtime
cargo run -p nousb -- vm qemu plan-current-os-one-shot
cargo run -p nousb -- plan boot-once ubuntu-24.04-desktop
cargo run -p nousb -- system inspect-fake windows-bitlocker
cargo run -p nousb -- plan-fake linux-luks-low-space boot-once ubuntu-24.04-desktop
cargo run -p nousb -- --interrupt-after 2 simulate boot-once ubuntu-24.04-desktop
cargo run -p nousb -- --rollback --interrupt-after 2 simulate boot-once ubuntu-24.04-desktop
cargo run -p nousb -- reports list
cargo run -p nousb -- diagnostics export
cargo run -p nousb -- dashboard export
cargo run -p nousb -- --json plan boot-once ubuntu-24.04-desktop
cargo run -p nousb -- --dry-run plan replace-os ubuntu-24.04-desktop
cargo run -p nousb -- recovery-pack create
```

## Resuming Work

Start with `START_HERE.md`, then `TODO.md` and `docs/HANDOFF.md`. They capture the current project state, verified commands, next steps, and a fresh-chat prompt.

## Desktop Preview

Run `cargo run -p nousb -- tui` for the cross-platform guided terminal application. It provides host summary, profile selection, no-USB feasibility assessment, official artifact manifests and probes, typed download/staging gates, boot-plan previews, and read-only display of disposable VM plans/evidence. It deliberately exposes no host install or boot executor.

Open `apps/desktop/preview.html` in a browser for a dependency-free dashboard preview. It mirrors the current safe CLI/TUI surface: catalog validation, fake scenarios, plan previews, persisted reports, and diagnostic bundles.

## Project Layout

- `crates/nousb-core`: operation model, planner, risk gates, catalog, journal, recovery pack.
- `crates/nousb-cli`: working CLI.
- `crates/nousb-platform-*`: read-only Windows/Linux inventory adapters plus the excluded macOS scaffold.
- `crates/nousb-installer-profiles`: versioned TOML installer profiles and catalog facade.
- `apps/desktop`: Tauri/React source scaffold plus dependency-free dashboard preview.
- `docs`: architecture, safety, testing, recovery, and the original master prompt.

## Safety Status

Real boot changes use these opt-in build features, also used by the `boot-enabled` release archives:

- `real-windows-boot`
- `real-linux-boot`
- `real-macos-boot`
- `destructive-tests`
- `technician-mode`

## Current CLI

```text
nousb tui
nousb system inspect
nousb system inspect-fake <scenario>
nousb catalog list
nousb catalog validate
nousb workflow assess <profile>
nousb workflow assess-fake <scenario> <profile>
nousb image manifest <profile>
nousb image probe <profile>
nousb image verify-signature <profile>
nousb image download <profile>
nousb image status <profile>
nousb image verify-profile <profile> <path>
nousb image verify <path> <sha256>
nousb staging inspect <profile> <path>
nousb staging create <profile> <path>
nousb vm doctor
nousb vm rehearse <backend> <profile>
nousb vm qemu manifest
nousb vm qemu acquire
nousb vm qemu plan-runtime
nousb vm qemu bootstrap-runtime "ASSEMBLE PROJECT-LOCAL QEMU RUNTIME"
nousb vm qemu plan-smoke
nousb vm qemu smoke "RUN DISPOSABLE QEMU UEFI SMOKE"
nousb vm qemu plan-ubuntu-netboot
nousb vm qemu rehearse-ubuntu-netboot "RUN DISPOSABLE UBUNTU NETBOOT RAM REHEARSAL"
nousb vm qemu plan-ubuntu-full-ram
nousb vm qemu rehearse-ubuntu-full-ram "RUN DISPOSABLE UBUNTU FULL ISO RAM REHEARSAL"
nousb vm qemu plan-ubuntu-uefi-full-ram
nousb vm qemu rehearse-ubuntu-uefi-full-ram "RUN DISPOSABLE UBUNTU UEFI FULL ISO RAM REHEARSAL"
nousb vm qemu plan-current-os-baseline
nousb vm qemu rehearse-current-os-baseline "RUN DISPOSABLE CURRENT OS UEFI BASELINE"
nousb vm qemu plan-current-os-one-shot
nousb vm qemu rehearse-current-os-one-shot "RUN DISPOSABLE CURRENT OS UEFI ONE-SHOT MATRIX" [scenario]
nousb boot plan <profile> [--iso <path>] [--staging-root <volume-root>]
nousb boot plan custom --iso <linux-live.iso> [--sha256 <hex>]
nousb boot plan windows-11 --iso <windows.iso> --staging-root <empty-fat32> [--sha256 <hex>]
nousb boot arm <profile> "<exact phrase from the plan>"
nousb boot status
nousb boot cleanup "CLEAN UP NOUSB BOOT"
nousb plan boot-once <profile>
nousb plan dual-boot <profile>
nousb plan replace-os <profile>
nousb plan reinstall-current-os <profile>
nousb plan-fake <scenario> <plan-kind> <profile>
nousb simulate <plan-kind> <profile>
nousb simulate-fake <scenario> <plan-kind> <profile>
nousb reports list
nousb reports show <plan-id>
nousb reports recover <plan-id>
nousb resume <plan-id>
nousb diagnostics export
nousb dashboard export
nousb execute <plan-kind> <profile>
nousb rollback <operation-id>
nousb recovery-pack create
nousb logs export
nousb journal migrate
nousb doctor
```

`execute` remains intentionally blocked; the host one-shot flow is `nousb boot`. Image acquisition is enabled only for profiles with a stable official HTTPS URL, pinned byte size, and pinned SHA-256. Ubuntu 24.04.4 and Fedora 44 meet that rule. Windows 11 remains vendor-mediated because Microsoft generates time-limited consumer ISO links; NoUSB refuses to invent or cache an unpinned URL.

The TUI adds a separate typed phrase before starting a multi-gigabyte download (`DOWNLOAD <profile>`) and before creating a verified bundle (`STAGE <profile>`). Neither phrase enables boot execution.

Press `v` in the TUI, or use `vm rehearse`, to run the one-shot boot/fallback state-machine matrix. It tests UEFI BootNext, Windows BCD bootsequence, systemd-boot one-shot, or GRUB next-entry semantics without starting a VM or touching host boot state. Press `r` to display the separate real disposable-VM plans and saved evidence.

On the current Windows host, typed QEMU commands now prove the combined UEFI and full-installer RAM path. OVMF selected a read-only FAT source built from SHA-256-verified Ubuntu 24.04.4 Server EFI/kernel/initrd assets; QMP then deleted that USB/vvfat source. Casper downloaded the exact 3,405,469,696-byte pinned ISO into guest RAM, the owned HTTP source was stopped, and Ubuntu, the Subiquity payload, and the installer tty continued afterward. Final QMP storage contained only immutable OVMF code and a disposable variables copy. The run used no physical or virtual install disk and made no host boot change. A separate disposable matrix (`vm qemu rehearse-current-os-one-shot`) proves real UEFI `BootNext` selection of the official installer chain exactly once, firmware fallback to an unchanged default, and cleanup after a power cut at every transaction step. Secure Boot, guest-side HTTPS, and joining that matrix to the full-RAM installer remain unproven; see `docs/VM_ONE_SHOT.md`.

Downloads are stored under `.nousb/artifacts/<profile>/`. A mismatch never replaces the final artifact, and resumable `.part` data is retained for inspection. `staging create` first re-verifies the entire ISO, then extracts only profile-declared assets under `.nousb/staging/`; the resulting bundle records `execution_enabled=false` and cannot select a boot entry.

`workflow assess` compares the host and installer profile against host-staged RAM boot, GRUB loopback, Windows Setup/WinPE, UEFI HTTP Boot, and vendor-firmware recovery routes. It is a feasibility report, not an executor. See `docs/BOOT_DELIVERY.md` for the design boundary and primary references.

Global options:

```text
--json       Print machine-readable JSON where supported
--dry-run    Mark plan output as a dry run
--yes        Only allowed for low-risk actions; never bypasses typed confirmation
--interrupt-after <count>
--fail-step <step-id>
--rollback   Roll back the simulated report
```

In the default build, `nousb execute <plan-kind> <profile>` creates the requested plan and then refuses execution through the safe executor gate. Critical plans reject `--yes` before any execution path is considered.

Simulation reports are saved under `.nousb/reports/` and can be listed or shown later with `nousb reports list` and `nousb reports show <plan-id>`.

Diagnostic bundles are saved under `.nousb/diagnostics/` and include redacted project-local logs, saved reports, catalog metadata, and safe host inventory.

Dashboard data can be exported with `nousb dashboard export`; a portable preview fixture is checked in at `apps/desktop/preview-data.json`.

Fake scenarios:

```text
windows-bitlocker
linux-luks-low-space
```

macOS code remains an excluded compatibility scaffold and is not part of the current Windows/Linux objective.

## Contributing, security, and license

- [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md) (report vulnerabilities privately).
- [CHANGELOG.md](CHANGELOG.md) and [docs/RELEASE.md](docs/RELEASE.md) for release and signing rules.

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

NoUSB is provided without warranty. Changing how a computer boots can leave it temporarily unbootable; keep backups and a recovery medium for anything you cannot afford to lose.
