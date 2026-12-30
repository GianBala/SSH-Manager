import type { Failure } from '../../domain/failure';
import type { DialogKind, Dialogs } from '../app-state.svelte';

export interface DialogProps<K extends DialogKind> {
  data: Dialogs[K]['data'];
  busy: boolean;
  failure: Failure | null;
  /** Texto pronto de `failure`. */
  error: string | null;
  onsubmit: (answer: Dialogs[K]['answer']) => void;
  oncancel: () => void;
}
