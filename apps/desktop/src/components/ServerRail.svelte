<script lang="ts">
  import Icon from "../lib/Icon.svelte";
  import { hue, initials, store } from "../lib/store.svelte";
</script>

<nav class="rail" aria-label="Serveurs">
  <div class="brand" aria-hidden="true">
    <svg viewBox="0 0 512 512" width="30" height="30">
      <path
        d="M176 150 V268 A80 80 0 0 0 336 268 V150"
        fill="none"
        stroke="var(--accent)"
        stroke-width="52"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  </div>
  <ul>
    {#each store.settings?.servers ?? [] as server (server.id)}
      {@const active = store.snapshot.server_id === server.id}
      {@const selected = store.selectedServer?.id === server.id}
      <li>
        <button
          class="server"
          class:selected
          class:active
          style:--h={hue(server.label)}
          title="{server.label} — {server.username}@{server.address}"
          aria-label="{server.label}{active ? ' (connecté)' : ''}"
          aria-current={selected ? "true" : undefined}
          onclick={() => {
            store.selected = server.id;
            if (!active && store.snapshot.status !== "connecting") store.connect(server);
          }}
        >
          {initials(server.label)}
          {#if active}<span class="dot {store.snapshot.status}"></span>{/if}
        </button>
      </li>
    {/each}
    <li>
      <button
        class="server add"
        title="Ajouter un serveur"
        aria-label="Ajouter un serveur"
        onclick={() => (store.dialog = { kind: "server", server: null })}
      >
        <Icon name="plus" />
      </button>
    </li>
  </ul>
</nav>

<style>
  .rail {
    background: var(--bg-0);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 12px 0;
    gap: 8px;
    overflow-y: auto;
  }
  .brand {
    height: 40px;
    display: grid;
    place-items: center;
    margin-bottom: 4px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: center;
  }
  .server {
    position: relative;
    width: 44px;
    height: 44px;
    border-radius: 14px;
    display: grid;
    place-items: center;
    font-weight: 700;
    font-size: 0.85rem;
    color: hsl(var(--h, 200) 70% var(--avatar-fg-l));
    background: hsl(var(--h, 200) 40% var(--avatar-bg-l));
    border: 2px solid transparent;
    transition:
      border-radius 140ms ease-out,
      border-color 140ms;
  }
  .server:hover,
  .server.selected {
    border-radius: 12px;
    border-color: var(--accent);
  }
  .add {
    background: var(--bg-2);
    color: var(--accent);
    border: 1px dashed var(--border-strong);
  }
  .dot {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--bg-0);
    background: var(--accent);
  }
  .dot.connecting,
  .dot.reconnecting {
    background: var(--warn);
  }
</style>
