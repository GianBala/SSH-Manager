# Gera o pacote do Arch a partir do .deb que está em dist.
# Na raiz do projeto: docker build -f backend/app/arch/Dockerfile --output dist .
FROM archlinux:base-devel AS build
RUN useradd -m pacote
WORKDIR /home/pacote
COPY backend/app/arch/PKGBUILD ./
COPY dist/*.deb ./
# Com o nome que o PKGBUILD espera, o arquivo local dispensa o download.
RUN . ./PKGBUILD && mv ./*.deb "ssh-manager_${pkgver}_amd64.deb" && chown -R pacote . \
    && su pacote -c 'makepkg --nodeps --skipchecksums'

FROM scratch
COPY --from=build /home/pacote/*.pkg.tar.zst /
