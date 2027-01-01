<div align="center">

<img src="backend/app/icons/128x128@2x.png" alt="" width="96">

# SSH Manager

Chaves, conexões, terminal, arquivos, túneis e snippets em um só lugar.<br>
Aplicativo desktop para Windows e Linux, sem conta e sem nuvem.

![Versão 1.5.0](https://img.shields.io/badge/vers%C3%A3o-1.5.0-f4dc4b?labelColor=161618)
![Windows e Linux](https://img.shields.io/badge/Windows%20%7C%20Linux-161618)
![Rust](https://img.shields.io/badge/Rust-1.91%2B-161618?logo=rust)
![Tauri 2](https://img.shields.io/badge/Tauri-2-161618?logo=tauri)
![Svelte 5](https://img.shields.io/badge/Svelte-5-161618?logo=svelte)

[Funcionalidades](#funcionalidades) ·
[Instalação](#instalação) ·
[Atalhos](#atalhos) ·
[Seus dados](#onde-ficam-os-dados) ·
[Desenvolvimento](#desenvolvimento)

<img src="docs/imagens/terminal.png" alt="Sessão SSH aberta em uma aba, com o painel de snippets ao lado do terminal">

</div>

## Funcionalidades

### Hosts

- Cadastro com salvamento automático e Desfazer, grupos, busca e conexões recentes.
- Importa os servidores do `~/.ssh/config`.
- Reconhece o sistema de cada servidor e mostra o ícone dele.
- Confere a identidade do servidor na primeira conexão e avisa se ela mudar.

<img src="docs/imagens/hosts.png" alt="Tela de hosts, com as conexões recentes e os servidores separados por grupo">

### Terminal

- Abas, tela dividida, busca na saída, zoom e links com Ctrl+clique.
- Terminal local: PowerShell no Windows e o shell padrão no Linux.
- Se a conexão cair, a saída continua na tela e o aplicativo reconecta sozinho. Ele para e avisa se precisar de
  você, como para digitar uma senha, e nunca reconecta o que você encerrou.
- Salva a saída de uma sessão em arquivo, só quando você pede.
- Temas e fontes à escolha. A janela inteira acompanha a cor do terminal.

| Tela dividida | Aparência ao lado da sessão |
| --- | --- |
| <img src="docs/imagens/dividido.png" alt="Duas sessões lado a lado, uma delas com o htop"> | <img src="docs/imagens/aparencia.png" alt="Painel de aparência aberto, com o tema Ameixa aplicado"> |

### Arquivos

- Seu computador e o servidor lado a lado, com arrastar e soltar.
- Copia direto entre dois servidores: escolha outro host no lado esquerdo. Os dados passam pelo seu computador,
  sem ficar gravados nele.
- Abre cada host na pasta que você escolher e guarda as suas pastas favoritas.
- Envia e recebe arquivos e pastas, com progresso, cancelamento e aviso quando o nome já existe.
- Ordena por nome ou por data de modificação.
- Busca pela lupa ou com Ctrl+F: filtra a pasta aberta enquanto você digita, e Enter procura também nas
  subpastas.
- Abre um arquivo do servidor no seu computador e oferece enviar de volta quando você salva.
- Usa um programa para cada tipo de arquivo, como um editor para textos e um visualizador para imagens.
  Você escolhe entre os programas instalados ou aponta um executável.
- Cria, renomeia, exclui e muda permissões.

<img src="docs/imagens/arquivos.png" alt="Pastas do computador e do servidor lado a lado, com um envio em andamento">

<img src="docs/imagens/dois-servidores.png" alt="Dois servidores lado a lado, com uma cópia de um para o outro em andamento">

| Busca nas subpastas | Programa para cada arquivo |
| --- | --- |
| <img src="docs/imagens/busca.png" alt="Busca por log no servidor, com uma pasta e um arquivo encontrados"> | <img src="docs/imagens/abrir-com.png" alt="Janela Abrir com, com os programas instalados que abrem o arquivo"> |

### Chaves

- Gera chaves Ed25519 ou RSA, com passphrase opcional, e importa as que você já tem.
- Instala a chave pública no servidor com um clique.
- Usa a pasta `~/.ssh`, então as mesmas chaves funcionam no comando `ssh`.

<img src="docs/imagens/chaves.png" alt="Lista de chaves SSH, com o desenho e a impressão digital de cada uma">

### Túneis

- Leva uma porta do seu computador até um serviço que só o servidor alcança, como um banco de dados.
- Liga e desliga com um clique e continua aberto se você fechar a sessão. Se a conexão cair, volta sozinho, na
  mesma porta. Nenhum túnel liga ao abrir o aplicativo.
- O túnel comum atende apenas programas do seu computador.
- Confere o destino ao ligar e avisa se o servidor não permite o túnel ou não alcança o destino.
- Como opção avançada, o [túnel reverso](#túnel-reverso) faz o contrário: o servidor alcança um serviço do seu
  computador.

<img src="docs/imagens/tuneis.png" alt="Quatro túneis salvos, três deles abertos, um deles reverso">

### Snippets

- Comandos salvos para executar ou colar em qualquer sessão, pelo painel lateral ou pela paleta.
- Aceita variáveis: em `systemctl restart {{servico}}`, o aplicativo pergunta o serviço e mostra o comando final
  antes de executar. Ele põe as aspas que o valor precisa; só em um comando dentro de outro, como
  `sh -c 'ls {{pasta}}'`, elas ficam por sua conta.
- Um host pode executar um snippet ao conectar. Em uma reconexão, a sessão mostra um aviso, e ele só é executado se
  você clicar.

<img src="docs/imagens/snippets.png" alt="Comandos salvos, em cartões">

<img src="docs/imagens/variaveis.png" alt="Janela que pede o serviço e mostra o comando final antes de executar">

### Conexões ativas e paleta de comandos

- Sessões, transferências e túneis abertos em uma tela só, com a opção de encerrar cada um.
- Mostra também as conexões SSH abertas por outros programas, como o terminal ou o VS Code, e permite
  encerrá-las.
- Ctrl+K encontra hosts, sessões, snippets, túneis e ações sem tirar a mão do teclado.

| Conexões ativas | Paleta de comandos |
| --- | --- |
| <img src="docs/imagens/conexoes.png" alt="Uma sessão, dois túneis e duas conexões abertas fora do aplicativo"> | <img src="docs/imagens/paleta.png" alt="Paleta mostrando hosts, um túnel e uma ação para a busca ba"> |

### Este computador

Para quando outro aparelho precisa entrar no seu.

- Mostra se alguém consegue entrar, a porta, o firewall e o comando pronto para digitar no outro aparelho.
- Liga e desliga o servidor SSH do próprio sistema, e o instala se faltar. O firewall é liberado só para a
  rede local e, no Windows, fica fechado em redes públicas até você liberar.
- Lista quem está conectado, se entrou com senha ou com qual chave e o que abriu: terminal, comando, arquivos ou
  [túnel](#túneis-de-quem-está-conectado). As conexões da mesma pessoa ficam juntas, cada uma com o próprio tempo, e
  dá para encerrar uma ou todas. O SSH Manager do outro lado não refaz sozinho o que foi encerrado assim.
- Autoriza e remove as chaves que podem entrar, com Desfazer.
- Limita o que cada chave faz: tudo, só ler arquivos, ler e gravar arquivos, só túneis ou um comando. Também
  limita de onde ela entra e até que dia.
- Desativa uma chave sem apagá-la, e a reativa com os mesmos limites.
- Passa a aceitar só chaves, para que ninguém entre adivinhando a senha. A configuração é conferida antes
  de valer e volta ao que era se houver erro.

O aplicativo nunca roda como administrador. Quando uma ação precisa disso, o sistema pede a sua permissão
só para ela.

<img src="docs/imagens/este-computador.png" alt="Tela Este computador, com o servidor ligado, duas conexões abertas, uma por chave e outra por senha, e as chaves autorizadas">

### Backup e ajustes

- Exporta hosts, chaves, snippets e túneis para um arquivo cifrado com uma senha sua. As senhas dos
  servidores não vão junto.
- Restaurar acrescenta o que falta e não muda o que já existe. O arquivo serve nos dois sistemas.
- Interface em português ou inglês, conforme o sistema ou a sua escolha.
- Tema claro, escuro ou automático. As animações respeitam a opção de reduzir movimento do sistema.

| Ajustes | Tema claro |
| --- | --- |
| <img src="docs/imagens/ajustes.png" alt="Tela de ajustes, com tema, idioma e os programas de cada tipo de arquivo"> | <img src="docs/imagens/hosts-claro.png" alt="Tela de hosts no tema claro"> |

<img src="docs/imagens/ingles.png" alt="Conexões ativas, com a interface em inglês">

## Instalação

Baixe o instalador em [Releases](https://github.com/GianBala/SSH-Manager/releases) ou
[gere o seu](#gerar-os-instaladores).

| Sistema | Arquivo | Como instalar |
| --- | --- | --- |
| Windows 10 ou 11 | `ssh-manager_1.5.0_x64-setup.exe` | Abra o arquivo. Não pede administrador |
| Windows, sem instalar | `ssh-manager_1.5.0_x64.exe` | Abra o arquivo |
| Zorin OS 18, Ubuntu 24.04 ou mais novo | `ssh-manager_1.5.0_amd64.deb` | `sudo apt install ./ssh-manager_1.5.0_amd64.deb` |
| Arch Linux e derivados | `ssh-manager-1.5.0-1-x86_64.pkg.tar.zst` | `sudo pacman -U ssh-manager-1.5.0-1-x86_64.pkg.tar.zst` |
| Fedora 44 ou mais novo | `ssh-manager-1.5.0-1.x86_64.rpm` | `sudo dnf install ./ssh-manager-1.5.0-1.x86_64.rpm` |

> [!NOTE]
> - A interface usa o WebView2 no Windows e o WebKitGTK no Linux. Os instaladores baixam o que faltar.
>   O executável sem instalação precisa que o WebView2 já esteja no computador, como no Windows 11.
> - Os arquivos do Windows não são assinados, então o sistema pode avisar que não conhece o autor.
> - No Linux, instale um cofre compatível com o Secret Service, como o GNOME Keyring, para guardar as
>   senhas no cofre do sistema.

### Para receber conexões

A tela Este computador liga e desliga o servidor no Windows 10 e 11 e nas distribuições com systemd. Ela foi
testada no Windows 11, no Ubuntu 24.04, no Arch e no Fedora 44 e 45, com o SELinux ligado. No Debian também deve
funcionar, mas não houve teste. Nas edições do Fedora que não usam o `dnf`, como a Silverblue, ela não instala o
servidor. Sem uma janela do sistema para pedir a senha de administrador, ela mostra o comando equivalente para
você executar.

Os limites e a desativação ficam no próprio `authorized_keys`, então valem mesmo com o aplicativo fechado e só
para as próximas conexões. Eles têm fronteiras que convém conhecer:

- Quem grava arquivos pode alterar o `authorized_keys` e recuperar o acesso completo.
- Só ler arquivos ainda permite ler tudo o que a conta lê, inclusive chaves privadas.
- Com um terminal, dá para contornar o bloqueio de túneis.
- No Linux, a lista de portas dos túneis não impede criar um soquete em arquivo nas pastas da conta.
- Limites escritos à mão que o aplicativo não reconhece aparecem na lista, mas não são editados.

O aplicativo libera o firewall só para a rede local. No Windows, isso vale só nas redes marcadas como
privadas. Nas públicas, como as de cafés e hotéis, ninguém entra até você tocar em Liberar. Se a rede da sua
casa aparecer como bloqueada, mude-a para privada nas configurações de rede do Windows. No Linux não há essa
distinção.

No Fedora, só um administrador pode ler a configuração do servidor. Até você tocar em Mostrar, a tela não diz se
senhas são aceitas e supõe a porta 22.

O `firewalld`, usado no Fedora e opcional no Arch, já vem com o SSH liberado para qualquer endereço, e o
aplicativo não muda isso. Para limitar também, execute
`sudo firewall-cmd --permanent --remove-service=ssh && sudo firewall-cmd --reload`.

### Túneis de quem está conectado

O servidor SSH não informa os túneis que abre. Por isso, ao ligar um túnel, o aplicativo deixa no servidor um
programa que só espera, com o nome `sshm-tunel`, e Este computador o reconhece. Ele ocupa poucos MB, termina junto
com o túnel e só é usado em servidores OpenSSH. Se o servidor não o aceitar, o túnel funciona do mesmo jeito.

- Os túneis de outros programas, ou de uma versão anterior à que trouxe esse sinal, aparecem como "Sem atividade
  visível", assim como uma conexão parada. Encerrados daqui, os do SSH Manager antigo voltam sozinhos.
- Uma chave que só permite túneis recusa o sinal. A tela reconhece o túnel pela própria chave, mas ele volta sozinho
  depois de encerrado. Para impedir, desative a chave antes.
- Uma chave com um comando fixo escrito à mão, como `command="backup.sh"`, executa esse comando também ao ligar um
  túnel, se ela permitir túneis. As limitadas pelo aplicativo não têm esse problema.

### Túnel reverso

Serve para mostrar no servidor algo que roda no seu computador, como um site em desenvolvimento ou um serviço que
precisa receber avisos de fora. Em Novo túnel, escolha a direção "Do servidor para cá", a porta no servidor e a
porta do serviço no seu computador.

> [!WARNING]
> Enquanto ele está ligado, qualquer pessoa ou programa do servidor alcança essa porta do seu computador, sem passar
> pelo firewall. Muitos serviços não pedem senha a quem chega assim. Desligue o túnel quando terminar.

- O aplicativo pede uma porta que só o próprio servidor alcance e confere isso ao ligar. Se o servidor a abrir para a
  rede, por causa da opção `GatewayPorts yes`, o túnel é fechado e só volta com a sua confirmação.
- Portas abaixo de 1024 costumam ser só do administrador do servidor. Use uma mais alta, como 8080.
- Este computador, Túneis e Conexões ativas avisam enquanto o servidor alcança o seu computador.

<img src="docs/imagens/tunel-reverso.png" alt="Aviso ao ligar um túnel reverso pela primeira vez">

O aplicativo não abre a porta para a internet. Se você precisa disso e administra o servidor, deixe um servidor web
nele com HTTPS e senha, e encaminhe para o túnel. No nginx, com o túnel na porta 8080:

```nginx
location / {
    auth_basic "Restrito";
    auth_basic_user_file /etc/nginx/senhas;
    proxy_pass http://127.0.0.1:8080;
}
```

### Se o aplicativo não abrir

Uma janela mostra o motivo e onde está o registro de diagnóstico. Com o aplicativo aberto, a pasta do
registro também está em Ajustes.

## Atalhos

| Tecla | Ação |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Paleta: hosts, sessões e ações. De novo, envia Ctrl+K ao terminal |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Buscar na saída ou na pasta aberta. Dentro do vim ou do less, a tecla é deles |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> / <kbd>V</kbd> | Copiar / colar |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> / <kbd>W</kbd> | Dividir a tela / fechar a sessão |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> | Próxima aba / anterior |
| <kbd>Ctrl</kbd> + <kbd>+</kbd>, <kbd>-</kbd> ou <kbd>0</kbd>, ou Ctrl com a roda do mouse | Tamanho da fonte |
| <kbd>Ctrl</kbd>+clique | Abrir um link do terminal |
| <kbd>Enter</kbd>, com a conexão caída | Reconectar agora, sem esperar a próxima tentativa |

<details>
<summary>Atalhos na tela de arquivos</summary>

| Tecla | Ação |
| --- | --- |
| Setas, com <kbd>Shift</kbd> ou <kbd>Ctrl</kbd> | Selecionar |
| <kbd>Enter</kbd> | Abrir |
| <kbd>Backspace</kbd> | Subir uma pasta |
| <kbd>F2</kbd> | Renomear |
| <kbd>Delete</kbd> | Excluir |

Dá para arrastar entre os dois lados e soltar arquivos de outros programas.

</details>

## Onde ficam os dados

Tudo fica no seu computador.

| O quê | Onde |
| --- | --- |
| Chaves e `known_hosts` | `~/.ssh`, a mesma pasta do comando `ssh` |
| Chaves que podem entrar neste computador | `~/.ssh/authorized_keys`. No Windows, em contas de administrador, `C:\ProgramData\ssh\administrators_authorized_keys` |
| Senhas e passphrases | Cofre do sistema: Gerenciador de Credenciais no Windows, Secret Service no Linux. Sem um cofre ativo, um arquivo cifrado com uma senha mestra |
| Hosts, snippets, túneis e ajustes | `dados.db`, na pasta de dados do aplicativo. Não contém senhas. Quando uma versão nova muda o formato, uma cópia do anterior fica ao lado, como `dados.db.v4` |
| Arquivos remotos abertos no computador | `edicoes`, na mesma pasta, até a sessão ou o aplicativo ser fechado. O que você salvou e não enviou nunca é apagado |
| Registro de diagnóstico | `logs`, na mesma pasta. Não contém senhas, endereços nem nomes de arquivos |
| Saídas de terminal | `Documentos/ssh-logs`, só quando você pede para salvar |

## Desenvolvimento

### Tecnologias

| Parte | Usa |
| --- | --- |
| Aplicativo e janelas | [Tauri](https://tauri.app) |
| SSH, chaves e túneis | [russh](https://github.com/warp-tech/russh) |
| Banco local | SQLite, com [rusqlite](https://github.com/rusqlite/rusqlite) |
| Interface | TypeScript, [Svelte](https://svelte.dev) e [xterm.js](https://xtermjs.org) |

### Estrutura

```text
backend/                 Rust
├── crates/domain          regras
├── crates/application     casos de uso
├── crates/infrastructure  SSH, disco e cofre
└── app                    aplicativo Tauri
frontend/                TypeScript e Svelte
└── src/                   domain, application, infrastructure e presentation
```

As dependências apontam sempre para o domínio, e há testes que impedem o contrário:

```mermaid
flowchart LR
  app --> infrastructure --> application --> domain
  app --> application
```

### Executar

Requer Rust, instalado com o [rustup](https://rustup.rs), que baixa sozinho a versão do projeto, Node.js 22 e os [pré-requisitos do Tauri](https://tauri.app/start/prerequisites/).

```bash
git clone https://github.com/GianBala/SSH-Manager.git
cd SSH-Manager/frontend && npm install
cd ../backend/app && ../../frontend/node_modules/.bin/tauri dev
```

> [!TIP]
> Para experimentar sem tocar nos seus dados, aponte `SSH_MANAGER_SSH_DIR` (no lugar de `~/.ssh`) e
> `SSH_MANAGER_DATA_DIR` (hosts e cofre) para outras pastas. As senhas usadas assim ficam separadas no
> cofre do sistema.

### Testar

A partir da raiz do projeto:

```bash
(cd frontend && npm run check && npm test)
(cd backend && cargo test --workspace && cargo clippy --workspace --all-targets)
```

Os testes contra um servidor SSH real usam um container descartável. Os comandos estão no início de
[`tests/ssh_server/main.rs`](backend/crates/infrastructure/tests/ssh_server/main.rs).

O GitHub repete tudo isso a cada pull request, no Windows e no Linux, e toda semana procura falhas conhecidas nas
dependências.

### Gerar os instaladores

```bash
# Windows, em backend/target/release/bundle/nsis. A pasta neutra evita que o caminho da sua conta fique no programa
cd backend/app && CARGO_HOME=C:/cargo ../../frontend/node_modules/.bin/tauri build --bundles nsis

# Linux, em dist, a partir de qualquer sistema com Docker (na raiz do projeto)
docker build -f backend/app/deb.Dockerfile --output dist .
docker build -f backend/app/arch/Dockerfile --output dist .   # Arch, a partir do .deb
docker build -f backend/app/fedora/Dockerfile --output dist . # Fedora, a partir do .deb
```

Ao mudar uma dependência, rode `npm run avisos` em `frontend` para atualizar as licenças de terceiros.

## Licença

Copyright © 2026 Giancarlo (GianBala). **Todos os direitos reservados.**

O código está público para leitura, mas não é de uso livre. Você pode usar, sem custo, os programas das
[Releases](https://github.com/GianBala/SSH-Manager/releases). Copiar, modificar ou redistribuir o código depende
de autorização, e as instruções de desenvolvimento acima não mudam isso. Os termos completos estão em
[LICENSE](LICENSE). Os componentes de terceiros seguem as próprias licenças, reunidas
em [AVISOS-DE-TERCEIROS.txt](AVISOS-DE-TERCEIROS.txt).
