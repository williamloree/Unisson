<script lang="ts">
  import { api, atLeast, ROLE_LABEL, type UserInfo } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { keyLabel, store } from "../lib/store.svelte";
  import Avatar from "./Avatar.svelte";
  import ChatView from "./ChatView.svelte";

  const snap = $derived(store.snapshot);
  const channel = $derived(snap.channels.find((c) => c.id === store.me?.channel) ?? null);
  const textChannel = $derived(snap.channels.find((c) => c.id === store.textChannel) ?? null);
  const members = $derived(channel ? snap.users.filter((u) => u.channel === channel.id) : []);
  const servers = $derived(store.settings?.servers ?? []);
  const audio = $derived(store.settings?.audio);

  function openUser(e: MouseEvent, user: UserInfo) {
    store.popover = {
      session: user.session,
      anchor: (e.currentTarget as HTMLElement).getBoundingClientRect(),
    };
  }
</script>

<main class="stage">
  {#if snap.status === "connected" && textChannel}
    {#key textChannel.id}
      <ChatView channel={textChannel} />
    {/key}
  {:else if snap.status === "connected" && channel}
    <header class="bar">
      <Icon name="volume" />
      <h1>{channel.name}</h1>
      <span class="dim">{members.length} {members.length > 1 ? "participants" : "participant"}</span>
      <span class="spacer"></span>
      <button class="btn ghost" onclick={() => store.run(api.leaveChannel)}>
        <Icon name="door" size={16} /> Quitter
      </button>
    </header>
    <section class="grid" aria-label="Participants">
      {#each members as user (user.session)}
        {@const speaking = store.speaking.has(user.session)}
        <button class="tile" class:speaking onclick={(e) => openUser(e, user)} aria-label="{user.username}{speaking ? ', parle' : ''}">
          <Avatar name={user.username} size={72} {speaking} />
          <span class="tile-name">
            {user.username}
            {#if user.session === snap.me}<span class="you">(vous)</span>{/if}
          </span>
          <span class="tile-meta">
            {#if user.role !== "member"}<span class="role {user.role}">{ROLE_LABEL[user.role]}</span>{/if}
            {#if user.self_deafened}
              <Icon name="headphonesOff" size={16} label="Casque coupé" />
            {:else if user.self_muted}
              <Icon name="micOff" size={16} label="Micro coupé" />
            {/if}
          </span>
        </button>
      {/each}
    </section>
    <footer class="hint">
      {#if !snap.can_speak}
        <Icon name="lock" size={16} /> Vous pouvez écouter mais pas parler dans ce salon.
      {:else if snap.muted}
        <Icon name="micOff" size={16} /> Votre micro est coupé.
      {:else if audio?.mode === "push_to_talk"}
        <Icon name="key" size={16} /> Maintenez <kbd>{keyLabel(audio.ptt_key)}</kbd> pour parler.
        {#if !snap.ptt_available}<span class="warn">Lecture du clavier indisponible sur ce système.</span>{/if}
      {:else}
        <Icon name="wave" size={16} /> Activation vocale : parlez, Unisson s'occupe du reste.
      {/if}
    </footer>
  {:else if snap.status === "connected"}
    <div class="center">
      <h1>{snap.server_name}</h1>
      {#if snap.motd}<p class="motd">{snap.motd}</p>{/if}
      <p class="dim">Rejoignez un salon vocal pour parler, ou ouvrez un salon textuel pour discuter.</p>
      <div class="cards">
        {#each snap.channels as c (c.id)}
          {@const count = snap.users.filter((u) => u.channel === c.id).length}
          {@const locked = !atLeast(snap.role, c.join_role)}
          {@const text = c.kind === "text"}
          <button
            class="card"
            disabled={locked}
            onclick={() => (text ? store.openText(c.id) : store.run(() => api.joinChannel(c.id)))}
          >
            <Icon name={locked ? "lock" : text ? "hash" : "volume"} />
            <strong>{c.name}</strong>
            <span class="dim">{text ? "salon textuel" : count === 0 ? "vide" : `${count} en ligne`}</span>
          </button>
        {/each}
      </div>
    </div>
  {:else if snap.status === "connecting" || snap.status === "reconnecting"}
    <div class="center">
      <div class="spinner" aria-hidden="true"></div>
      <p>{snap.status === "connecting" ? "Connexion au serveur…" : snap.error}</p>
      {#if snap.status === "reconnecting"}
        <button class="btn ghost" onclick={() => api.disconnect()}>Annuler</button>
      {/if}
    </div>
  {:else}
    <div class="center">
      <svg viewBox="0 0 512 512" width="72" height="72" aria-hidden="true">
        <path d="M176 150 V268 A80 80 0 0 0 336 268 V150" fill="none" stroke="var(--accent)" stroke-width="44" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      <h1>Bienvenue sur Unisson</h1>
      {#if snap.error}
        <p class="error" role="alert"><Icon name="alert" size={16} /> {snap.error}</p>
      {/if}
      {#if servers.length === 0}
        <p class="dim">Ajoutez le serveur de votre équipe ou de votre communauté pour commencer.</p>
        <button class="btn primary" onclick={() => (store.dialog = { kind: "server", server: null })}>
          <Icon name="plus" size={16} /> Ajouter un serveur
        </button>
      {:else}
        <div class="cards">
          {#each servers as s (s.id)}
            <div class="card server-card">
              <Icon name="server" />
              <strong>{s.label}</strong>
              <span class="dim">{s.username}@{s.address}</span>
              <div class="row">
                <button class="btn primary" onclick={() => store.connect(s)}>Se connecter</button>
                <button class="icon-btn" title="Modifier" aria-label="Modifier {s.label}" onclick={() => (store.dialog = { kind: "server", server: s })}>
                  <Icon name="edit" size={16} />
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</main>

<style>
  .stage {
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--bg-2);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 16px;
    min-height: 56px;
    border-bottom: 1px solid var(--border);
    color: var(--text-dim);
  }
  .bar h1 {
    font-size: 1.05rem;
    margin: 0;
    color: var(--text);
  }
  .spacer {
    flex: 1;
  }
  .dim {
    color: var(--text-dim);
    font-size: 0.85rem;
  }
  .grid {
    flex: 1;
    overflow-y: auto;
    padding: 24px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 16px;
    align-content: start;
  }
  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 20px 12px 16px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    transition: border-color 120ms;
  }
  .tile:hover {
    border-color: var(--border-strong);
  }
  .tile.speaking {
    border-color: var(--speaking);
  }
  .tile-name {
    font-weight: 600;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .you {
    color: var(--text-faint);
    font-weight: 400;
  }
  .tile-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 20px;
    color: var(--danger);
  }
  .role {
    font-size: 0.7rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--hover);
    color: var(--text-dim);
  }
  .role.admin {
    color: var(--accent-2);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
    color: var(--text-dim);
    font-size: 0.88rem;
  }
  .warn {
    color: var(--warn);
  }
  kbd {
    font-family: inherit;
    font-weight: 700;
    padding: 1px 7px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-3);
    color: var(--text);
  }
  .center {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 32px 24px;
    text-align: center;
  }
  .center h1 {
    margin: 4px 0 0;
    font-size: 1.5rem;
  }
  .motd {
    max-width: 520px;
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  .error {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--danger);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 12px;
    width: min(720px, 100%);
    margin-top: 8px;
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 14px 16px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    text-align: left;
    color: var(--text-dim);
  }
  .card strong {
    color: var(--text);
  }
  button.card:hover:not(:disabled) {
    border-color: var(--accent);
  }
  button.card:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  .server-card .row {
    display: flex;
    gap: 6px;
    margin-top: 6px;
    align-items: center;
  }
  .spinner {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: 3px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
</style>
