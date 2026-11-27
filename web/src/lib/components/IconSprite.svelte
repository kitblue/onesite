<script lang="ts">
  import { iconPaths } from '$lib/icons';
  const entries = Object.entries(iconPaths);
</script>

<!-- 全站唯一一份 SVG sprite，仅注入一次；其余组件通过 <use href="#i-name"> 引用 -->
<svg width="0" height="0" aria-hidden="true" focusable="false" style="position:absolute">
  {#each entries as [name, body] (name)}
    <symbol id={`i-${name}`} viewBox="0 0 24 24">{@html body}</symbol>
  {/each}
</svg>
