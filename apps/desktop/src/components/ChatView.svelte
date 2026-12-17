<script lang="ts">
  import { tick } from "svelte";
  import { api, atLeast, type Attachment, type ChannelInfo, type ChatMessage } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { store } from "../lib/store.svelte";
  import Avatar from "./Avatar.svelte";
  import ChatImage from "./ChatImage.svelte";

  let { channel }: { channel: ChannelInfo } = $props();

  const snap = $derived(store.snapshot);
  const messages = $derived(store.messages[channel.id]);
  const canWrite = $derived(atLeast(snap.role, channel.speak_role));
  const isAdmin = $derived(snap.role === "admin");
  const myName = $derived(store.me?.username ?? "");

  let text = $state("");
  let pending = $state<{ key: number; name: string; attachment: Attachment | null }[]>([]);
  let dragging = $state(false);
  let lightbox = $state<string | null>(null);
  let list = $state<HTMLDivElement>();
  let input = $state<HTMLTextAreaElement>();
  let fileInput = $state<HTMLInputElement>();
  let nextKey = 0;

  // Reste en bas (nouveaux messages, images chargées) tant que l'on n'a pas remonté l'historique.
  let stick = true;
  function onScroll() {
    if (list) stick = list.scrollHeight - list.scrollTop - list.clientHeight < 80;
  }
  function keepBottom() {
    if (stick && list) list.scrollTop = list.scrollHeight;
  }
  $effect(() => {
    void messages?.length;
    tick().then(keepBottom);
  });
  $effect(() => {
    void channel.id;
    stick = true;
    input?.focus();
  });
  // La zone de saisie grandit avec son contenu (jusqu'à max-height).
  $effect(() => {
    void text;
    if (!input) return;
    input.style.height = "auto";
    input.style.height = `${input.scrollHeight}px`;
  });

  const uploading = $derived(pending.some((p) => p.attachment === null));
  const ready = $derived(pending.filter((p) => p.attachment).map((p) => p.attachment!.id));

  async function addFiles(files: Iterable<File>) {
    for (const file of files) {
      if (!file.type.startsWith("image/")) {
        store.toast("warning", `« ${file.name} » n'est pas une image`);
        continue;
      }
      if (pending.length >= 6) {
        store.toast("warning", "6 images maximum par message");
        break;
      }
      const key = nextKey++;
      pending.push({ key, name: file.name || "image", attachment: null });
      try {
        const attachment = await api.uploadImage(file);
        const item = pending.find((p) => p.key === key);
        if (item) item.attachment = attachment;
      } catch (e) {
        pending = pending.filter((p) => p.key !== key);
        store.toast("error", `Envoi de « ${file.name} » impossible : ${e}`);
      }
    }
  }

  async function send() {
    if (uploading || (!text.trim() && ready.length === 0)) return;
    const body = text;
    const attachments = ready;
    text = "";
    pending = [];
    stick = true;
    await store.run(() => api.sendMessage(channel.id, body, attachments));
    input?.focus();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  }

  function paste(e: ClipboardEvent) {
    const files = [...(e.clipboardData?.files ?? [])];
    if (files.length) {
      e.preventDefault();
      addFiles(files);
    }
  }

  function drop(e: DragEvent) {
    e.preventDefault();
    dragging = false;
    if (canWrite && e.dataTransfer) addFiles(e.dataTransfer.files);
  }

  // Regroupe les messages consécutifs d'une même personne (moins de 5 minutes d'écart).
  function grouped(m: ChatMessage, i: number): boolean {
    const prev = messages?.[i - 1];
    return !!prev && prev.author === m.author && m.created_at - prev.created_at < 300;
  }

  const timeFmt = new Intl.DateTimeFormat("fr-FR", { hour: "2-digit", minute: "2-digit" });
  const dayFmt = new Intl.DateTimeFormat("fr-FR", { weekday: "long", day: "numeric", month: "long" });
  function when(ts: number): string {
    const d = new Date(ts * 1000);
    const today = new Date().toDateString() === d.toDateString();
    return today ? `aujourd'hui à ${timeFmt.format(d)}` : `${dayFmt.format(d)} à ${timeFmt.format(d)}`;
  }
</script>

<section
  class="chat"
  class:dragging
  aria-label="Salon {channel.name}"
  ondragover={(e) => {
    e.preventDefault();
    if (canWrite) dragging = true;
  }}
  ondragleave={(e) => e.currentTarget === e.target && (dragging = false)}
  ondrop={drop}
