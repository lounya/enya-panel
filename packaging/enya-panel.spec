%{!?build_release:%define build_release 1}

Name:           enya-panel
Version:        0.2.0
Release:        %{build_release}%{?dist}
Summary:        Desktop panel and daemon for Enya guitars
License:        MIT
ExclusiveArch:  x86_64
Requires:       webkit2gtk4.1
Requires:       hicolor-icon-theme
Recommends:     bluez
BuildRequires:  systemd-rpm-macros

%description
Enya Panel is a desktop panel, daemon and CLI for Enya guitars connected
over Bluetooth Low Energy.

%prep

%build

%install
install -Dpm0755 %{_sourcedir}/enya-panel %{buildroot}%{_bindir}/enya-panel
install -Dpm0755 %{_sourcedir}/enya-daemon %{buildroot}%{_bindir}/enya-daemon
install -Dpm0755 %{_sourcedir}/enya %{buildroot}%{_bindir}/enya
install -Dpm0644 %{_sourcedir}/enya-panel.desktop \
    %{buildroot}%{_datadir}/applications/enya-panel.desktop
install -Dpm0644 %{_sourcedir}/enya-daemon.service \
    %{buildroot}%{_userunitdir}/enya-daemon.service
install -Dpm0644 %{_sourcedir}/LICENSE \
    %{buildroot}%{_licensedir}/enya-panel/LICENSE
for size in 32 48 64 128 256 512; do
    install -Dpm0644 "%{_sourcedir}/icons/hicolor/${size}x${size}/apps/enya-panel.png" \
        "%{buildroot}%{_datadir}/icons/hicolor/${size}x${size}/apps/enya-panel.png"
done

%files
%{_bindir}/enya-panel
%{_bindir}/enya-daemon
%{_bindir}/enya
%{_datadir}/applications/enya-panel.desktop
%{_datadir}/icons/hicolor/32x32/apps/enya-panel.png
%{_datadir}/icons/hicolor/48x48/apps/enya-panel.png
%{_datadir}/icons/hicolor/64x64/apps/enya-panel.png
%{_datadir}/icons/hicolor/128x128/apps/enya-panel.png
%{_datadir}/icons/hicolor/256x256/apps/enya-panel.png
%{_datadir}/icons/hicolor/512x512/apps/enya-panel.png
%{_userunitdir}/enya-daemon.service
%license %{_licensedir}/enya-panel/LICENSE

%changelog
* Sat Dec 05 2026 lounya - 0.2.0-%{build_release}
- Factory presets panel, CLI, and hardware-verified NEXG SE profile
* Tue Dec 01 2026 lounya - 0.1.0-%{build_release}
- Initial package
