<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Snippet as SavedCommand } from '../domain/snippet';

  let { snippet, children }: { snippet: SavedCommand; children: Snippet } = $props();
</script>

<li>
  <b>{snippet.name}</b>
  <code class="mono">{snippet.command}</code>
  <div>{@render children()}</div>
</li>

<style>
  li { display: flex; flex-direction: column; gap: 8px; padding: 14px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); animation: rise 0.42s var(--ease) backwards; }
  b { overflow-wrap: anywhere; }
  code { flex: 1; display: -webkit-box; overflow: hidden; color: var(--dim); white-space: pre-wrap; -webkit-box-orient: vertical; -webkit-line-clamp: 6; line-clamp: 6; }
  div { display: flex; flex-wrap: wrap; gap: 8px; }
  div :global(.btn) { min-height: 34px; padding: 4px 12px; font-size: 14px; }
</style>
