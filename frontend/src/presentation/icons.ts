export const icons = {
  host: 'M4 5h16v6H4zM4 13h16v6H4zM8 8h.01M8 16h.01',
  key: 'M15 4a5 5 0 1 1-4.6 7L4 17.500V20h3v-2h2v-2h2l1.500-1.500M16 8h.01',
  find: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4',
  plus: 'M12 5v14M5 12h14',
  close: 'M6 6l12 12M18 6L6 18',
  check: 'M5 12.500l4.500 4.500L19 7.500',
  tunnel: 'M3 18v-5a9 9 0 0 1 18 0v5M8 18v-5a4 4 0 0 1 8 0v5M2 18h20',
  snippet: 'M8 7l-5 5 5 5M16 7l5 5-5 5M13.500 5l-3 14',
  live: 'M3 12h4l3-8 4 16 3-8h4',
  computer: 'M4 5h16v11H4zM9 20h6M12 16v4',
  settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4',
  split: 'M4 5h16v14H4zM12 5v14',
  look: 'M12 3a9 9 0 1 0 0 18c2 0 2-1.500 1.500-2.500S14 16 16 16h2a3 3 0 0 0 3-3c0-6-4-10-9-10zM8 10h.01M12 7h.01M16 10h.01',
  save: 'M12 4v11M7 11l5 5 5-5M5 20h14',
  terminal: 'M4 5h16v14H4zM8 10l3 2.500L8 15M13 15h3',
  right: 'M5 12h14M13 6l6 6-6 6',
  up: 'M12 20V6M6 11l6-6 6 6',
  down: 'M12 4v14M6 13l6 6 6-6',
  file: 'M6 3h8l4 4v14H6zM14 3v4h4',
  folder: 'M3 6h6l2 2.500h10V19H3z',
  star: 'M12 4l2.400 5.100 5.600.700-4.100 3.800 1.100 5.500L12 16.400 7 19.100l1.100-5.500L4 9.800l5.600-.700z',
  open: 'M6 9l6 6 6-6',
  newFolder: 'M3 6h6l2 2.500h10V19H3zM12 11v5.500M9.250 13.750h5.500',
  refresh: 'M19 12a7 7 0 1 1-2-5l2 2M19 4v5h-5',
  eye: 'M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12zM12 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5z',
  edit: 'M4 20l1-4L16 5l3 3L8 19zM14 7l3 3',
  openWith: 'M4 5h16v14H4zM4 9h16M10 16l4-4M10.500 12H14v3.500',
  rename: 'M9 5h6M12 5v14M9 19h6M8 8H3v8h5M16 8h5v8h-5',
  lock: 'M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3',
  bin: 'M5 7h14M10 4h4M7 7l1 13h8l1-13M10.500 11v5M13.500 11v5',
  undo: 'M9 7L4 12l5 5M4 12h10a5 5 0 0 1 0 10',
} as const;
export type IconName = keyof typeof icons;

interface OsLook {
  name: string;
  color: string;
  /** Partes internas do SVG, em um quadro de 24 por 24. */
  shapes: { path?: string; circles?: [x: number, y: number, r: number][] };
}

/** Desenhos próprios que lembram cada sistema, sem usar as marcas registradas. */
const systems: Record<string, OsLook> = {
  ubuntu: { name: 'Ubuntu', color: '#c2451b', shapes: { circles: [[12, 12, 6], [12, 4.5, 1.6], [5.5, 16, 1.6], [18.5, 16, 1.6]] } },
  debian: { name: 'Debian', color: '#a8174a', shapes: { path: 'M13 12c-2 1-3-2-1-3s5 1 4 4-6 4-8 1-1-9 5-10 7 4 7 6' } },
  raspberrypi: { name: 'Raspberry Pi OS', color: '#a3264a', shapes: { path: 'M12 8c-4-1-7 2-6 6s4 6 6 6 5-2 6-6-2-7-6-6zM12 8c0-3-2-4-4-4 0 2 1 4 4 4zM12 8c0-3 2-4 4-4 0 2-1 4-4 4z' } },
  alpine: { name: 'Alpine', color: '#0d5c86', shapes: { path: 'M2 18l7-11 4 6 2-3 7 8z' } },
  fedora: { name: 'Fedora', color: '#2f5597', shapes: { path: 'M8 20v-9a4.500 4.500 0 0 1 8.500-2M5 13h9' } },
  redhat: { name: 'Red Hat e derivados', color: '#a52019', shapes: { path: 'M3 15c3 4 15 5 18 1M6.500 14.500L8 8c3-2 6-2 8 0l1.500 7' } },
  arch: { name: 'Arch Linux', color: '#14698f', shapes: { path: 'M12 3l8 17c-3-2-5-3-8-3s-5 1-8 3z' } },
  suse: { name: 'SUSE', color: '#33720f', shapes: { path: 'M3 14c2-6 9-8 14-6l4 4c-2 2-5 2-7 1M3 14c0 4 6 5 8 1M17 11h.01' } },
  linux: { name: 'Linux', color: '#4a4a51', shapes: { path: 'M4 5h16v14H4zM8 10l3 2.500L8 15M13 15h3' } },
  macos: { name: 'macOS', color: '#5a5a63', shapes: { path: 'M9 9h6v6H9zM9 9H6.500A2.500 2.500 0 1 1 9 6.500zM15 9V6.500A2.500 2.500 0 1 1 17.500 9zM15 15h2.500a2.500 2.500 0 1 1-2.500 2.500zM9 15v2.500A2.500 2.500 0 1 1 6.500 15z' } },
  freebsd: { name: 'FreeBSD', color: '#97251f', shapes: { circles: [[12, 13, 6.5]], path: 'M7 8C5 7 4 5 4 4c2 0 4 1 5 2.500M17 8c2-1 3-3 3-4-2 0-4 1-5 2.500' } },
  windows: { name: 'Windows', color: '#1565a8', shapes: { path: 'M4 6l7-1v6.500H4zM13 4.700L20 4v7.500h-7zM4 13h7v6l-7-1zM13 13h7v7l-7-.700z' } },
};
/** O terminal deste computador, que não é um host. */
const local: OsLook = { name: 'Este computador', color: '#4a4a51', shapes: { path: 'M4 5h16v11H4zM9 20h6M12 16v4' } };
const unknown: OsLook = { name: 'Sistema ainda não identificado', color: '#5d5d66', shapes: { path: icons.host } };

export const osLook = (os: string | null) => os === 'local' ? local : (os !== null && systems[os]) || unknown;
