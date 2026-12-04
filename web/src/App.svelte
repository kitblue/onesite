<script lang="ts">
  import { onMount } from 'svelte';
  import IconSprite from '$lib/components/IconSprite.svelte';
  import Toast from '$lib/components/Toast.svelte';
  import Portal from './routes/Portal.svelte';
  import Admin from './routes/Admin.svelte';
  import Donate from './routes/Donate.svelte';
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
{:else if route === 'donate'}
  <Donate />
{:else}
  <Portal />
{/if}

<Toast />
