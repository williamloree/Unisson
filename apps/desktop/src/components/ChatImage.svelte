<script lang="ts">
  import type { Attachment } from "../lib/api";
  import { store } from "../lib/store.svelte";

  let {
    attachment,
    onopen,
    onload,
  }: { attachment: Attachment; onopen: (url: string) => void; onload?: () => void } = $props();

  // Téléchargée une seule fois puis gardée en mémoire (URL blob).
  const url = $derived(store.mediaUrl(attachment));
</script>

{#await url}
  <div class="placeholder" aria-label="Chargement de {attachment.filename}"></div>
{:then src}
  <button class="thumb" onclick={() => onopen(src)} title={attachment.filename}>
    <img {src} alt={attachment.filename} {onload} />
  </button>
{:catch}
  <div class="placeholder failed">Image indisponible</div>
{/await}

<style>
  .thumb {
    display: block;
    max-width: min(360px, 100%);
    border-radius: var(--radius);
    overflow: hidden;
    border: 1px solid var(--border);
  }
  img {
    display: block;
    max-width: 100%;
    max-height: 280px;
    object-fit: contain;
    background: var(--bg-0);
  }
  .placeholder {
    width: 240px;
    height: 140px;
    border-radius: var(--radius);
    background: var(--hover);
    display: grid;
    place-items: center;
    font-size: 0.8rem;
    color: var(--text-faint);
  }
</style>
