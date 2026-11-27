<script lang="ts">
  interface Props {
    width?: string;
    height?: string;
    radius?: string;
    count?: number;
  }

  let { width = '100%', height = '1rem', radius = 'var(--radius-md)', count = 1 }: Props = $props();
</script>

{#each Array(count) as _, index (index)}
  <div
    class="os-skeleton"
    style={`width:${width};height:${height};border-radius:${radius}`}
    aria-hidden="true"
  ></div>
{/each}
