import type { Text } from '../domain/i18n';
import type { View } from './app-state.svelte';
import type { IconName } from './icons';

/** Telas do menu lateral, na ordem em que aparecem. */
export const sections: { view: View; icon: IconName; name: Text }[] = [
  { view: 'hosts', icon: 'host', name: 'Hosts' },
  { view: 'keys', icon: 'key', name: 'Chaves' },
  { view: 'tunnels', icon: 'tunnel', name: 'Túneis' },
  { view: 'snippets', icon: 'snippet', name: 'Snippets' },
  { view: 'live', icon: 'live', name: 'Conexões' },
  { view: 'computer', icon: 'computer', name: 'Este computador' },
  { view: 'settings', icon: 'settings', name: 'Ajustes' },
];
