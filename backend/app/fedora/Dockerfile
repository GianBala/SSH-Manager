# Gera o pacote do Fedora a partir do .deb que está em dist.
# Na raiz do projeto: docker build -f backend/app/fedora/Dockerfile --output dist .
FROM fedora:44 AS build
RUN dnf install -y --setopt=install_weak_deps=False rpm-build binutils
WORKDIR /pacote
COPY backend/app/fedora/ssh-manager.spec ./
COPY dist/*.deb ./
# Com o nome que o .spec espera, o arquivo local dispensa o download.
RUN version=$(rpmspec -q --qf '%{version}' ssh-manager.spec) \
    && { [ -e "ssh-manager_${version}_amd64.deb" ] || mv ./*.deb "ssh-manager_${version}_amd64.deb"; } \
    && rpmbuild -bb --define "_sourcedir $PWD" --define "_rpmdir /out" ssh-manager.spec

FROM scratch
COPY --from=build /out/x86_64/*.rpm /
