<script lang="ts">
  import { trIfKnown } from '../domain/i18n';
  import { osLook } from './icons';

  let { os, small = false }: { os: string | null; small?: boolean } = $props();
  const look = $derived(osLook(os));
</script>

<span class={['os', { small }]} style:background={look.color} title={trIfKnown(look.name)}>
  <svg class="icon" viewBox="0 0 24 24" role="img" aria-label={trIfKnown(look.name)}>
    {#each look.shapes.circles ?? [] as [cx, cy, r]}<circle {cx} {cy} {r} />{/each}
    {#if look.shapes.path}<path d={look.shapes.path} />{/if}
  </svg>
</span>

<style>
  .os { display: grid; place-items: center; flex: none; width: 42px; height: 42px; border-radius: 12px; color: #fff; }
  svg { width: 24px; height: 24px; }
  .small { width: 36px; height: 36px; border-radius: 10px; }
  .small svg { width: 20px; height: 20px; }
</style>
