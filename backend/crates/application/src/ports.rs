//! O que os casos de uso precisam do mundo externo.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use sshm_domain::external::SshDestination;
use sshm_domain::files::Entry;
use sshm_domain::host::{Host, HostDraft, HostId};
use sshm_domain::key::{KeyInfo, KeyKind, KeyName};
use sshm_domain::key_limits::KeyLimits;
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::snippet::{Snippet, SnippetDraft, SnippetId};
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use sshm_domain::this_computer::Address;
use sshm_domain::tunnel::{Destination, Tunnel, TunnelDraft, TunnelId};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::backup::BackupContent;
use crate::edits::EditStatus;
use crate::searches::{Found, SearchEnd, Seen};
use crate::transfers::TransferStatus;
use crate::tunnels::TunnelStatus;

// ---------------------------------------------------------------- dados salvos

#[derive(Debug, Error)]
#[error("não foi possível acessar os dados salvos: {0}")]
pub struct StoreError(pub String);

/// Registro das identidades de servidores já confirmadas.
pub trait ServerKeyStore: Send + Sync {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError>;
    /// Chaves que o usuário proibiu para o servidor, como tipo e chave no formato OpenSSH.
    fn revoked(&self, endpoint: &Endpoint) -> Result<Vec<String>, StoreError>;
    /// Acrescenta uma chave, sem mexer nas existentes.
    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError>;
    /// Troca todas as chaves do servidor por esta.
    fn replace(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError>;
}

pub trait HostRepository: Send + Sync {
    fn list(&self) -> Result<Vec<Host>, StoreError>;
    fn get(&self, id: &HostId) -> Result<Option<Host>, StoreError>;
    fn insert(&self, details: &HostDraft) -> Result<Host, StoreError>;
    /// Grava só os campos do usuário. Devolve `false` se o host não existe mais.
    fn update(&self, id: &HostId, details: &HostDraft) -> Result<bool, StoreError>;
    fn remove(&self, id: &HostId) -> Result<Option<Host>, StoreError>;
    /// Recoloca um host removido, com o mesmo identificador.
    fn restore(&self, host: &Host) -> Result<(), StoreError>;
    fn set_os(&self, id: &HostId, os: Os) -> Result<(), StoreError>;
    fn record_connection(&self, id: &HostId) -> Result<(), StoreError>;
    /// O destino em que a senha guardada vale. `None` se ele nunca mudou desde que ela foi guardada.
    fn password_login(&self, id: &HostId) -> Result<Option<String>, StoreError>;
    fn set_password_login(&self, id: &HostId, login: &str) -> Result<(), StoreError>;
    /// Troca a lista de pastas favoritas. Devolve `false` se o host não existe mais.
    fn set_favorites(&self, id: &HostId, folders: &[String]) -> Result<bool, StoreError>;
    /// O host passa a entrar com esta chave. O resto do cadastro fica como está.
    fn set_key(&self, id: &HostId, key: &KeyName) -> Result<(), StoreError>;
    /// Acompanha a chave renomeada (`Some`) ou volta os hosts dela para senha (`None`).
    fn change_key(&self, old: &KeyName, new: Option<&KeyName>) -> Result<(), StoreError>;
}

pub trait SnippetRepository: Send + Sync {
    fn list(&self) -> Result<Vec<Snippet>, StoreError>;
    fn insert(&self, details: &SnippetDraft) -> Result<Snippet, StoreError>;
    /// Devolve `false` se ele não existe mais.
    fn update(&self, id: &SnippetId, details: &SnippetDraft) -> Result<bool, StoreError>;
    fn remove(&self, id: &SnippetId) -> Result<Option<Snippet>, StoreError>;
    /// Recoloca um snippet, com o mesmo identificador.
    fn restore(&self, snippet: &Snippet) -> Result<(), StoreError>;
}

pub trait TunnelRepository: Send + Sync {
    fn list(&self) -> Result<Vec<Tunnel>, StoreError>;
    fn get(&self, id: &TunnelId) -> Result<Option<Tunnel>, StoreError>;
    fn insert(&self, details: &TunnelDraft) -> Result<Tunnel, StoreError>;
    /// O aviso do túnel volta a valer. Devolve `false` se ele não existe mais.
    fn update(&self, id: &TunnelId, details: &TunnelDraft) -> Result<bool, StoreError>;
    fn remove(&self, id: &TunnelId) -> Result<Option<Tunnel>, StoreError>;
    /// Guarda que o usuário leu o aviso. Devolve `false` se ele não existe mais.
    fn acknowledge(&self, id: &TunnelId) -> Result<bool, StoreError>;
    /// Recoloca um túnel, com o mesmo identificador.
    fn restore(&self, tunnel: &Tunnel) -> Result<(), StoreError>;
}

#[derive(Debug, Error)]
pub enum BackupFileError {
    #[error("a senha não abre este backup, ou o arquivo está danificado")]
    WrongPassword,
    #[error("este arquivo não é um backup do SSH Manager")]
    NotABackup,
    #[error("não foi possível usar o arquivo: {0}")]
    Failed(String),
}

/// Arquivo de backup, ilegível sem a senha.
pub trait BackupFile: Send + Sync {
    fn write(
        &self,
        path: &Path,
        password: &Secret,
        content: &BackupContent,
    ) -> Result<(), BackupFileError>;
    fn read(&self, path: &Path, password: &Secret) -> Result<BackupContent, BackupFileError>;
}

/// Preferências da tela. O formato é assunto dela; aqui é só um texto a guardar.
pub trait SettingsStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, StoreError>;
    fn save(&self, settings: &str) -> Result<(), StoreError>;
}

