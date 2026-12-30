<script lang="ts">
  import { type IconName, icons } from './icons';

  let { name, size = 20 }: { name: IconName; size?: number } = $props();
</script>

<svg class="icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true"><path d={icons[name]} /></svg>
