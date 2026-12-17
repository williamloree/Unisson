<script lang="ts">
  import { api, atLeast, type ChannelInfo, type ChannelKind, type UserInfo } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { store } from "../lib/store.svelte";
  import Avatar from "./Avatar.svelte";
  import UserPanel from "./UserPanel.svelte";

  let creating = $state<ChannelKind | null>(null);
  let newName = $state("");
  let confirmDelete = $state<number | null>(null);

  const snap = $derived(store.snapshot);
  const isAdmin = $derived(snap.role === "admin");
  const myChannel = $derived(store.me?.channel ?? null);
  const lobby = $derived(snap.users.filter((u) => u.channel === null));
  const textChannels = $derived(snap.channels.filter((c) => c.kind === "text"));
  const voiceChannels = $derived(snap.channels.filter((c) => c.kind !== "text"));

  function usersIn(channel: ChannelInfo): UserInfo[] {
    return snap.users.filter((u) => u.channel === channel.id);
  }

  function openUser(e: MouseEvent, user: UserInfo) {
    store.popover = {
      session: user.session,
      anchor: (e.currentTarget as HTMLElement).getBoundingClientRect(),
    };
  }

  async function create() {
    const name = newName.trim();
    if (!name || !creating) return;
    const kind = creating;
    await store.run(() => api.createChannel(name, kind));
    newName = "";
    creating = null;
  }

  const status = $derived(
    {
      connected: store.activity?.rtt_ms != null ? `${store.activity.rtt_ms} ms` : "Connecté",
      connecting: "Connexion…",
      reconnecting: `Reconnexion (essai ${snap.attempt})…`,
      disconnected: "Hors ligne",
    }[snap.status],
  );
</script>

