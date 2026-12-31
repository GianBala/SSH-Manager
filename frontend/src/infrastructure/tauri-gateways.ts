import { tr } from '../domain/i18n';
import { getVersion } from '@tauri-apps/api/app';
import { Channel, invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';
import { open, save } from '@tauri-apps/plugin-dialog';
import type { Gateways, TerminalOutput, TerminalSession } from '../application/gateways';
import { asFailure } from '../domain/failure';
import type { Edit, SearchEvent, Transfer } from '../domain/files';
import { readNotices } from '../domain/notices';
import { programAt } from '../domain/programs';
import type { Question } from '../domain/question';
import type { SessionEnd, TerminalRefused } from '../domain/session';
import type { TunnelStatus } from '../domain/tunnel';

type ScreenEvent =
  | { kind: 'hostsChanged' }
  | { kind: 'question'; id: number; question: Question }
  | { kind: 'transferChanged'; transfer: Transfer }
  | { kind: 'editChanged'; edit: Edit }
  | { kind: 'tunnelChanged'; status: TunnelStatus };

async function openTerminal(
  command: string,
  args: Record<string, unknown>,
  output: TerminalOutput,
): Promise<TerminalSession> {
  const channel = new Channel<ArrayBuffer | SessionEnd | TerminalRefused>();
  channel.onmessage = (message) => {
    if (message instanceof ArrayBuffer) output.data(new Uint8Array(message));
    else if ('refused' in message) output.refused();
    else output.ended(message);
  };
  const id = await invoke<number>(command, { ...args, output: channel });
  return {
    id,
    write: (data) => invoke('terminal_write', { id, data }),
    resize: (size) => invoke('terminal_resize', { id, ...size }),
    acknowledge: (bytes) => void invoke('terminal_ack', { id, bytes }),
    close: () => invoke('terminal_close', { id }),
  };
}

const filters = (extension?: string) => (extension ? [{ name: tr('Backup do SSH Manager'), extensions: [extension] }] : []);

export const tauriGateways: Gateways = {
  hosts: {
    list: () => invoke('host_list'),
    create: (details) => invoke('host_create', { details }),
    update: (id, details) => invoke('host_update', { id, details }),
    remove: (id) => invoke('host_remove', { id }),
    restore: (id) => invoke('host_restore', { id }),
    setFavorite: (id, folder, favorite) => invoke('host_set_favorite', { id, folder, favorite }),
    hasPassword: (id) => invoke('host_has_password', { id }),
    passwordElsewhere: (id) => invoke('host_password_elsewhere', { id }),
    keepPassword: (id) => invoke('host_keep_password', { id }),
    setPassword: (id, password) => invoke('host_set_password', { id, password }),
    previewImport: (group) => invoke('import_preview', { group }),
    import: (aliases, group) => invoke('import_hosts', { aliases, group }),
  },
  keys: {
    list: () => invoke('key_list'),
    generate: ({ name, kind, passphrase }) => invoke('key_generate', { name, kind, passphrase }),
    import: (path, name, passphrase) => invoke('key_import', { path, name, passphrase }),
    rename: (from, to) => invoke('key_rename', { old: from, new: to }),
    delete: (name) => invoke('key_delete', { name }),
    install: (name, host) => invoke('key_install', { name, host }),
    citedBy: (name) => invoke('key_cited_by', { name }),
  },
  connections: {
    openTerminal: (host, size, output) => openTerminal('terminal_open', { host, ...size }, output),
    reopenTerminal: (host, size, output) => openTerminal('terminal_reopen', { host, ...size }, output),
    openLocalTerminal: (size, output) => openTerminal('terminal_open_local', { ...size }, output),
    trust: (host, fingerprint, replace) => invoke('server_trust', { host, fingerprint, replace }),
  },
  files: {
    open: (host) => invoke('files_open', { host }),
    close: (id) => invoke('terminal_close', { id }),
    list: (session, path) => invoke('file_list', { session, path }),
    startIn: (session, folder) => invoke('file_start', { session, folder }),
    createFolder: (session, folder, name) => invoke('file_create_folder', { session, folder, name }),
    rename: (session, path, name) => invoke('file_rename', { session, path, name }),
    move: (session, paths, folder) => invoke('file_move', { session, paths, folder }),
    remove: (session, paths) => invoke('file_delete', { session, paths }),
    setMode: (session, paths, mode, inside) => invoke('file_set_mode', { session, paths, mode, inside }),
    conflicts: (request) => invoke('transfer_conflicts', { request }),
    start: (request) => invoke('transfer_start', { request }),
    retry: (id, from, to) => invoke('transfer_retry', { id, from, to }),
    cancel: (id) => invoke('transfer_cancel', { id }),
    async search(request, onevent) {
      const events = new Channel<SearchEvent>();
      events.onmessage = onevent;
      const id = await invoke<number>('search_start', { ...request, events });
      return () => invoke('search_cancel', { id });
    },
    edit: (session, path, program) => invoke('edit_open', { session, path, program }),
    async sendEdit(id, session, overwrite) {
      try {
        await invoke('edit_send', { id, session, overwrite });
        return true;
      } catch (error) {
        if (asFailure(error).code === 'changedOnServer') return false;
        throw error;
      }
    },
    closeEdit: (id) => invoke('edit_close', { id }),
  },
  programs: {
    groups: () => invoke('file_groups'),
    list: (extensions) => invoke('program_list', { extensions }),
    async pick() {
      // No Linux, um executável não tem extensão.
      const filters = navigator.userAgent.includes('Windows') ? [{ name: tr('Programas'), extensions: ['exe'] }] : [];
      const path = await open({ title: tr('Escolha o programa'), multiple: false, directory: false, filters });
      return path === null ? null : programAt(path);
    },
  },
  snippets: {
    list: () => invoke('snippet_list'),
    create: (details) => invoke('snippet_create', { details }),
    update: (id, details) => invoke('snippet_update', { id, details }),
    remove: (id) => invoke('snippet_remove', { id }),
    restore: (id) => invoke('snippet_restore', { id }),
  },
  tunnels: {
    list: () => invoke('tunnel_list'),
    create: (details) => invoke('tunnel_create', { details }),
    update: (id, details) => invoke('tunnel_update', { id, details }),
    remove: (id) => invoke('tunnel_remove', { id }),
    restore: (id) => invoke('tunnel_restore', { id }),
    acknowledge: (id) => invoke('tunnel_acknowledge', { id }),
    start: (id, allowNetwork) => invoke('tunnel_start', { id, allowNetwork }),
    stop: (id) => invoke('tunnel_stop', { id }),
  },
  external: {
    list: () => invoke('external_list'),
    end: (pid, started) => invoke('external_end', { pid, started }),
  },
  computer: {
    overview: () => invoke('computer_overview'),
    inspect: () => invoke('computer_inspect'),
    incoming: () => invoke('computer_incoming'),
    end: (list) => invoke('computer_end', { connections: list.map(({ pid, started }) => ({ pid, started })) }),
    turnOn: () => invoke('computer_turn_on'),
    allowPublic: (allowed) => invoke('computer_allow_public', { allowed }),
    turnOff: () => invoke('computer_turn_off'),
    setPasswords: (allowed) => invoke('computer_set_passwords', { allowed }),
    async pickPublicKey() {
      const filters = [{ name: tr('Chaves públicas'), extensions: ['pub'] }];
      const path = await open({ title: tr('Escolha a chave pública'), multiple: false, directory: false, filters });
      return path === null ? null : invoke('computer_read_public', { path });
    },
    authorize: (text) => invoke('computer_authorize', { text }),
    revoke: (line) => invoke('computer_revoke', { line }),
    setLimits: (line, limits) => invoke('computer_set_limits', { line, limits }),
    setActive: (line, active) => invoke('computer_set_active', { line, active }),
  },
  backup: {
    export: (path, password) => invoke('backup_export', { path, password }),
    restore: (path, password) => invoke('backup_restore', { path, password }),
  },
  system: {
    version: getVersion,
    // São centenas de kB: só carregam quando alguém pede.
    licenses: async () => {
      const [own, others] = await Promise.all([import('../../../LICENSE?raw'), import('../../../AVISOS-DE-TERCEIROS.txt?raw')]);
      return { own: own.default, components: readNotices(others.default) };
    },
    async listen({ hostsChanged, question, transferChanged, editChanged, tunnelChanged, dropping, dropped, closing }) {
      const events = new Channel<ScreenEvent>();
      events.onmessage = (event) => {
        switch (event.kind) {
          case 'hostsChanged': return hostsChanged();
          case 'transferChanged': return transferChanged(event.transfer);
          case 'editChanged': return editChanged(event.edit);
          case 'tunnelChanged': return tunnelChanged(event.status);
          case 'question':
            question(event.question, (answer) => {
              const { values = null, remember = false } = answer ?? {};
              void invoke('question_answer', { id: event.id, values, remember });
            });
        }
      };
      await getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (payload.type === 'over') return;
        dropping(payload.type === 'enter');
        if (payload.type === 'drop') dropped(payload.paths);
      });
      await getCurrentWindow().onCloseRequested(async (event) => {
        if (!(await closing())) event.preventDefault();
      });
      await invoke('screen_attach', { events });
    },
    pickFile: (title, extension) => open({ title, multiple: false, directory: false, filters: filters(extension) }),
    saveFile: (title, name, extension) => save({ title, defaultPath: `${name}.${extension}`, filters: filters(extension) }),
    copy: (text) => writeText(text),
    clipboard: () => readText(),
    openLink: (url) => invoke('link_open', { url }),
    logError: (message) => void invoke('log_screen_error', { message }),
    openLogs: () => invoke('log_folder_open'),
    language: () => invoke('system_language'),
    setWindowTheme: (theme) => getCurrentWindow().setTheme(theme === 'auto' ? null : theme),
  },
  settings: {
    load: () => invoke('settings_load'),
    save: (value) => invoke('settings_save', { value }),
  },
  transcripts: {
    save: (name, text) => invoke('transcript_save', { name, text }),
    openFolder: () => invoke('transcript_folder_open'),
  },
};