/// Onde ficam as saídas de terminal que o usuário pede para guardar.
pub trait TranscriptStore: Send + Sync {
    /// Grava sem sobrescrever e devolve o caminho do arquivo criado.
    fn save(&self, name: &str, text: &str) -> Result<PathBuf, StoreError>;
}

// ---------------------------------------------------------------------- chaves

#[derive(Debug, Error)]
pub enum KeyStoreError {
    #[error("já existe uma chave com o nome {}", .0.as_str())]
    AlreadyExists(KeyName),
    #[error("a chave {} não está mais em ~/.ssh", .0.as_str())]
    NotFound(KeyName),
    #[error("a chave está protegida: informe a passphrase correta")]
    PassphraseRequired,
    #[error("este arquivo não é uma chave privada reconhecida")]
    NotAKey,
    #[error("não foi possível acessar a chave: {0}")]
    Io(String),
}

/// Chaves guardadas em `~/.ssh`.
pub trait KeyStore: Send + Sync {
    fn list(&self) -> Result<Vec<KeyInfo>, KeyStoreError>;
    fn get(&self, name: &KeyName) -> Result<KeyInfo, KeyStoreError>;
    fn path(&self, name: &KeyName) -> PathBuf;
    fn generate(
        &self,
        name: &KeyName,
        kind: KeyKind,
        passphrase: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError>;
    /// Copia uma chave de outro lugar, convertendo para o formato OpenSSH se preciso.
    fn import(
        &self,
        source: &Path,
        name: &KeyName,
        passphrase: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError>;
    /// Conteúdo do arquivo da chave privada, como está.
    fn text(&self, name: &KeyName) -> Result<Secret, KeyStoreError>;
    /// Grava os arquivos de uma chave que veio de um backup, sem alterar nada neles.
    fn restore(
        &self,
        name: &KeyName,
        private: &Secret,
        public: Option<&str>,
    ) -> Result<(), KeyStoreError>;
    fn rename(&self, old: &KeyName, new: &KeyName) -> Result<(), KeyStoreError>;
    fn delete(&self, name: &KeyName) -> Result<(), KeyStoreError>;
    /// Encontra a chave citada em um `IdentityFile`, se ela estiver em `~/.ssh`.
    fn find(&self, identity_file: &str) -> Option<KeyName>;
}

/// O `~/.ssh/config` do usuário.
pub trait SshConfigSource: Send + Sync {
    /// Texto do arquivo, com os `Include` já expandidos. Vazio se o arquivo não existe.
    fn read(&self) -> Result<String, StoreError>;
    /// Usuário que o comando `ssh` usaria quando o arquivo não informa um.
    fn default_user(&self) -> String;
}

// -------------------------------------------------------------------- segredos

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SecretId {
    HostPassword(HostId),
    /// Pela impressão digital, para sobreviver à troca de nome da chave.
    KeyPassphrase(String),
}

#[derive(Debug, Error)]
pub enum VaultError {
    /// Sem cofre do sistema: os segredos ficam em um arquivo cifrado por uma senha mestra.
    #[error("o cofre está bloqueado")]
    Locked {
        /// Ainda não há senha mestra; a próxima informada passa a valer.
        create: bool,
    },
    #[error("senha mestra incorreta")]
    WrongMasterPassword,
    #[error("não foi possível usar o cofre de senhas: {0}")]
    Failed(String),
}

pub trait SecretVault: Send + Sync {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError>;
    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError>;
    fn delete(&self, id: &SecretId) -> Result<(), VaultError>;
    fn unlock(&self, master_password: &Secret) -> Result<(), VaultError>;
}

// --------------------------------------------------------- conversa com o usuário

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengePrompt {
    pub text: String,
    /// Se a resposta pode aparecer enquanto é digitada.
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    Password {
        host: String,
        retry: bool,
    },
    Passphrase {
        key: String,
        retry: bool,
    },
    /// Perguntas feitas pelo servidor, como um código de verificação.
    Challenge {
        host: String,
        title: String,
        instructions: String,
        prompts: Vec<ChallengePrompt>,
    },
    MasterPassword {
        create: bool,
        retry: bool,
    },
}

pub struct Answer {
    pub values: Vec<Secret>,
    /// O usuário quer guardar a resposta no cofre.
    pub remember: bool,
}

#[async_trait]
pub trait UserInterface: Send + Sync {
    /// Pergunta ao usuário e espera. `None` se ele cancelar.
    async fn ask(&self, question: Question) -> Option<Answer>;
    /// Avisa que a lista de hosts mudou sem ação do usuário.
    fn hosts_changed(&self);
    fn transfer_changed(&self, transfer: TransferStatus);
    fn tunnel_changed(&self, tunnel: TunnelStatus);
    /// O arquivo aberto no editor foi salvo, ou o que havia para enviar já foi.
    fn edit_changed(&self, edit: EditStatus);
}

// -------------------------------------------------------------------- arquivos

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FileError {
    #[error("não encontrado")]
    NotFound,
    #[error("sem permissão")]
    Denied,
    #[error("já existe algo com esse nome")]
    AlreadyExists,
    #[error("a conexão caiu")]
    Closed,
    #[error("cancelado")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl FileError {
    /// Texto para o diagnóstico. A mensagem do servidor pode citar o arquivo.
    pub fn summary(&self) -> String {
        match self {
            Self::Other(_) => "o sistema de arquivos recusou a operação".to_owned(),
            known => known.to_string(),
        }
    }
}

/// O que acompanha um arquivo copiado, além do conteúdo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attributes {
    /// Milissegundos desde 1970.
    pub modified: Option<u64>,
    /// Usado só quando o arquivo ainda não existe; os outros mantêm as permissões que têm.
    pub mode: Option<u32>,
    /// Veio de um servidor. O Windows passa a tratá-lo como um arquivo baixado da internet.
    pub downloaded: bool,
}

/// Arquivos de um lugar, com os caminhos no formato dele.
#[async_trait]
pub trait FileSystem: Send + Sync {
    /// Transforma em caminho absoluto. `~` é a pasta pessoal.
    async fn resolve(&self, path: &str) -> Result<String, FileError>;
    async fn list(&self, path: &str) -> Result<Vec<Entry>, FileError>;
    /// Informações do destino, se for um link.
    async fn stat(&self, path: &str) -> Result<Entry, FileError>;
    /// Informações do próprio link.
    async fn inspect(&self, path: &str) -> Result<Entry, FileError>;
    async fn create_folder(&self, path: &str) -> Result<(), FileError>;
    /// Falha se já existir algo em `to`.
    async fn rename(&self, from: &str, to: &str) -> Result<(), FileError>;
    async fn remove_file(&self, path: &str) -> Result<(), FileError>;
    /// Só remove uma pasta vazia.
    async fn remove_folder(&self, path: &str) -> Result<(), FileError>;
    async fn set_mode(&self, path: &str, mode: u32) -> Result<(), FileError>;
    async fn read(&self, path: &str) -> Result<Box<dyn FileReader>, FileError>;
    /// Cria um arquivo ou troca o conteúdo de um existente.
    async fn write(
        &self,
        path: &str,
        attributes: &Attributes,
    ) -> Result<Box<dyn FileWriter>, FileError>;

