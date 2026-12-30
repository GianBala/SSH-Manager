# SSH-Manager

Gerenciador de SSH para Windows e Linux: chaves, conexões, terminal, arquivos, túneis e snippets em um
só lugar.

## Instalação

- **Windows 10 ou 11**: `SSH Manager_1.0.0_x64-setup.exe`. Instala só para o seu usuário, sem pedir
  administrador. O Windows pode avisar que não conhece o autor, porque o instalador não é assinado.
- **Zorin OS 18, Ubuntu 24.04 ou mais novo**:
  `sudo apt install "./SSH Manager_1.0.0_amd64.deb"`

Para gerar os instaladores:

```bash
# Windows, em backend/target/release/bundle/nsis
cd frontend && npm install
cd ../backend/app && ../../frontend/node_modules/.bin/tauri build --bundles nsis

# Linux, em dist, a partir de qualquer sistema com Docker
docker build -f backend/app/deb.Dockerfile --output dist .
```

## Estrutura

- `backend/`: Rust. `crates/domain` (regras), `crates/application` (casos de uso),
  `crates/infrastructure` (SSH e disco) e `app` (aplicativo Tauri).
- `frontend/`: TypeScript, Svelte e xterm.js, com as mesmas camadas mais `presentation`.

As dependências apontam sempre para o domínio, e há testes que impedem o contrário.

## Desenvolvimento

Requer Rust, Node.js 22 e os [pré-requisitos do Tauri](https://tauri.app/start/prerequisites/).

```bash
cd frontend && npm install && npm run check && npm test
cd backend && cargo test --workspace && cargo clippy --workspace --all-targets

# abrir o aplicativo em modo de desenvolvimento
cd backend/app && ../../frontend/node_modules/.bin/tauri dev
```

Os testes contra um servidor SSH real usam um container descartável. Os comandos estão no início de
`backend/crates/infrastructure/tests/ssh_server/main.rs`.

Para experimentar sem tocar nos seus dados, aponte `SSH_MANAGER_SSH_DIR` (no lugar de `~/.ssh`) e
`SSH_MANAGER_DATA_DIR` (hosts e cofre) para outras pastas. As senhas usadas assim ficam separadas no
cofre do sistema.

## Onde ficam os dados

- Chaves e `known_hosts`: `~/.ssh`, a mesma pasta do comando `ssh`.
- Senhas e passphrases: cofre do sistema (Gerenciador de Credenciais no Windows, Secret Service no
  Linux). Sem um cofre ativo, vão para um arquivo cifrado com uma senha mestra.
- Hosts, snippets, túneis e ajustes: `dados.db`, na pasta de dados do aplicativo. Não contém senhas.
- Arquivos remotos abertos no editor: `edicoes`, na mesma pasta, até a sessão ser fechada. O que você
  salvou e não enviou nunca é apagado.
- Saídas de terminal: `Documentos/ssh-logs`, só quando você pede para salvar.

## Backup

Em Ajustes, exporta hosts, chaves, snippets e túneis para um arquivo cifrado com uma senha sua. As
senhas dos servidores não vão junto. Restaurar acrescenta o que falta e não muda o que já existe, e o
arquivo serve nos dois sistemas.

## Atalhos

| Tecla | Ação |
| --- | --- |
| Ctrl+K | Paleta: hosts, sessões e ações. De novo, envia Ctrl+K ao terminal |
| Ctrl+F | Buscar na saída. Dentro do vim ou do less, a tecla é deles |
| Ctrl+Shift+C / Ctrl+Shift+V | Copiar / colar |
| Ctrl+Shift+D / Ctrl+Shift+W | Dividir a tela / fechar a sessão |
| Ctrl+Tab / Ctrl+Shift+Tab | Próxima aba / anterior |
| Ctrl + `+`, `-` ou `0`, ou Ctrl com a roda do mouse | Tamanho da fonte |
| Ctrl+clique | Abrir um link do terminal |
| Enter, com a conexão caída | Reconectar |

Nos arquivos: setas e Shift ou Ctrl para selecionar, Enter para abrir, Backspace para subir uma
pasta, F2 para renomear e Delete para excluir. Dá para arrastar entre os dois lados e soltar arquivos
de outros programas.
