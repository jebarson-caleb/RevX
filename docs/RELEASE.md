# Release and Signing Plan

NoUSB OS Switcher plans and verifies changes to boot paths, so every release binary must be attributable and verifiable before anyone runs it. This plan covers the CLI/TUI (`nousb`). The Tauri desktop app follows the same rules once its command bridge ships.

## Release Gates

A tag is cut only when all of these pass on the tagged commit:

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` on Ubuntu and Windows (the `ci` workflow).
- Release binaries use `--locked --no-default-features`. They exclude `real-windows-boot`, `real-linux-boot`, `real-macos-boot`, `destructive-tests`, and `technician-mode`.
- `docs/VM_ONE_SHOT.md` evidence is current for any change that touches the planner, the executor gate, or a boot backend model.

## Build and provenance

Push a `release-v<version>` branch to build and test the release assets. After CI and the package checks pass on the same commit, push the matching `v<version>` tag. The tag must match the `nousb` version in `Cargo.toml`.

The workflow builds the x86-64 CLI and TUI on Ubuntu 22.04 and Windows. The Ubuntu runner supplies a glibc 2.35 baseline, and the Debian package records the glibc version required by the actual binary. CI installs the packages on Debian 12, Ubuntu 22.04, Fedora 44, and Arch Linux, builds the Nix flake, and runs `nousb --json doctor` to check that real boot adapters are disabled.

The tagged run attests each binary and package, verifies and attests `SHA256SUMS`, and uploads a `release-assets` bundle. The maintainer downloads that bundle and attaches its files to a GitHub draft under their account. See the [packaging guide](../packaging/README.md) for the artifact names and install commands.

## Signing (requires maintainer credentials; not yet automated)

| Artifact | Mechanism | Key custody |
| --- | --- | --- |
| Windows `nousb.exe` and future MSI | Authenticode via Azure Trusted Signing (or an EV certificate in an HSM) with RFC 3161 timestamping | Cloud HSM; never a file in the repository or CI secrets |
| Linux packages and tarballs | `SHA256SUMS` signed with minisign (`SHA256SUMS.minisig`), with the public key committed to `packaging/` and published on the release page | Offline maintainer key |
| Future deb/rpm repositories | Repository metadata signed with a dedicated OpenPGP subkey | Offline primary, subkey on a hardware token |
| Desktop app updater | Tauri updater signature | Separate key, never reused for binaries |

Until signing is automated, releases stay drafts or are marked pre-release, and the release notes say that only provenance attestations and checksums are available.

## Supply Chain

- `Cargo.lock` is committed and release builds use `--locked`.
- Before 1.0: add `cargo deny check` (licenses: Apache-2.0, MIT, BSD, ISC, Unicode, Zlib; advisories; banned duplicate TLS stacks) and a CycloneDX SBOM (`cargo cyclonedx`) attached to each release.
- Pinned installer artifacts (`crates/nousb-installer-profiles/profiles/*.toml`) and the QEMU runtime manifest are data, not code. Changing a pinned hash or URL requires a release note.
- The disposable-VM runtime is assembled by `nousb vm qemu bootstrap-runtime` from signed Alpine packages and is never shipped inside a release.

## Verification for Users

```sh
sha256sum -c SHA256SUMS
minisign -Vm SHA256SUMS -p nousb-release.pub     # once signing is automated
gh attestation verify nousb-<version>-x86_64-linux.tar.gz --repo jebarson-caleb/RevX
```

On Windows, also check the Authenticode signature (`Get-AuthenticodeSignature .\nousb.exe`) once signing is automated.