    fn join(&self, folder: &str, name: &str) -> String;
    /// `None` quando não há pasta acima.
    fn parent(&self, path: &str) -> Option<String>;
    /// Nome equivalente que pode ser usado aqui.
    fn adapt_name(&self, name: &str) -> String;
    /// Se nomes que só diferem em maiúsculas são o mesmo arquivo.
    fn ignores_case(&self) -> bool;
}

#[async_trait]
pub trait FileReader: Send {
    /// Próximo pedaço, ou `None` no fim do arquivo.
    async fn next(&mut self) -> Result<Option<Vec<u8>>, FileError>;
}

/// O arquivo só aparece no destino, com o conteúdo inteiro, depois de `finish`.
#[async_trait]
pub trait FileWriter: Send {
    async fn write(&mut self, data: &[u8]) -> Result<(), FileError>;
    async fn finish(self: Box<Self>) -> Result<(), FileError>;
    async fn discard(self: Box<Self>);
}

/// Recebe o andamento de uma busca.
pub trait SearchSink: Send + Sync {
    /// Achados novos, que podem ser nenhum, e o total de pastas vistas até agora.
    fn found(&self, found: Vec<Found>, seen: Seen);
    /// Nada mais será entregue.
    fn ended(&self, end: SearchEnd);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    /// Executável ou, no Linux, o atalho `.desktop` que diz como abri-lo.
    pub path: PathBuf,
    /// O sistema o isola, e ele pode não enxergar os arquivos abertos por aqui.
    pub confined: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramList {
    /// Os que declaram abrir o tipo de arquivo pedido.
    pub suited: Vec<Program>,
    pub others: Vec<Program>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenFileError {
    #[error("o programa escolhido não está mais neste computador")]
    ProgramMissing,
    #[error("não foi possível abrir o programa: {0}")]
    Other(String),
}

/// Programas deste computador.
pub trait Programs: Send + Sync {
    /// Procura os instalados. `extensions` vem em minúsculas e sem ponto.
    fn list(&self, extensions: &[String]) -> ProgramList;
    fn open_with(&self, file: &Path, program: &Path) -> Result<(), OpenFileError>;
    /// Abre no programa que o sistema associa ao arquivo. Se for um executável, isso o executa.
    fn open_by_default(&self, file: &Path) -> Result<(), OpenFileError>;
    /// Abre em um editor de texto, seja qual for o tipo do arquivo.
    fn open_as_text(&self, file: &Path) -> Result<(), OpenFileError>;
}

// ------------------------------------------------------------------------ SSH

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("não foi possível alcançar o servidor: {0}")]
    Unreachable(String),
    #[error("o servidor demorou demais para responder")]
    TimedOut,
    /// A checagem de identidade recusou a chave do servidor.
    #[error("a identidade do servidor não foi aceita")]
    IdentityRejected,
    #[error("o servidor recusou {0}")]
    AuthenticationFailed(&'static str),
    #[error("o servidor não aceita entrar com {0}")]
    MethodNotAccepted(&'static str),
    #[error("conexão cancelada")]
    Cancelled,
    #[error("não foi possível ler a chave privada: {0}")]
    KeyUnreadable(String),
    #[error("o servidor não libera a transferência de arquivos (SFTP) para este acesso")]
    NoFileAccess,
    /// Insistir não adianta: ele faria as mesmas perguntas de novo.
    #[error("o servidor fez perguntas demais sem deixar entrar")]
    TooManyQuestions,
    #[error("falha na conexão SSH: {0}")]
    Protocol(String),
}

/// Decide se a chave apresentada pelo servidor é aceita, antes de enviar credenciais.
pub type IdentityGate = Arc<dyn Fn(&ServerKey) -> bool + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Login {
    Password,
    Key(PathBuf),
}

/// Fornece credenciais à medida que o servidor pede. `None` cancela a conexão.
#[async_trait]
pub trait Credentials: Send + Sync {
    /// `retry` indica que a senha anterior foi recusada.
    async fn password(&self, retry: bool) -> Option<Secret>;
    async fn passphrase(&self, retry: bool) -> Option<Secret>;
    async fn answers(
        &self,
        title: String,
        instructions: String,
        prompts: Vec<ChallengePrompt>,
    ) -> Option<Vec<Secret>>;
}

#[async_trait]
pub trait SshConnector: Send + Sync {
    /// `known_algorithms` vem primeiro na negociação, para o servidor apresentar
    /// a mesma chave que já foi registrada.
    async fn connect(
        &self,
        target: &Target,
        login: &Login,
        known_algorithms: &[String],
        gate: IdentityGate,
        credentials: &dyn Credentials,
    ) -> Result<Box<dyn SshConnection>, ConnectError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: Option<u32>,
    pub stdout: Vec<u8>,
}

#[async_trait]
pub trait SshConnection: Send + Sync {
    async fn open_shell(&self, size: TerminalSize) -> Result<Shell, ConnectError>;
    /// Executa um comando em um canal separado e devolve a saída.
    async fn run(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ConnectError>;
    /// Acesso aos arquivos do servidor, em um canal separado.
    async fn open_files(&self) -> Result<Arc<dyn FileSystem>, ConnectError>;
    /// Liga a um serviço que o servidor alcança.
    async fn open_direct(&self, to: &Destination) -> Result<Box<dyn Stream>, ForwardError>;
    /// Pede uma porta do servidor que só ele alcance, e recebe o que chegar por ela. O servidor pode
    /// não respeitar o alcance pedido, e não avisa.
    async fn listen(&self, port: u16) -> Result<Box<dyn PortListener>, ListenError>;
    /// Diz ao servidor que a conexão é de um túnel, e espera enquanto ela durar. Devolve `true` se
    /// alguém a encerrou de lá, de propósito, e `false` se não dá mais para saber. Um servidor que
    /// recusa o sinal não atrapalha o túnel.
    async fn mark_tunnel(&self) -> bool;
    /// Como o servidor se apresentou, por exemplo `SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13`.
    fn software(&self) -> &str;
    /// Se a conexão já caiu.
    fn is_closed(&self) -> bool;
    /// O servidor avisou que estava encerrando a conexão. Uma queda não avisa.
    fn closed_by_server(&self) -> bool;
    async fn disconnect(&self);
}

/// Ligação por onde passam bytes nos dois sentidos.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

#[derive(Debug, Error)]
pub enum ForwardError {
    #[error("o servidor não permite esse túnel")]
    Prohibited,
    #[error("o servidor não conseguiu alcançar o destino")]
    Unreachable,
    #[error("a conexão com o servidor caiu")]
    Closed,
}

/// Por que o servidor não abriu uma porta. O protocolo não diz o motivo de uma recusa.
#[derive(Debug, PartialEq, Eq)]
pub enum ListenError {
    Refused,
    Closed,
}

#[derive(Debug, Error)]
#[error("nada responde na porta {0} deste computador")]
pub struct NoLocalService(pub u16);

#[derive(Debug, Error)]
pub enum LocalPortError {
    #[error("a porta {0} já está em uso neste computador")]
    InUse(u16),
    #[error("a porta {0} é reservada neste computador; escolha uma acima de 1023")]
    Reserved(u16),
    #[error("não foi possível abrir a porta: {0}")]
    Other(String),
}

/// Portas deste computador.
#[async_trait]
pub trait LocalPorts: Send + Sync {
    /// Só recebe ligações deste próprio computador. A porta é liberada quando o resultado é
    /// descartado.
    async fn listen(&self, port: u16) -> Result<Box<dyn PortListener>, LocalPortError>;
    /// Liga a um serviço deste computador.
    async fn connect(&self, port: u16) -> Result<Box<dyn Stream>, NoLocalService>;
}

#[async_trait]
pub trait PortListener: Send {
    /// Próxima ligação. Precisa ser seguro cancelar a espera.
    async fn accept(&mut self) -> Box<dyn Stream>;
}

pub struct Shell {
    pub input: Box<dyn ShellInput>,
    pub output: Box<dyn ShellOutput>,
    /// O servidor negou o terminal, como a uma chave que só pode usar arquivos ou túneis.
    pub refused: bool,
}

#[derive(Debug, Error)]
#[error("a sessão foi encerrada")]
pub struct SessionClosed;

#[derive(Debug, Error)]
#[error("não foi possível abrir o terminal deste computador: {0}")]
pub struct LocalShellError(pub String);

/// Shell do próprio computador.
#[async_trait]
pub trait LocalShell: Send + Sync {
    /// O shell é encerrado quando a entrada (`Shell::input`) é descartada.
    async fn open(&self, size: TerminalSize) -> Result<Shell, LocalShellError>;
}

#[async_trait]
pub trait ShellInput: Send + Sync {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed>;
    async fn resize(&self, size: TerminalSize) -> Result<(), SessionClosed>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellEvent {
    Data(Vec<u8>),
    Exit(u32),
}

#[async_trait]
pub trait ShellOutput: Send {
    /// Próximo evento, ou `None` quando a conexão acaba. Precisa ser seguro cancelar a espera.
    async fn next(&mut self) -> Option<ShellEvent>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// O shell terminou, como após `exit`.
    Exited(u32),
    /// O servidor encerrou a sessão, sem um código.
    Closed,
    /// A conexão caiu sem o shell terminar.
    Lost,
}

/// Destino da saída do terminal, normalmente a tela.
pub trait TerminalSink: Send + Sync {
    fn output(&self, data: Vec<u8>);
    /// O servidor negou o terminal. A sessão continua, porque os arquivos podem estar liberados.
    fn refused(&self);
    fn ended(&self, reason: EndReason);
}

/// Um processo, sem confundi-lo com outro que venha a receber o mesmo número.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessId {
    pub pid: u32,
    /// Quando começou, em segundos desde 1970.
    pub started: u64,
}

/// Quem abriu uma conexão de fora do app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenedBy {
    /// O usuário, em um terminal do sistema.
    User,
    /// O usuário, no terminal local deste aplicativo.
    ThisApp,
    Program(String),
}

/// Programa deste computador com uma conexão SSH aberta. A linha de comando fica fora daqui: ela
/// pode conter uma senha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalProcess {
    pub id: ProcessId,
    pub program: String,
    /// Tem janela própria, e encerrar a conexão fecha o programa inteiro.
    pub windowed: bool,
    pub opened_by: OpenedBy,
    /// O que foi pedido ao programa.
    pub destination: Option<SshDestination>,
    /// Com quem ele está conectado.
    pub remotes: Vec<SocketAddr>,
    /// Pertence ao usuário, que então pode encerrá-lo.
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExternalError {
    #[error("não foi possível ver as conexões deste computador: {0}")]
    Unavailable(String),
    #[error("essa conexão já não está aberta")]
    Gone,
    #[error("o sistema não permitiu encerrar essa conexão")]
    Denied,
}

/// Conexões SSH de outros programas.
pub trait ExternalConnections: Send + Sync {
    fn list(&self) -> Result<Vec<ExternalProcess>, ExternalError>;
    /// Encerra o processo, se ele ainda for o mesmo e ainda for uma conexão do usuário.
    fn end(&self, id: ProcessId) -> Result<(), ExternalError>;
}

/// O que libera a porta do servidor SSH neste computador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firewall {
    /// Ligado, e deixa outros computadores entrarem.
    Open,
    /// Deixa entrar só em parte das redes, como as marcadas como privadas no Windows.
    Partial,
    /// Só nas redes que o Windows marca como privadas ou de domínio, e não nas públicas.
    Private,
    Closed,
    /// Nenhum firewall ligado.
    Off,
    /// O sistema só mostra a um administrador.
    Unknown,
}

/// O servidor SSH deste computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerStatus {
    /// O aplicativo sabe ligar e desligar o servidor neste sistema.
    pub manageable: bool,
    pub installed: bool,
    pub running: bool,
    /// Liga junto com o computador.
    pub automatic: bool,
    pub ports: Vec<u16>,
    /// As portas são as de costume, porque só um administrador pode ver as verdadeiras.
    pub ports_guessed: bool,
    pub firewall: Firewall,
    /// Aceita senha, além de chaves. `None` se só um administrador pode ver.
    pub passwords: Option<bool>,
    /// Com as senhas recusadas, algum caso ainda as aceita. `None` se só um administrador pode ver.
    pub password_exceptions: Option<bool>,
    /// As chaves autorizadas ficam em um arquivo que só um administrador vê.
    pub keys_protected: bool,
    /// Outros lugares com chaves que entram, que o aplicativo não mostra nem altera.
    pub other_keys: Vec<String>,
    /// O firewall barra as redes públicas, e a rede em uso é uma delas.
    pub on_blocked_public: bool,
}

/// Chave que pode entrar neste computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizedKey {
    pub kind: String,
    pub fingerprint: String,
    pub comment: String,
    /// Desativada, ela continua no arquivo, mas não entra.
    pub active: bool,
    /// `None` se foram escritos de um jeito que o aplicativo não edita.
    pub limits: Option<KeyLimits>,
    /// Os limites como estão no arquivo.
    pub options: String,
    /// Fica em um aparelho, que pode exigir um PIN.
    pub hardware: bool,
    /// Como está no arquivo.
    pub line: String,
}

