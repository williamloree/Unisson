<script lang="ts">
  import Icon from "../lib/Icon.svelte";
  import { store } from "../lib/store.svelte";
</script>

<div class="toasts" role="status" aria-live="polite">
  {#each store.toasts as toast (toast.id)}
    <div class="toast {toast.level}">
      {#if toast.level !== "info"}<Icon name="alert" size={16} />{/if}
      <span>{toast.message}</span>
      <button class="icon-btn" onclick={() => store.dismiss(toast.id)} aria-label="Masquer">
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 60;
    max-width: min(380px, calc(100vw - 32px));
  }
  .toast {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 8px 10px 14px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    animation: slide 160ms ease-out;
  }
  .toast span {
    flex: 1;
  }
  .warning {
    border-left-color: var(--warn);
    color: var(--text);
  }
  .warning :global(svg) {
    color: var(--warn);
  }
  .error {
    border-left-color: var(--danger);
  }
  .error :global(svg) {
    color: var(--danger);
  }
  @keyframes slide {
    from {
      transform: translateX(12px);
      opacity: 0;
    }
  }
</style>
