<script lang="ts">
  import { untrack } from "svelte";
  import { api, type ServerEntry } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Modal from "./Modal.svelte";

  let { server }: { server: ServerEntry | null } = $props();

  // Valeurs initiales du formulaire : le dialogue est recréé à chaque ouverture.
  const initial = untrack(() => server);
  let label = $state(initial?.label ?? "");
  let address = $state(initial?.address ?? "");
  let username = $state(initial?.username ?? "");
  let error = $state<string | null>(null);
  let confirmDelete = $state(false);

  const close = () => (store.dialog = { kind: "none" });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    try {
      store.settings = await api.saveServer({ id: server?.id, label, address, username });
      const saved = server
        ? store.settings.servers.find((s) => s.id === server.id)
        : store.settings.servers[store.settings.servers.length - 1];
      close();
      if (!server && saved) store.connect(saved);
    } catch (err) {
      error = String(err);
    }
  }

  async function remove() {
    if (!server) return;
    store.settings = await api.deleteServer(server.id);
    if (store.selected === server.id) store.selected = store.settings.servers[0]?.id ?? null;
    close();
  }

  async function forget() {
    if (!server) return;
    store.settings = await api.forgetLogin(server.id);
    store.toast("info", "Session oubliée : le mot de passe sera demandé à la prochaine connexion");
  }
</script>

<Modal title={server ? "Modifier le serveur" : "Ajouter un serveur"} onclose={close}>
  <form id="server-form" onsubmit={submit}>
    <label>
      Adresse
      <input bind:value={address} placeholder="vocal.exemple.fr ou 192.168.1.10:9987" required autocomplete="off" spellcheck="false" />
      <small>Le port 9987 est utilisé s'il n'est pas précisé.</small>
    </label>
    <label>
      Nom d'utilisateur
      <input bind:value={username} required minlength="2" maxlength="32" autocomplete="username" spellcheck="false" />
    </label>
    <label>
      Libellé <span class="optional">(facultatif)</span>
      <input bind:value={label} placeholder="Ma guilde" maxlength="40" />
    </label>
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    {#if server?.fingerprint}
      <p class="fp"><small>Certificat approuvé : <code>{server.fingerprint}</code></small></p>
    {/if}
  </form>
  {#snippet footer()}
    {#if server}
      {#if confirmDelete}
        <button class="btn danger" onclick={remove}>Confirmer la suppression</button>
      {:else}
        <button class="btn ghost danger-text" onclick={() => (confirmDelete = true)}>Supprimer</button>
      {/if}
      {#if server.remembered}
        <button class="btn ghost" onclick={forget}>Oublier la session</button>
      {/if}
      <span class="grow"></span>
    {/if}
    <button class="btn ghost" onclick={close}>Annuler</button>
    <button class="btn primary" type="submit" form="server-form">{server ? "Enregistrer" : "Ajouter et se connecter"}</button>
  {/snippet}
</Modal>

<style>
  .grow {
    flex: 1;
  }
  .optional {
    color: var(--text-faint);
    font-weight: 400;
  }
  .fp code {
    word-break: break-all;
    font-size: 0.75rem;
  }
</style>