impl AuthorizedKey {
    /// Garante a entrada se as senhas forem bloqueadas.
    pub fn is_way_in(&self) -> bool {
        self.active && self.limits.as_ref().is_some_and(KeyLimits::is_way_in)
    }
}

/// Alguém conectado a este computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// O processo que atende a conexão. O `pid` ou o `started` é 0 se o sistema não informar.
    pub id: ProcessId,
    pub address: String,
    /// `None` se o sistema não informar, ou se a pessoa ainda não entrou.
    pub user: Option<String>,
    /// `None` se o registro do servidor não disser, ou se o usuário não puder lê-lo.
    pub sign_in: Option<SignIn>,
    /// `None` se o sistema não informar, ou se a pessoa ainda não entrou.
    pub activity: Option<Activity>,
}

/// O que alguém conectado abriu neste computador. Sem nada, a conexão pode estar parada ou servir
/// a um túnel de outro programa, que o servidor não conta a ninguém.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub terminal: bool,
    pub command: bool,
    pub files: bool,
    /// Aberto pelo aplicativo, que deixa um sinal. Os demais não aparecem.
    pub tunnel: bool,
}

/// Com o que alguém entrou neste computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    Password,
    /// A impressão digital da chave, que é tudo o que o servidor registra dela.
    Key(String),
}

