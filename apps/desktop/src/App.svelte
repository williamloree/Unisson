<script lang="ts">
  import { store } from "./lib/store.svelte";
  import LoginDialog from "./components/LoginDialog.svelte";
  import ServerDialog from "./components/ServerDialog.svelte";
  import ServerRail from "./components/ServerRail.svelte";
  import SettingsDialog from "./components/SettingsDialog.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import Stage from "./components/Stage.svelte";
  import Toasts from "./components/Toasts.svelte";
  import TrustDialog from "./components/TrustDialog.svelte";
  import UpdateBanner from "./components/UpdateBanner.svelte";
  import UserPopover from "./components/UserPopover.svelte";

  const dialog = $derived(store.dialog);
</script>

<div class="layout">
  <ServerRail />
  <Sidebar />
  <Stage />
</div>

{#if store.popover}
  {#key store.popover.session}
    <UserPopover session={store.popover.session} anchor={store.popover.anchor} />
  {/key}
{/if}

{#if dialog.kind === "server"}
  <ServerDialog server={dialog.server} />
{:else if dialog.kind === "login"}
  {#key dialog}
    <LoginDialog server={dialog.server} error={dialog.error} request={dialog.request} />
  {/key}
{:else if dialog.kind === "trust"}
  <TrustDialog
    server={dialog.server}
    fingerprint={dialog.fingerprint}
    expected={dialog.expected}
    request={dialog.request}
  />
{:else if dialog.kind === "settings"}
  <SettingsDialog tab={dialog.tab} />
{/if}

<UpdateBanner />
<Toasts />

<style>
  .layout {
    height: 100vh;
    display: grid;
    grid-template-columns: 68px 280px 1fr;
    /* La ligne garde la hauteur de la fenêtre : chaque zone défile elle-même. */
    grid-template-rows: minmax(0, 1fr);
  }
  /* Fenêtre réduite (à côté d'un jeu) : l'arbre des salons suffit. */
  @media (max-width: 760px) {
    .layout {
      grid-template-columns: 60px 1fr;
    }
    .layout :global(.stage) {
      display: none;
    }
  }
</style>
