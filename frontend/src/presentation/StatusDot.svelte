<script lang="ts">
  import type { SessionPhase } from '../domain/session';

  let { phase }: { phase: SessionPhase } = $props();
</script>

<i class={phase}></i>

<style>
  i { flex: none; width: 9px; height: 9px; border-radius: 50%; background: var(--live); }
  .connecting { background: none; border: 2px solid var(--focus); border-right-color: transparent; animation: spin 0.7s linear infinite; }
  .reconnecting { background: none; border: 2px solid var(--bad); border-right-color: transparent; animation: spin 0.7s linear infinite; }
  .confirming { background: var(--accent); }
  .ended { background: var(--dim); }
  /* Além da cor, a forma muda: quadrado é problema. */
  .lost, .failed { border-radius: 2px; background: var(--bad); }
</style>