/// Tudo o que o aplicativo pode pedir a um administrador. Nada além disto é executado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminTask {
    /// Só olhar o que é escondido dos demais.
    Inspect,
    /// Instala, se faltar, liga e libera na rede local.
    TurnOn,
    TurnOff,
    /// Libera ou barra quem está em uma rede pública. Só existe no Windows.
    AllowPublic(bool),
    /// `false` só aceita chaves.
    SetPasswords(bool),
    Authorize(String),
    Revoke(String),
    /// Troca os limites da chave desta linha.
    SetLimits {
        line: String,
        options: String,
    },
    /// `false` desativa a chave, sem tirá-la do arquivo.
    SetActive {
        line: String,
        active: bool,
    },
    End(Vec<ProcessId>),
}

/// O que o administrador vê, devolvido depois de cada pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub ports: Vec<u16>,
    pub firewall: Firewall,
    pub passwords: Option<bool>,
    pub password_exceptions: Option<bool>,
    /// `None` quando as chaves não são protegidas, e podem ser lidas sem permissão.
    pub keys: Option<Vec<AuthorizedKey>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServerError {
    #[error("não foi possível ver o servidor SSH deste computador: {0}")]
    Unavailable(String),
    #[error("essa conexão já não está aberta")]
    Gone,
    /// O pedido só funciona com um administrador.
    #[error("esse pedido precisa da permissão de administrador")]
    Protected,
    #[error("a permissão de administrador não foi dada")]
    Cancelled,
    /// A senha estava errada, ou as regras do sistema não permitem.
    #[error("o sistema negou a permissão de administrador, e nada foi alterado")]
    Denied,
    /// Falta ao sistema como pedir a senha. O usuário pode executar o comando por conta própria.
    #[error("este sistema não tem como pedir a senha de administrador")]
    NoPrompt { command: String },
    #[error("autorize uma chave para a sua conta antes de bloquear as senhas")]
    NoKey,
    #[error("isto não é uma chave pública; ela é uma linha que começa com ssh-ed25519 ou ssh-rsa")]
    NotAKey,
    #[error("essa chave já está na lista, e nada foi alterado")]
    KeyExists,
    #[error("essa chave já está na lista, mas desativada")]
    KeyInactive,
    /// Alguém mexeu no arquivo depois que a tela o leu.
    #[error("as chaves mudaram nesse meio-tempo, e nada foi alterado; confira a lista")]
    KeyChanged,
    #[error("não foi possível ler o arquivo: {0}")]
    File(String),
    #[error("o servidor lê as chaves de outro lugar: {0}")]
    KeysElsewhere(String),
    #[error("não foi possível alterar as chaves autorizadas: {0}")]
    Keys(String),
    #[error("não foi possível instalar o servidor SSH: {0}")]
    Install(String),
    #[error("a configuração não foi aceita e voltou ao que era: {0}")]
    Config(String),
    #[error("o sistema não concluiu o pedido: {0}")]
    Failed(String),
}

