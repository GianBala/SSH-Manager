# SSH-Manager

Gerenciador de SSH para Windows e Linux: chaves, conexões, terminal e arquivos em um só lugar.
Em desenvolvimento.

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
`backend/crates/infrastructure/tests/ssh_server.rs`.

Defina `SSH_MANAGER_SSH_DIR` para usar outra pasta no lugar de `~/.ssh`.
