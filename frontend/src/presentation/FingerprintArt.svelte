<script lang="ts">
  import { tr } from '../domain/i18n';
  import { ART_HEIGHT, ART_WIDTH, fingerprintArt } from '../domain/fingerprint-art';

  let { fingerprint, draw = false }: { fingerprint: string; draw?: boolean } = $props();
  const dots = $derived(fingerprintArt(fingerprint));
</script>

<svg class={{ draw }} viewBox="0 0 {ART_WIDTH * 10 + 6} {ART_HEIGHT * 10 + 10}" role="img" aria-label={tr('Desenho da impressão digital')}>
  {#each dots as { x, y, visits }, i}
    <circle cx={8 + x * 10} cy={10 + y * 10} r={Math.min(4.8, 1.6 + visits * 0.8)} style:animation-delay="{i * 14}ms" />
  {/each}
</svg>

<style>
  svg { display: block; width: 100%; border-radius: 10px; background: var(--raised); }
  circle { fill: var(--focus); transform-box: fill-box; transform-origin: center; }
  .draw circle { animation: pop 0.3s var(--ease) backwards; }
</style>
