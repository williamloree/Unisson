<script lang="ts">
  import type { ConnectRequest, ServerEntry } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { store } from "../lib/store.svelte";
  import Modal from "./Modal.svelte";

  let {
    server,
    fingerprint,
    expected,
    request,
  }: {
    server: ServerEntry;
    fingerprint: string;
    expected: string | null;
    request: ConnectRequest;
  } = $props();

  const mismatch = $derived(expected !== null);
  let understood = $state(false);

  function accept() {
    store.connect(server, { ...request, trust: fingerprint });
  }
</script>

<Modal
  title={mismatch ? "Le certificat du serveur a changé" : "Nouveau serveur"}
  onclose={() => (store.dialog = { kind: "none" })}
  width={480}
>
  {#if mismatch}
    <p class="warning"><Icon name="alert" /> Le certificat présenté par <strong>{server.address}</strong> ne correspond pas à celui enregistré.</p>
    <p>
      Cela arrive si l'administrateur a réinstallé le serveur. Cela peut aussi signifier qu'un tiers
      intercepte la connexion. Vérifiez auprès de l'administrateur avant de continuer.
    </p>
    <dl>
      <dt>Attendu</dt>
      <dd><code>{expected}</code></dd>
      <dt>Reçu</dt>
      <dd><code>{fingerprint}</code></dd>
    </dl>
    <label class="check">
      <input type="checkbox" bind:checked={understood} />
      J'ai vérifié la nouvelle empreinte avec l'administrateur
    </label>
  {:else}
    <p>
      C'est votre première connexion à <strong>{server.address}</strong>. Pour garantir que vous parlez
      au bon serveur, comparez cette empreinte avec celle affichée par
      <code>unisson-server fingerprint</code> chez l'administrateur.
    </p>
    <dl>
      <dt>Empreinte SHA-256</dt>
      <dd><code>{fingerprint}</code></dd>
    </dl>
    <p class="dim">Elle sera mémorisée : vous serez averti si elle change.</p>
  {/if}
  {#snippet footer()}
    <button class="btn ghost" onclick={() => (store.dialog = { kind: "none" })}>Annuler</button>
    <button
      class="btn {mismatch ? 'danger' : 'primary'}"
      disabled={mismatch && !understood}
      onclick={accept}
    >
      {mismatch ? "Faire confiance au nouveau certificat" : "Faire confiance et se connecter"}
    </button>
  {/snippet}
</Modal>

<style>
  .warning {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    color: var(--danger);
  }
  dl {
    margin: 12px 0;
  }
  dt {
    font-size: 0.75rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-faint);
    margin-top: 8px;
  }
  dd {
    margin: 4px 0 0;
  }
  code {
    display: block;
    word-break: break-all;
    font-size: 0.8rem;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-0);
    border: 1px solid var(--border);
  }
  p code {
    display: inline;
    padding: 1px 5px;
  }
  .dim {
    color: var(--text-dim);
    font-size: 0.85rem;
  }
</style>
