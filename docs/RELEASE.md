# Release and Signing Plan

The CLI/TUI and Tauri desktop app ship in the same release archives and follow the same build and provenance rules.

## Release Gates

A tag is cut only when all of these pass on the tagged commit:

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` on Ubuntu and Windows (the `ci` workflow).
- Standard archives use default features. Separately named `boot-enabled` archives explicitly enable the corresponding Windows or Linux one-shot CLI feature and the desktop's `real-boot` feature. The workflow checks the packaged CLI's feature status and confirms Windows Setup remains preview-only.
- `docs/VM_ONE_SHOT.md` evidence is current for any change that touches the planner, the executor gate, or a boot backend model.

## Build and Provenance (automated today)

`.github/workflows/release.yml` runs on `v*` tags and:

1. Builds the CLI and portable Tauri desktop in both editions on `ubuntu-latest` and `windows-latest` with locked dependencies.
2. Packages both executables with the README, licenses, changelog, safety model, and physical testing guide. The workspace is licensed `Apache-2.0 OR MIT`.
3. Writes `SHA256SUMS` over all archives.
4. Creates GitHub build-provenance attestations (SLSA v1 via `actions/attest-build-provenance`) for every archive. Verify with `gh attestation verify <archive> --repo jebarson-caleb/RevX`.
5. Publishes a draft GitHub release, which a maintainer reviews before publishing.

The portable desktop requires WebView2 on Windows or WebKitGTK 4.1 on Linux. The archives target x86-64 PCs. See [Physical Testing](PHYSICAL_TESTING.md) for host and installer requirements.

## Signing (requires maintainer credentials; not yet automated)

| Artifact | Mechanism | Key custody |
| --- | --- | --- |
| Windows `nousb.exe` and future MSI | Authenticode via Azure Trusted Signing (or an EV certificate in an HSM) with RFC 3161 timestamping | Cloud HSM; never a file in the repository or CI secrets |
| Linux tarballs | `SHA256SUMS` signed with minisign (`SHA256SUMS.minisig`); public key committed to `packaging/` and published on the release page | Offline maintainer key |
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
