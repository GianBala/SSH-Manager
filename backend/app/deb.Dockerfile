# Gera o .deb na base do Zorin OS 18, o Ubuntu 24.04.
# Na raiz do projeto: docker build -f backend/app/deb.Dockerfile --output dist .
FROM node:22-bookworm-slim AS node

FROM ubuntu:24.04 AS build
# Menos tarefas ao mesmo tempo gastam menos memória: --build-arg JOBS=4
ARG JOBS=default
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake curl file libwebkit2gtk-4.1-dev librsvg2-dev \
    && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/node /usr/local/bin/
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
ENV PATH=/root/.cargo/bin:$PATH
# A versão do Rust é a do projeto, a mesma do Windows.
COPY backend/rust-toolchain.toml /src/backend/
RUN cd /src/backend && rustup toolchain install

WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
COPY backend ../backend
COPY LICENSE AVISOS-DE-TERCEIROS.txt ../
WORKDIR /src/backend/app
ENV CARGO_BUILD_JOBS=$JOBS
RUN --mount=type=cache,target=/root/.cargo/registry --mount=type=cache,target=/src/backend/target \
    rm -rf ../target/release/bundle \
    && ../../frontend/node_modules/.bin/tauri build --bundles deb \
    && mkdir /out && cp ../target/release/bundle/deb/*.deb /out/

FROM scratch
COPY --from=build /out/ /
