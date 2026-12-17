<script lang="ts">
  import { untrack } from "svelte";
  import type { ConnectRequest, ServerEntry } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Modal from "./Modal.svelte";

  let {
    server,
    error,
    request,
  }: { server: ServerEntry; error: string | null; request: ConnectRequest } = $props();

  // Valeurs initiales du formulaire : le dialogue est recréé à chaque ouverture.
  const initial = untrack(() => request);
  let password = $state("");
  let serverPassword = $state(initial.server_password ?? "");
  let remember = $state(initial.remember ?? true);
  let showRegistration = $state(Boolean(initial.server_password));
  let busy = $state(false);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    await store.connect(server, {
      ...request,
      password,
      server_password: serverPassword || null,
      remember,
    });
    busy = false;
  }
</script>

<Modal title="Connexion à {server.label}" onclose={() => (store.dialog = { kind: "none" })} width={400}>
  <form id="login-form" onsubmit={submit}>
    <p class="who">{server.username} · <span>{server.address}</span></p>
    <label>
      Mot de passe
      <!-- svelte-ignore a11y_autofocus -->
      <input type="password" bind:value={password} required autofocus autocomplete="current-password" />
      <small>Première connexion ? Choisissez un mot de passe (8 caractères minimum) : votre compte sera créé si le serveur l'autorise.</small>
    </label>
    {#if showRegistration}
      <label>
        Mot de passe d'inscription du serveur
        <input type="password" bind:value={serverPassword} autocomplete="off" />
      </label>
    {:else}
      <button type="button" class="link" onclick={() => (showRegistration = true)}>
        Le serveur demande un mot de passe d'inscription ?
      </button>
    {/if}
    <label class="check">
      <input type="checkbox" bind:checked={remember} />
      Rester connecté sur cet appareil
    </label>
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  </form>
  {#snippet footer()}
    <button class="btn ghost" onclick={() => (store.dialog = { kind: "none" })}>Annuler</button>
    <button class="btn primary" type="submit" form="login-form" disabled={busy}>
      {busy ? "Connexion…" : "Se connecter"}
    </button>
  {/snippet}
</Modal>

<style>
  .who {
    margin: 0 0 12px;
    font-weight: 600;
  }
  .who span {
    color: var(--text-dim);
    font-weight: 400;
  }
  .link {
    color: var(--accent);
    font-size: 0.85rem;
    padding: 0;
    margin-bottom: 12px;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
</style>
