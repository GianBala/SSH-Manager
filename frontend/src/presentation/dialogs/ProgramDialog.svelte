<script lang="ts">
  import { tr, trIfKnown } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { asFailure, describe } from '../../domain/failure';
  import type { InstalledProgram, Program } from '../../domain/programs';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'program'> = $props();
  const { list, current } = untrack(() => data);
  const known = [...list.suited, ...list.others];
  const isKnown = ({ path }: Program) => !path || known.some((p) => p.path === path);

  /** Escolhidos pelo caminho, agora ou em outra vez. */
  let picked = $state.raw<Program[]>(isKnown(current) ? [] : [current]);
  let chosen = $state(current.path);
  let always = $state(false);
  let problem = $state<string | null>(null);

  async function pick() {
    problem = null;
    try {
      const program = await data.pick();
      if (!program) return;
      if (!isKnown(program) && !picked.some((p) => p.path === program.path)) picked = [...picked, program];
      chosen = program.path;
    } catch (reason) {
      problem = describe(asFailure(reason));
    }
  }

  function submit() {
    const program = [data.standard, ...picked, ...known].find((p) => p.path === chosen);
    if (program) onsubmit({ program: { name: program.name, path: program.path }, always });
  }
</script>

{#snippet option(program: Program | InstalledProgram)}
  <label class={{ chosen: chosen === program.path }}>
    <input type="radio" name="program" value={program.path} bind:group={chosen} />
    <span title={program.path}>
      <b>{trIfKnown(program.name)}</b>
      {#if 'confined' in program && program.confined}<small>{tr('Instalado como Snap: pode não conseguir ler o arquivo')}</small>{/if}
    </span>
  </label>
{/snippet}

<Dialog title={data.title} action={data.action} {busy} error={error ?? problem} onsubmit={submit} {oncancel}>
  <div class="list" role="radiogroup" aria-label={tr('Programas')}>
    {@render option(data.standard)}
    {#each picked as program (program.path)}{@render option(program)}{/each}
    {#each list.suited as program (program.path)}{@render option(program)}{/each}
    {#if list.others.length}
      <details open={list.others.some((p) => p.path === current.path)}>
        <summary>{tr('Outros programas')}</summary>
        {#each list.others as program (program.path)}{@render option(program)}{/each}
      </details>
    {/if}
  </div>
  <button type="button" class="btn" id="pick-program" onclick={() => void pick()}>{tr('Escolher executável…')}</button>
  {#if data.remember}
    <label class="check">
      <input type="checkbox" bind:checked={always} />
      <span>{tr('Sempre usar para .{0}', data.remember)}</span>
    </label>
  {/if}
</Dialog>

<style>
  .list { max-height: 44dvh; margin: 12px 0; overflow: auto; border: 1px solid var(--line); border-radius: 12px; }
  .list label { display: flex; align-items: center; gap: 12px; padding: 9px 14px; cursor: pointer; transition: background-color 0.15s; }
  .list label:hover, .chosen { background: var(--raised); }
  .list :focus-visible { outline-offset: -2px; }
  input[type='radio'] { flex: none; width: 18px; min-height: 18px; margin: 0; padding: 0; accent-color: var(--focus); }
  b { display: block; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  small { display: block; font-size: 14px; color: var(--dim); }
  summary { padding: 9px 14px; font-size: 14px; font-weight: 600; color: var(--dim); cursor: pointer; }
  details { border-top: 1px solid var(--line); }
  .check { margin-top: 14px; cursor: pointer; }
</style>
