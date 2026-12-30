import { tr } from './i18n';
/** Conexão SSH aberta neste computador por outro programa. */
export interface ExternalConnection {
  pid: number;
  /** Início do processo, em segundos desde 1970. Com o `pid`, o identifica. */
  started: number;
  program: string;
  /** Tem janela própria: encerrar fecha o programa inteiro. */
  windowed: boolean;
  /** `null` se foi o usuário, em um terminal do sistema. */
  openedBy: { kind: 'thisApp' } | { kind: 'program'; name: string } | null;
  /** Nome do host cadastrado com o mesmo destino. */
  host: string | null;
  destinations: string[];
  /** Só os processos do próprio usuário podem ser encerrados. */
  mine: boolean;
}

export const destinationText = ({ destinations }: ExternalConnection) => destinations.join(', ') || tr('destino desconhecido');

export function originText({ program, openedBy }: ExternalConnection): string {
  if (!openedBy) return program;
  return openedBy.kind === 'thisApp' ? tr('{0}, no terminal deste app', program) : tr('{0}, aberto por {1}', program, openedBy.name);
}
