import { Channel, invoke } from '@tauri-apps/api/core';
import type { TerminalGateway } from '../application/terminal-gateway';
import type { SessionEnd } from '../domain/session';

export const tauriTerminalGateway: TerminalGateway = {
  async open(connection, size, output) {
    const channel = new Channel<ArrayBuffer | SessionEnd>();
    channel.onmessage = (message) => {
      if (message instanceof ArrayBuffer) output.data(new Uint8Array(message));
      else output.ended(message);
    };
    const id = await invoke<number>('terminal_open', {
      request: { ...connection, ...size },
      output: channel,
    });
    return {
      write: (data) => invoke('terminal_write', { id, data }),
      resize: ({ cols, rows }) => invoke('terminal_resize', { id, cols, rows }),
      acknowledge: (bytes) => void invoke('terminal_ack', { id, bytes }),
      close: () => invoke('terminal_close', { id }),
    };
  },
  trust: (address, port, fingerprint) => invoke('server_trust', { address, port, fingerprint }),
};