<aside class="sidebar">
  <header>
    <div class="title">
      <strong>{snap.server_name ?? store.selectedServer?.label ?? "Unisson"}</strong>
      <span class="state {snap.status}">
        <span class="led"></span>{status}
      </span>
    </div>
    {#if snap.status !== "disconnected"}
      <button class="icon-btn" title="Se déconnecter" aria-label="Se déconnecter" onclick={() => api.disconnect()}>
        <Icon name="logout" />
      </button>
    {/if}
  </header>

  <div class="tree">
    {#if snap.status === "connected"}
      {@render sectionHeader("Salons textuels", "text")}
      <ul class="channels">
        {#each textChannels as channel (channel.id)}
          {@const locked = !atLeast(snap.role, channel.join_role)}
          {@const current = channel.id === store.textChannel}
          <li>
            <div class="channel-row" class:current>
              <button
                class="channel"
                class:unread={store.unread[channel.id]}
                disabled={locked}
                aria-current={current ? "page" : undefined}
                title={locked ? "Accès réservé" : "Ouvrir"}
                onclick={() => store.openText(channel.id)}
              >
                <Icon name={locked ? "lock" : "hash"} size={16} />
                <span class="name">{channel.name}</span>
                {#if store.unread[channel.id]}<span class="dot" aria-label="Nouveaux messages"></span>{/if}
              </button>
              {@render deleteButton(channel)}
            </div>
          </li>
        {/each}
      </ul>

      {@render sectionHeader("Salons vocaux", "voice")}
      <ul class="channels">
        {#each voiceChannels as channel (channel.id)}
          {@const members = usersIn(channel)}
          {@const locked = !atLeast(snap.role, channel.join_role)}
          {@const current = channel.id === myChannel}
          <li>
            <div class="channel-row" class:current>
              <button
                class="channel"
                disabled={locked}
                aria-current={current ? "true" : undefined}
                title={locked ? "Accès réservé" : current ? "Vous êtes dans ce salon" : "Rejoindre"}
                onclick={() => {
                  store.textChannel = null;
                  if (!current) store.run(() => api.joinChannel(channel.id));
                }}
              >
                <Icon name={locked ? "lock" : "volume"} size={16} />
                <span class="name">{channel.name}</span>
                {#if members.length}<span class="count">{members.length}</span>{/if}
              </button>
              {@render deleteButton(channel)}
            </div>
            {#if members.length}
              <ul class="members">
                {#each members as user (user.session)}
                  {@render member(user)}
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>

      {#if lobby.length}
        <div class="section"><span>Dans le hall</span></div>
        <ul class="members lobby">
          {#each lobby as user (user.session)}
            {@render member(user)}
          {/each}
        </ul>
      {/if}
    {:else if snap.status === "disconnected"}
      <p class="hint">Choisissez un serveur à gauche ou ajoutez-en un avec <strong>+</strong>.</p>
    {:else}
      <div class="skeleton" aria-hidden="true">
        <span></span><span></span><span></span>
      </div>
    {/if}
  </div>

  <UserPanel />
</aside>

{#snippet sectionHeader(title: string, kind: ChannelKind)}
  <div class="section">
    <span>{title}</span>
    {#if isAdmin}
      <button
        class="icon-btn small"
        title="Créer un salon"
        aria-label="Créer un salon {kind === 'text' ? 'textuel' : 'vocal'}"
        onclick={() => (creating = creating === kind ? null : kind)}
      >
        <Icon name="plus" size={16} />
      </button>
    {/if}
  </div>
  {#if creating === kind}
    <form class="create" onsubmit={(e) => (e.preventDefault(), create())}>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        autofocus
        placeholder={kind === "text" ? "nom-du-salon" : "Nom du salon"}
        maxlength="48"
        bind:value={newName}
        onkeydown={(e) => e.key === "Escape" && (creating = null)}
        aria-label="Nom du nouveau salon"
      />
    </form>
  {/if}
{/snippet}

{#snippet deleteButton(channel: ChannelInfo)}
  {#if isAdmin}
    {#if confirmDelete === channel.id}
      <button class="danger-link" onclick={() => (store.run(() => api.deleteChannel(channel.id)), (confirmDelete = null))}>
        Supprimer ?
      </button>
    {:else}
      <button
        class="icon-btn small reveal"
        title="Supprimer le salon"
        aria-label="Supprimer le salon {channel.name}"
        onclick={() => {
          confirmDelete = channel.id;
          setTimeout(() => confirmDelete === channel.id && (confirmDelete = null), 3000);
        }}
      >
        <Icon name="trash" size={14} />
      </button>
    {/if}
  {/if}
{/snippet}

{#snippet member(user: UserInfo)}
  <li>
    <button class="member" onclick={(e) => openUser(e, user)} aria-label="{user.username}, options">
      <Avatar name={user.username} size={24} speaking={store.speaking.has(user.session)} />
      <span class="name" class:me={user.session === snap.me}>{user.username}</span>
      {#if user.role === "admin"}<span class="badge" title="Administrateur"><Icon name="shield" size={12} /></span>{/if}
      <span class="flags">
        {#if user.self_deafened}
          <Icon name="headphonesOff" size={14} label="Casque coupé" />
        {:else if user.self_muted}
          <Icon name="micOff" size={14} label="Micro coupé" />
        {/if}
      </span>
    </button>
  </li>
{/snippet}

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border-right: 1px solid var(--border);
    min-width: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 10px 12px 16px;
    border-bottom: 1px solid var(--border);
    min-height: 56px;
  }
  .title {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .title strong {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 0.78rem;
    color: var(--text-dim);
  }
  .led {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-faint);
  }
  .connected .led {
    background: var(--accent);
  }
  .connecting .led,
  .reconnecting .led {
    background: var(--warn);
  }
  .tree {
    flex: 1;
    overflow-y: auto;
    padding: 8px;
  }
  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 8px 4px;
    font-size: 0.72rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-faint);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .channel-row {
    display: flex;
    align-items: center;
    border-radius: var(--radius-sm);
  }
  .channel-row:hover .reveal,
  .reveal:focus-visible {
    opacity: 1;
  }
  .reveal {
    opacity: 0;
  }
  .channel {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
    text-align: left;
  }
  .channel:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  .current .channel {
    background: var(--selected);
    color: var(--text);
    font-weight: 600;
  }
  .channel:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  .name {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .count {
    font-size: 0.75rem;
    color: var(--text-faint);
  }
  .channel.unread {
    color: var(--text);
    font-weight: 600;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .members {
    padding: 2px 0 6px 18px;
  }
  .lobby {
    padding-left: 4px;
  }
  .member {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
    text-align: left;
  }
  .member:hover {
    background: var(--hover);
    color: var(--text);
  }
  .member .me {
    color: var(--text);
    font-weight: 600;
  }
  .badge {
    color: var(--accent-2);
    display: inline-flex;
  }
  .flags {
    display: inline-flex;
    color: var(--danger);
  }
  .create {
    padding: 4px 8px 8px;
  }
  .create input {
    width: 100%;
  }
  .danger-link {
    font-size: 0.75rem;
    color: var(--danger);
    padding: 4px 6px;
  }
  .hint {
    color: var(--text-dim);
    padding: 12px 8px;
    font-size: 0.9rem;
  }
  .skeleton {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 8px;
  }
  .skeleton span {
    height: 14px;
    border-radius: 6px;
    background: var(--hover);
    animation: pulse 1.2s ease-in-out infinite;
  }
  .skeleton span:nth-child(2) {
    width: 70%;
  }
  .skeleton span:nth-child(3) {
    width: 50%;
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
</style>
