import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** Muda quando uma dependência entra, sai ou troca de versão. A versão do próprio aplicativo não conta. */
export function fingerprint(root) {
  const cargo = readFileSync(join(root, 'backend/Cargo.lock'), 'utf8').replace(/\r\n/g, '\n').split('\n\n').filter((entry) => entry.includes('\nsource = '));
  const { packages } = JSON.parse(readFileSync(join(root, 'frontend/package-lock.json'), 'utf8'));
  const npm = Object.entries(packages).filter(([path]) => path).map(([path, { version }]) => `${path} ${version}`);
  return createHash('sha256').update([...cargo, ...npm].map((entry) => entry.trim()).join('\n')).digest('hex');
}
