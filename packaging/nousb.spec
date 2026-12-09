Name:           nousb
Version:        %{nousb_version}
Release:        1
Summary:        Safe-first CLI and TUI for planning OS installer staging
License:        Apache-2.0 OR MIT
URL:            https://github.com/jebarson-caleb/RevX
Source0:        %{name}-v%{version}-x86_64-linux.tar.gz
BuildArch:      x86_64
Requires:       ca-certificates
Requires:       /usr/bin/findmnt

%description
Verify and stage official installers and preview boot plans.

%prep
%setup -q -n %{name}-v%{version}-x86_64-linux

%install
install -Dm755 nousb %{buildroot}%{_bindir}/nousb

%files
%{_bindir}/nousb
%license LICENSE-APACHE LICENSE-MIT
%doc README.md CHANGELOG.md SAFETY_MODEL.md
