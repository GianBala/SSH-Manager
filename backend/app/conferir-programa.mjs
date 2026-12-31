// Barra o pacote se o programa levar o caminho da pasta pessoal de quem o compilou.
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.platform === 'win32') {
  const program = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../target/release/ssh-manager.exe')).toString('latin1').toLowerCase();
  const home = Buffer.from(homedir().toLowerCase()).toString('latin1');
  if ([home, home.replaceAll('\\', '/')].some((path) => program.includes(path))) {
    console.error(`O programa contém o caminho ${homedir()}. Compile com CARGO_HOME em uma pasta neutra, como C:\\cargo.`);
    process.exit(1);
  }
}
