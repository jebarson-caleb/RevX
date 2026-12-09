#!/usr/bin/env bash
set -euo pipefail

version=$1
binary=$(realpath "$2")
mkdir -p "$3"
dist=$(realpath "$3")
repository=$(cd "$(dirname "$0")/.." && pwd)

if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Expected a release version such as 0.1.0\n' >&2
    exit 2
fi

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
name="nousb-v$version-x86_64-linux"
install -Dm755 "$binary" "$staging/$name/nousb"
install -m644 "$repository"/{README.md,CHANGELOG.md,LICENSE-APACHE,LICENSE-MIT,docs/SAFETY_MODEL.md} "$staging/$name/"
tar -czf "$dist/$name.tar.gz" -C "$staging" "$name"

deb="$staging/deb"
deb_docs="$deb/usr/share/doc/nousb"
mkdir -p "$deb/DEBIAN" "$deb_docs"
install -Dm755 "$binary" "$deb/usr/bin/nousb"
install -m644 "$staging/$name/"{README.md,CHANGELOG.md,LICENSE-APACHE,LICENSE-MIT,SAFETY_MODEL.md} "$deb_docs/"
glibc_version=$(readelf --version-info "$binary" | sed -nE 's/.*Name: GLIBC_([0-9.]+).*/\1/p' | sort -V | tail -n 1)
test -n "$glibc_version"
cat > "$deb/DEBIAN/control" <<EOF
Package: nousb
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Maintainer: NoUSB OS Switcher contributors <163570250+jebarson-caleb@users.noreply.github.com>
Depends: libc6 (>= $glibc_version), libgcc-s1, ca-certificates, util-linux
Homepage: https://github.com/jebarson-caleb/RevX
Description: Safe-first CLI and TUI for planning OS installer staging
 Verify and stage official installers and preview boot plans.
EOF
dpkg-deb --root-owner-group --build "$deb" "$dist/nousb_${version}_amd64.deb"

rpm="$staging/rpm"
mkdir -p "$rpm/SOURCES"
cp "$dist/$name.tar.gz" "$rpm/SOURCES/"
rpmbuild -bb --define "_topdir $rpm" --define "nousb_version $version" "$repository/packaging/nousb.spec"
cp "$rpm/RPMS/x86_64/nousb-$version-1.x86_64.rpm" "$dist/"
