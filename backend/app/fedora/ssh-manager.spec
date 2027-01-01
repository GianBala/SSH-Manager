# Pacote para o Fedora. Reaproveita o programa compilado no .deb.
Name:           ssh-manager
Version:        1.5.0
Release:        1
Summary:        Gerenciador de conexões SSH
License:        LicenseRef-SSH-Manager
URL:            https://github.com/GianBala/SSH-Manager
Source0:        %{url}/releases/download/v%{version}/ssh-manager_%{version}_amd64.deb
ExclusiveArch:  x86_64
BuildRequires:  binutils
# As demais bibliotecas o rpmbuild descobre pelo próprio programa.
Requires:       webkit2gtk4.1 >= 2.46
Requires:       hicolor-icon-theme

# O programa já vem pronto: nada a separar para depuração, nem a alterar.
%global debug_package %{nil}
%global __strip /bin/true
%global _build_id_links none
# O complemento de mídia é só do aplicativo, não serve a outros pacotes.
%global __provides_exclude_from ^/usr/lib/SSH Manager/.*$

%description
Chaves, conexões, terminal, arquivos, túneis e snippets em um só lugar.

%prep
%setup -q -c -T
ar x %{SOURCE0}

%install
tar -xf data.tar.* -C %{buildroot}
mv %{buildroot}/usr/share/doc/%{name}/copyright LICENSE
mv %{buildroot}/usr/share/doc/%{name}/AVISOS-DE-TERCEIROS.txt .
chmod 644 LICENSE AVISOS-DE-TERCEIROS.txt
rmdir %{buildroot}/usr/share/doc/%{name}
# O rpmbuild não entende o espaço no nome do atalho.
mv "%{buildroot}/usr/share/applications/SSH Manager.desktop" %{buildroot}/usr/share/applications/%{name}.desktop
find %{buildroot}/usr/share -type f -exec chmod 644 {} +

%files
%license LICENSE AVISOS-DE-TERCEIROS.txt
/usr/bin/ssh-manager
"/usr/lib/SSH Manager"
/usr/share/applications/ssh-manager.desktop
/usr/share/icons/hicolor/*/apps/ssh-manager.png