>
  <header class="bar">
    <Icon name="hash" />
    <h1>{channel.name}</h1>
  </header>

  <div class="list" bind:this={list} role="log" aria-live="polite" onscroll={onScroll}>
    {#if messages === undefined}
      <p class="empty">Chargement…</p>
    {:else}
      {#if store.hasMore[channel.id]}
        <button class="btn ghost older" onclick={() => store.loadOlder(channel.id)}>Afficher les messages précédents</button>
      {:else}
        <div class="intro">
          <span class="intro-icon"><Icon name="hash" size={28} /></span>
          <h2>Bienvenue dans #{channel.name}</h2>
          <p>C'est le début de ce salon.</p>
        </div>
      {/if}
      {#each messages as m, i (m.id)}
        {@const compact = grouped(m, i)}
        <article class="msg" class:compact>
          {#if compact}
            <span class="gutter"></span>
          {:else}
            <Avatar name={m.author} size={36} />
          {/if}
          <div class="content">
            {#if !compact}
              <div class="meta">
                <strong>{m.author}</strong>
                <time datetime={new Date(m.created_at * 1000).toISOString()}>{when(m.created_at)}</time>
              </div>
            {/if}
            {#if m.text}<p class="text">{m.text}</p>{/if}
            {#if m.attachments?.length}
              <div class="images">
                {#each m.attachments as a (a.id)}
                  <ChatImage attachment={a} onopen={(url) => (lightbox = url)} onload={keepBottom} />
                {/each}
              </div>
            {/if}
          </div>
          {#if m.author === myName || isAdmin}
            <button
              class="icon-btn small delete"
              title="Supprimer le message"
              aria-label="Supprimer le message"
              onclick={() => store.run(() => api.deleteMessage(m.id))}
            >
              <Icon name="trash" size={14} />
            </button>
          {/if}
        </article>
      {/each}
    {/if}
  </div>

  {#if canWrite}
    <form class="composer" onsubmit={(e) => (e.preventDefault(), send())}>
      {#if pending.length}
        <ul class="pending">
          {#each pending as p (p.key)}
            <li class:busy={!p.attachment}>
              <Icon name="image" size={14} />
              <span>{p.name}</span>
              {#if p.attachment}
                <button type="button" class="icon-btn small" aria-label="Retirer {p.name}" onclick={() => (pending = pending.filter((x) => x.key !== p.key))}>
                  <Icon name="x" size={12} />
                </button>
              {:else}
                <span class="spin" aria-label="Envoi en cours"></span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      <div class="row">
        <button type="button" class="icon-btn" title="Joindre une image" aria-label="Joindre une image" onclick={() => fileInput?.click()}>
          <Icon name="image" />
        </button>
        <input
          bind:this={fileInput}
          type="file"
          accept="image/png,image/jpeg,image/gif,image/webp"
          multiple
          hidden
          onchange={(e) => {
            const target = e.currentTarget;
            addFiles([...(target.files ?? [])]);
            target.value = "";
          }}
        />
        <textarea
          bind:this={input}
          bind:value={text}
          rows="1"
          maxlength="4000"
          placeholder="Écrire dans #{channel.name}"
          aria-label="Message"
          onkeydown={keydown}
          onpaste={paste}
        ></textarea>
        <button class="icon-btn" type="submit" title="Envoyer" aria-label="Envoyer" disabled={uploading}>
          <Icon name="send" />
        </button>
      </div>
    </form>
  {:else}
    <p class="readonly"><Icon name="lock" size={16} /> Vous pouvez lire ce salon mais pas y écrire.</p>
  {/if}

  {#if dragging}
    <div class="dropzone" aria-hidden="true"><Icon name="image" size={32} /> Déposez vos images</div>
  {/if}
</section>

{#if lightbox}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="lightbox" onclick={() => (lightbox = null)} onkeydown={(e) => e.key === "Escape" && (lightbox = null)}>
    <img src={lightbox} alt="Agrandissement" />
  </div>
{/if}

<style>
  .chat {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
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
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 0 16px;
  }
  .older {
    display: block;
    margin: 4px auto 12px;
  }
  .intro {
    padding: 16px 20px 20px;
  }
  .intro-icon {
    display: inline-grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 50%;
    background: var(--bg-3);
    color: var(--text-dim);
  }
  .intro h2 {
    margin: 10px 0 2px;
    font-size: 1.3rem;
  }
  .intro p,
  .empty {
    margin: 0;
    color: var(--text-dim);
  }
  .empty {
    padding: 20px;
  }
  .msg {
    position: relative;
    display: flex;
    gap: 12px;
    padding: 6px 20px 2px;
    margin-top: 10px;
  }
  .msg.compact {
    margin-top: 0;
    padding-top: 1px;
  }
  .msg:hover {
    background: var(--hover);
  }
  .gutter {
    flex: none;
    width: 36px;
  }
  .content {
    min-width: 0;
    flex: 1;
  }
  .meta {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  time {
    font-size: 0.75rem;
    color: var(--text-faint);
  }
  .text {
    margin: 2px 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .images {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 6px 0 4px;
  }
  .delete {
    position: absolute;
    right: 16px;
    top: 4px;
    opacity: 0;
    background: var(--bg-3);
  }
  .msg:hover .delete,
  .delete:focus-visible {
    opacity: 1;
  }
  .composer {
    margin: 0 16px 16px;
    padding: 6px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  .composer:focus-within {
    border-color: var(--focus);
  }
  .row {
    display: flex;
    align-items: flex-end;
    gap: 4px;
  }
  textarea {
    flex: 1;
    min-width: 0;
    resize: none;
    max-height: 200px;
    min-height: 34px;
    padding: 7px 6px;
    font: inherit;
    color: var(--text);
    background: transparent;
    border: none;
    outline: none;
  }
  .pending {
    list-style: none;
    margin: 0 0 6px;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .pending li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 4px 4px 8px;
    font-size: 0.8rem;
    background: var(--bg-0);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .pending li.busy {
    color: var(--text-dim);
    padding-right: 8px;
  }
  .pending span {
    max-width: 180px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .spin {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
  }
  .readonly {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 14px 20px;
    border-top: 1px solid var(--border);
    color: var(--text-dim);
  }
  .dropzone {
    position: absolute;
    inset: 8px;
    display: grid;
    place-items: center;
    align-content: center;
    gap: 8px;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--bg-2) 85%, transparent);
    color: var(--accent);
    font-weight: 600;
    pointer-events: none;
  }
  .lightbox {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: grid;
    place-items: center;
    padding: 32px;
    background: var(--overlay);
    cursor: zoom-out;
  }
  .lightbox img {
    max-width: 100%;
    max-height: 100%;
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
</style>
