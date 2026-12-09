# Release packages

NoUSB ships its x86-64 CLI and TUI with the default safety features. Check the [release verification instructions](../docs/RELEASE.md#verification-for-users) before installing an asset.

| Platform | Asset or source | Install or run |
| --- | --- | --- |
| Debian and Ubuntu | `nousb_0.1.0_amd64.deb` | `sudo apt install ./nousb_0.1.0_amd64.deb` |
| Fedora | `nousb-0.1.0-1.x86_64.rpm` | `sudo dnf install ./nousb-0.1.0-1.x86_64.rpm` |
| Arch Linux | `nousb-bin-0.1.0-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./nousb-bin-0.1.0-1-x86_64.pkg.tar.zst` |
| Nix and NixOS | Nix flake at the release tag | `nix profile install github:jebarson-caleb/RevX/v0.1.0` |
| Other glibc-based Linux distributions | `nousb-v0.1.0-x86_64-linux.tar.gz` | Extract the archive and run `./nousb doctor` from the extracted directory. |
| Windows | `nousb.exe` or `nousb-v0.1.0-x86_64-windows.zip` | Run `.\nousb.exe doctor` in PowerShell. The ZIP also includes the licenses and documentation. |

The AUR recipe archive, `nousb-v0.1.0-aur.tar.gz`, contains `PKGBUILD` and `.SRCINFO`. On Arch Linux, extract it and run `makepkg -si` as your normal user after the GitHub release is public. The recipe fetches the portable release archive and verifies its SHA-256. Listing `nousb-bin` on the AUR is a separate publishing step.
