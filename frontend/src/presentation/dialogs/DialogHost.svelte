<script lang="ts">
  import type { Component } from 'svelte';
  import { asFailure, describe, type Failure } from '../../domain/failure';
  import type { AppState, DialogKind, OpenDialog } from '../app-state.svelte';
  import AuthorizeDialog from './AuthorizeDialog.svelte';
  import BackupDialog from './BackupDialog.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import ConflictDialog from './ConflictDialog.svelte';
  import type { DialogProps } from './dialog-props';
  import GenerateKeyDialog from './GenerateKeyDialog.svelte';
  import ImportHostsDialog from './ImportHostsDialog.svelte';
  import ImportKeyDialog from './ImportKeyDialog.svelte';
  import InstallKeyDialog from './InstallKeyDialog.svelte';
  import KeyLimitsDialog from './KeyLimitsDialog.svelte';
  import LicensesDialog from './LicensesDialog.svelte';
  import NameDialog from './NameDialog.svelte';
  import PermissionsDialog from './PermissionsDialog.svelte';
  import ProgramDialog from './ProgramDialog.svelte';
  import QuestionDialog from './QuestionDialog.svelte';
  import RenameKeyDialog from './RenameKeyDialog.svelte';
  import ReverseDialog from './ReverseDialog.svelte';
  import SnippetDialog from './SnippetDialog.svelte';
  import TrustDialog from './TrustDialog.svelte';
  import TunnelDialog from './TunnelDialog.svelte';
  import VariablesDialog from './VariablesDialog.svelte';

  let { app }: { app: AppState } = $props();

  const components: { [K in DialogKind]: Component<DialogProps<K>> } = {
    question: QuestionDialog,
    trust: TrustDialog,
    importHosts: ImportHostsDialog,
    generateKey: GenerateKeyDialog,
    importKey: ImportKeyDialog,
    renameKey: RenameKeyDialog,
    installKey: InstallKeyDialog,
    confirm: ConfirmDialog,
    authorize: AuthorizeDialog,
    keyLimits: KeyLimitsDialog,
    licenses: LicensesDialog,
    name: NameDialog,
    snippet: SnippetDialog,
    variables: VariablesDialog,
    tunnel: TunnelDialog,
    reverse: ReverseDialog,
    backup: BackupDialog,
    conflict: ConflictDialog,
    permissions: PermissionsDialog,
    program: ProgramDialog,
  };

  const current = $derived(app.dialogs[0]);
  let busy = $state(false);
  let failure = $state.raw<Failure | null>(null);

  async function submit(dialog: OpenDialog, answer: Parameters<OpenDialog['close']>[0] & {}) {
    busy = true;
    failure = null;
    try {
      await dialog.attempt(answer);
      dialog.close(answer);
    } catch (error) {
      failure = asFailure(error);
    } finally {
      busy = false;
    }
  }

  function cancel(dialog: OpenDialog) {
    failure = null;
    dialog.close(null);
  }
</script>

{#key current?.id}
  {#if current}
    {const Content = $derived(components[current.kind] as Component<DialogProps<DialogKind>>)}
    <Content
      data={current.data}
      {busy}
      {failure}
      error={failure && describe(failure)}
      onsubmit={(answer) => void submit(current, answer)}
      oncancel={() => cancel(current)}
    />
  {/if}
{/key}