/// O servidor SSH deste computador, com o que qualquer usuário pode ver e fazer.
pub trait LocalServer: Send + Sync {
    fn status(&self) -> Result<ServerStatus, ServerError>;
    fn addresses(&self) -> Vec<Address>;
    /// Nome da conta em uso.
    fn user(&self) -> String;
    /// `seen` são as portas que o administrador viu, para quando só ele pode ver as verdadeiras.
    fn incoming(&self, seen: &[u16]) -> Result<Vec<Incoming>, ServerError>;
    /// Encerra uma conexão do próprio usuário.
    fn end(&self, id: ProcessId) -> Result<(), ServerError>;
    fn keys(&self) -> Result<Vec<AuthorizedKey>, ServerError>;
    fn authorize(&self, line: &str) -> Result<(), ServerError>;
    fn revoke(&self, line: &str) -> Result<(), ServerError>;
    fn set_limits(&self, line: &str, options: &str) -> Result<(), ServerError>;
    fn set_active(&self, line: &str, active: bool) -> Result<(), ServerError>;
    /// Conteúdo de um arquivo `.pub`.
    fn read_public(&self, path: &Path) -> Result<String, ServerError>;
}

/// Executa pedidos com a permissão de administrador, que o sistema pede ao usuário.
pub trait Administrator: Send + Sync {
    fn perform(&self, task: AdminTask) -> Result<Inspection, ServerError>;
}
