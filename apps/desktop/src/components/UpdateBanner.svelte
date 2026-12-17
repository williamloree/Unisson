<script lang="ts">
  import Icon from "../lib/Icon.svelte";
  import { updates } from "../lib/updates.svelte";

  const busy = $derived(updates.phase === "downloading" || updates.phase === "installing");
  const percent = $derived(updates.progress === null ? null : Math.round(updates.progress * 100));
</script>

{#if updates.visible}
  <div class="banner" role="status">
    <Icon name="download" size={18} />
    <div class="text">
      {#if updates.phase === "installing"}
        <strong>Installation de la version {updates.version}…</strong>
        <span>Unisson va redémarrer.</span>
      {:else if updates.phase === "downloading"}
        <strong>Téléchargement de la version {updates.version}{percent !== null ? ` — ${percent} %` : "…"}</strong>
        <span class="bar"><span style:width="{percent ?? 30}%" class:indeterminate={percent === null}></span></span>
      {:else}
        <strong>Unisson {updates.version} est disponible</strong>
        <span>Vous utilisez la version {updates.current}.</span>
      {/if}
    </div>
    {#if !busy}
      {#if updates.notes}
        <details>
          <summary>Nouveautés</summary>
          <p>{updates.notes}</p>
        </details>
      {/if}
      <button class="btn ghost" onclick={() => updates.later()}>Plus tard</button>
      <button class="btn primary" onclick={() => updates.install()}>Mettre à jour</button>
    {/if}
  </div>
{/if}

<style>
  .banner {
    position: fixed;
    left: 50%;
    bottom: 16px;
    transform: translateX(-50%);
    z-index: 55;
    display: flex;
    align-items: center;
    gap: 12px;
    width: min(640px, calc(100vw - 32px));
    padding: 10px 12px 10px 16px;
    background: var(--bg-3);
    border: 1px solid var(--accent);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    color: var(--accent);
    animation: rise 160ms ease-out;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    color: var(--text);
  }
  .text span {
    font-size: 0.82rem;
    color: var(--text-dim);
  }
  .bar {
    display: block;
    height: 4px;
    margin-top: 4px;
    border-radius: 2px;
    background: var(--bg-0);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 120ms linear;
  }
  .bar .indeterminate {
    animation: slide 1.2s ease-in-out infinite;
  }
  details {
    position: relative;
    color: var(--text-dim);
    font-size: 0.85rem;
  }
  summary {
    cursor: pointer;
  }
  details p {
    position: absolute;
    bottom: calc(100% + 18px);
    right: 0;
    width: 320px;
    max-height: 240px;
    overflow: auto;
    margin: 0;
    padding: 12px;
    white-space: pre-wrap;
    background: var(--bg-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    color: var(--text);
  }
  @keyframes rise {
    from {
      transform: translate(-50%, 8px);
      opacity: 0;
    }
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(350%);
    }
  }
</style>
