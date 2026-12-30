import { Channel, invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { open } from '@tauri-apps/plugin-dialog';
import type { Gateways } from '../application/gateways';
import type { Question } from '../domain/question';
import type { SessionEnd } from '../domain/session';

type ScreenEvent = { kind: 'hostsChanged' } | { kind: 'question'; id: number; question: Question };

export const tauriGateways: Gateways = {
  hosts: {
    list: () => invoke('host_list'),
    create: (details) => invoke('host_create', { details }),
    update: (id, details) => invoke('host_update', { id, details }),
    remove: (id) => invoke('host_remove', { id }),
    restore: (id) => invoke('host_restore', { id }),
    hasPassword: (id) => invoke('host_has_password', { id }),
    setPassword: (id, password) => invoke('host_set_password', { id, password }),
    previewImport: () => invoke('import_preview'),
    import: (aliases) => invoke('import_hosts', { aliases }),
  },
  keys: {
    list: () => invoke('key_list'),
    generate: ({ name, kind, passphrase }) => invoke('key_generate', { name, kind, passphrase }),
    import: (path, name, passphrase) => invoke('key_import', { path, name, passphrase }),
    rename: (from, to) => invoke('key_rename', { old: from, new: to }),
    delete: (name) => invoke('key_delete', { name }),
    install: (name, host) => invoke('key_install', { name, host }),
  },
  connections: {
    async openTerminal(host, { cols, rows }, output) {
      const channel = new Channel<ArrayBuffer | SessionEnd>();
      channel.onmessage = (message) => {
        if (message instanceof ArrayBuffer) output.data(new Uint8Array(message));
        else output.ended(message);
      };
      const id = await invoke<number>('terminal_open', { host, cols, rows, output: channel });
      return {
        write: (data) => invoke('terminal_write', { id, data }),
        resize: (size) => invoke('terminal_resize', { id, ...size }),
        acknowledge: (bytes) => void invoke('terminal_ack', { id, bytes }),
        close: () => invoke('terminal_close', { id }),
      };
    },
    trust: (host, fingerprint, replace) => invoke('server_trust', { host, fingerprint, replace }),
  },
  system: {
    listen({ hostsChanged, question }) {
      const events = new Channel<ScreenEvent>();
      events.onmessage = (event) => {
        if (event.kind === 'hostsChanged') return hostsChanged();
        question(event.question, (answer) => {
          const { values = null, remember = false } = answer ?? {};
          void invoke('question_answer', { id: event.id, values, remember });
        });
      };
      return invoke('screen_attach', { events });
    },
    pickFile: (title) => open({ title, multiple: false, directory: false }),
    copy: (text) => writeText(text),
  },
};
