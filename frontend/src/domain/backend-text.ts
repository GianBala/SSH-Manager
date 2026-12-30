import { language } from './i18n';

/**
 * Mensagens que o backend escreve em português, e a versão em inglês. `{0}` guarda o que varia,
 * que também é traduzido se for uma mensagem daqui. Um teste confere se não falta nenhuma.
 */
export const backendEn: Record<string, string> = {
  'este host não existe mais': 'this host no longer exists',
  '“{0}”: {1}': '“{0}”: {1}',
  'use uma senha com pelo menos {0} caracteres': 'use a password with at least {0} characters',
  'só arquivos podem ser abertos': 'only files can be opened',
  'senha mestra incorreta': 'wrong master password',
  'sem permissão': 'permission denied',
  'primeira conexão com este servidor: confirme a identidade': 'first connection to this server: confirm its identity',
  'preencha o nome e o comando': 'fill in the name and the command',
  'o usuário contém caracteres inválidos': 'the user contains invalid characters',
  'o sistema não permitiu encerrar essa conexão': 'the system did not allow ending that connection',
  'o servidor recusou {0}': 'the server rejected {0}',
  'o servidor não permitiu alterar o authorized_keys (código {0})': 'the server did not allow changing authorized_keys (code {0})',
  'ausente': 'missing',
  'o servidor não permite túneis': 'the server does not allow tunnels',
  'o servidor não conseguiu alcançar o destino': 'the server could not reach the destination',
  'o servidor não aceita entrar com {0}': 'the server does not accept signing in with a {0}',
  'chave': 'key',
  'senha': 'password',
  'esta chave': 'this key',
  'a senha': 'the password',
  'o servidor demorou demais para responder': 'the server took too long to respond',
  'o segredo não foi guardado porque o cofre continua bloqueado': 'the secret was not stored because the vault is still locked',
  'o programa escolhido não está mais neste computador': 'the chosen program is no longer on this computer',
  'o nome não pode ter barra': 'the name cannot contain a slash',
  'o nome não pode ser “{0}”': 'the name cannot be “{0}”',
  'o nome da chave aceita letras sem acento, números, ponto, hífen e sublinhado': 'key names accept unaccented letters, numbers, periods, hyphens and underscores',
  'o endereço contém caracteres inválidos': 'the address contains invalid characters',
  'o cofre está bloqueado': 'the vault is locked',
  'o arquivo mudou no servidor depois que você o abriu': 'the file changed on the server after you opened it',
  'não foi possível ver as conexões deste computador: {0}': 'could not look at this computer’s connections: {0}',
  'não foi possível usar o cofre de senhas: {0}': 'could not use the password vault: {0}',
  'não foi possível usar o arquivo: {0}': 'could not use the file: {0}',
  'não foi possível ler a chave privada: {0}': 'could not read the private key: {0}',
  'não foi possível alcançar o servidor: {0}': 'could not reach the server: {0}',
  'não foi possível acessar os dados salvos: {0}': 'could not access the saved data: {0}',
  'não foi possível acessar a chave: {0}': 'could not access the key: {0}',
  'não foi possível abrir o terminal deste computador: {0}': 'could not open this computer’s terminal: {0}',
  'não foi possível abrir o programa: {0}': 'could not open the program: {0}',
  'não foi possível abrir a porta: {0}': 'could not open the port: {0}',
  'não encontrado': 'not found',
  'já existe uma chave com o nome {0}': 'there is already a key named {0}',
  'já existe algo com esse nome': 'something with that name already exists',
  'informe um nome': 'enter a name',
  'informe o usuário': 'enter the user',
  'informe o endereço do servidor': 'enter the server’s address',
  'falha na conexão SSH: {0}': 'SSH connection failed: {0}',
  'este túnel não existe mais': 'this tunnel no longer exists',
  'este snippet não existe mais': 'this snippet no longer exists',
  'este servidor não oferece transferência de arquivos (SFTP)': 'this server does not offer file transfer (SFTP)',
  'este nome é reservado, escolha outro': 'this name is reserved, choose another',
  'este arquivo passa de {0} MB; baixe-o para abrir': 'this file is over {0} MB; download it to open it',
  'este arquivo não é uma chave privada reconhecida': 'this file is not a recognized private key',
  'este arquivo não é um backup do SSH Manager': 'this file is not an SSH Manager backup',
  'esta edição já foi encerrada': 'this edit has already ended',
  'essa conexão já não está aberta': 'that connection is no longer open',
  'escreva o destino como endereço:porta, por exemplo localhost:5432': 'write the destination as address:port, for example localhost:5432',
  'dê um nome à chave': 'give the key a name',
  'destino inválido: {0}': 'invalid destination: {0}',
  'conexão cancelada': 'connection cancelled',
  'cancelado': 'cancelled',
  'a sessão foi encerrada': 'the session has ended',
  'a senha não abre este backup, ou o arquivo está danificado': 'the password does not open this backup, or the file is damaged',
  'a porta {0} é reservada neste computador; escolha uma acima de 1023': 'port {0} is reserved on this computer; choose one above 1023',
  'a porta {0} já está em uso neste computador': 'port {0} is already in use on this computer',
  'a porta deve ficar entre 1 e 65535': 'the port must be between 1 and 65535',
  'a porta deste computador deve ficar entre 1 e 65535': 'the port on this computer must be between 1 and 65535',
  'a pasta não pode ir para dentro dela mesma': 'a folder cannot go inside itself',
  'a parte pública desta chave não está disponível': 'the public part of this key is not available',
  'a identidade do servidor não foi aceita': 'the server’s identity was not accepted',
  'a identidade deste servidor mudou': 'this server’s identity has changed',
  'a conexão com o servidor caiu': 'the connection to the server was lost',
  'a conexão caiu': 'the connection was lost',
  'a chave {0} não está mais em ~/.ssh': 'the key {0} is no longer in ~/.ssh',
  'a chave está protegida: informe a passphrase correta': 'the key is protected: enter the correct passphrase',
  'a chave confirmada não é a que o servidor apresentou': 'the confirmed key is not the one the server presented',
  'os dados foram criados por uma versão mais nova do aplicativo': 'the data was created by a newer version of the app',
  'não foi possível restringir o acesso ao arquivo': 'could not restrict access to the file',
  'entrada inválida em known_hosts: {0}': 'invalid entry in known_hosts: {0}',
  'o disco está cheio': 'the disk is full',
  'a pasta não está vazia': 'the folder is not empty',
  'o Windows não usa este tipo de permissão': 'Windows does not use this kind of permission',
  'nenhum editor de texto encontrado': 'no text editor found',
  'falha ao cifrar': 'encryption failed',
  'arquivo em formato desconhecido': 'unknown file format',
  'o servidor recusou a operação': 'the server refused the operation',
  'o servidor recusou a operação; o disco pode estar cheio': 'the server refused the operation; the disk may be full',
  'nada responde neste endereço e porta': 'nothing answers at this address and port',
  'não há rota até ele': 'there is no route to it',
  'a conexão foi interrompida': 'the connection was interrupted',
  'ele não respondeu a tempo': 'it did not respond in time',
  'o servidor encerrou a conexão': 'the server closed the connection',
  'passphrase incorreta': 'wrong passphrase',
  'o servidor recusou o comando': 'the server refused the command',
  'há arquivos demais com este nome': 'there are too many files with this name',
  'preferências grandes demais': 'preferences are too large',
  'só páginas da web podem ser abertas': 'only web pages can be opened',
  'informe o que buscar': 'enter what to search for',
  'nome de chave inválido': 'invalid key name',
};

const patterns = Object.entries(backendEn)
  .filter(([text]) => text.includes('{0}'))
  .map(([text, english]) => {
    const literal = text.replace(/[.*+?^$()|[\]\\]/g, '\\$&').replace(/\{\d\}/g, '(.+)');
    return { size: literal.length, pattern: new RegExp(`^${literal}$`, 'su'), english };
  })
  // O mais específico primeiro: “o servidor recusou {0}” cabe em muita coisa.
  .sort((a, b) => b.size - a.size);

function toEnglish(message: string): string {
  if (Object.hasOwn(backendEn, message)) return backendEn[message]!;
  for (const { pattern, english } of patterns) {
    const parts = pattern.exec(message);
    if (parts) return english.replace(/\{(\d)\}/g, (_, at: string) => toEnglish(parts[Number(at) + 1]!));
  }
  // Mensagens do sistema operacional e do servidor ficam como vieram.
  return message;
}

/** Uma mensagem do backend no idioma da interface. */
export const fromBackend = (message: string): string => (language() === 'en' ? toEnglish(message) : message);
