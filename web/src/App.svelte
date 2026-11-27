<script lang="ts">
  import { onMount } from 'svelte';
  import IconSprite from '$lib/components/IconSprite.svelte';
  import Toast from '$lib/components/Toast.svelte';
  import Portal from './routes/Portal.svelte';
  import Admin from './routes/Admin.svelte';
  import { currentRoute, onRouteChange, type Route } from '$lib/router';

  let route = $state<Route>('portal');

  onMount(() => {
    route = currentRoute();
    return onRouteChange(() => {
      route = currentRoute();
    });
  });
</script>

<IconSprite />

{#if route === 'admin'}
  <Admin />
{:else}
  <Portal />
{/if}

<Toast />
