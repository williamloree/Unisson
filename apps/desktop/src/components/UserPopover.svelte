<script lang="ts">
  import { api, ROLE_LABEL } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { store } from "../lib/store.svelte";
  import Avatar from "./Avatar.svelte";

  let { session, anchor }: { session: number; anchor: DOMRect } = $props();

  const user = $derived(store.snapshot.users.find((u) => u.session === session) ?? null);
  const isMe = $derived(session === store.snapshot.me);
  const canKick = $derived(store.snapshot.role === "admin" && user?.role !== "admin" && !isMe);

  let volume = $state(1);
  let muted = $state(false);
  let kicking = $state(false);
  let reason = $state("");
  let panel = $state<HTMLDivElement>();

  $effect(() => {
    if (user && !isMe) {
      api.getUserAudio(user.username).then((a) => {
        volume = a.volume;
        muted = a.muted;
      });
    }
  });

  // Se ferme si la personne part, au clic extérieur ou avec Échap.
  $effect(() => {
    if (!user) store.popover = null;
  });
  $effect(() => {
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !panel?.contains(e.target as Node)) {
        store.popover = null;
      }
    };
    setTimeout(() => {
      window.addEventListener("mousedown", close);
      window.addEventListener("keydown", close);
    });
    panel?.querySelector<HTMLElement>("input, button")?.focus();
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
    };
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  function save() {
    if (!user) return;
    const name = user.username;
    clearTimeout(timer);
    timer = setTimeout(() => api.setUserAudio(name, volume, muted), 120);
  }

  async function kick() {
    if (!user) return;
    await store.run(() => api.kick(user.session, reason || null));
    store.popover = null;
  }

  // Position : à droite de l'élément, ou à gauche s'il n'y a pas la place.
  const WIDTH = 260;
  const left = $derived(
    anchor.right + 8 + WIDTH < window.innerWidth ? anchor.right + 8 : Math.max(8, anchor.left - WIDTH - 8),
  );
  const top = $derived(Math.min(anchor.top, window.innerHeight - 260));
</script>

{#if user}
  <div class="popover" bind:this={panel} style:left="{left}px" style:top="{Math.max(8, top)}px" role="dialog" aria-label="Options pour {user.username}">
    <div class="head">
      <Avatar name={user.username} size={40} speaking={store.speaking.has(user.session)} />
      <div>
        <strong>{user.username}</strong>
        <span>{ROLE_LABEL[user.role]}{isMe ? " · vous" : ""}</span>
      </div>
    </div>
    {#if !isMe}
      <label>
        Volume : {Math.round(volume * 100)} %
        <input type="range" min="0" max="2" step="0.05" bind:value={volume} oninput={save} />
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={muted} onchange={save} />
        Couper pour moi
      </label>
      <p class="note">Réglages locaux, mémorisés pour cette personne.</p>
    {/if}
    {#if canKick}
      {#if kicking}
        <input placeholder="Raison (facultatif)" bind:value={reason} maxlength="200" />
        <div class="actions">
          <button class="btn ghost" onclick={() => (kicking = false)}>Annuler</button>
          <button class="btn danger" onclick={kick}>Expulser</button>
        </div>
      {:else}
        <button class="btn ghost danger-text full" onclick={() => (kicking = true)}>
          <Icon name="door" size={16} /> Expulser du serveur
        </button>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .popover {
    position: fixed;
    width: 260px;
    z-index: 40;
    padding: 14px;
    background: var(--bg-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    display: flex;
    flex-direction: column;
    gap: 10px;
    animation: pop 110ms ease-out;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .head div {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .head span {
    font-size: 0.8rem;
    color: var(--text-dim);
  }
  label {
    margin: 0;
  }
  .note {
    margin: 0;
    font-size: 0.75rem;
    color: var(--text-faint);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .full {
    width: 100%;
    justify-content: center;
  }
  @keyframes pop {
    from {
      transform: scale(0.97);
      opacity: 0;
    }
  }
</style>
