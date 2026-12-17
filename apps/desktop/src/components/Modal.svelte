<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "../lib/Icon.svelte";

  let {
    title,
    onclose,
    width = 440,
    children,
    footer,
  }: {
    title: string;
    onclose: () => void;
    width?: number;
    children: Snippet;
    footer?: Snippet;
  } = $props();

  let panel: HTMLDivElement;
  const previous = document.activeElement as HTMLElement | null;

  $effect(() => {
    const first = panel.querySelector<HTMLElement>(
      "[autofocus], input:not([disabled]), select, button:not(.close)",
    );
    first?.focus();
    return () => previous?.focus?.();
  });

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onclose();
    }
    // Garde le focus dans la boîte de dialogue.
    if (e.key === "Tab") {
      const items = [
        ...panel.querySelectorAll<HTMLElement>(
          "button, input, select, textarea, [tabindex]:not([tabindex='-1'])",
        ),
      ].filter((el) => !el.hasAttribute("disabled"));
      if (items.length === 0) return;
      const [first, last] = [items[0], items[items.length - 1]];
      if (e.shiftKey && document.activeElement === first) {
        last.focus();
        e.preventDefault();
      } else if (!e.shiftKey && document.activeElement === last) {
        first.focus();
        e.preventDefault();
      }
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onmousedown={(e) => e.target === e.currentTarget && onclose()} onkeydown={keydown}>
  <div
    class="panel"
    role="dialog"
    aria-modal="true"
    aria-labelledby="modal-title"
    style:max-width="{width}px"
    bind:this={panel}
  >
    <header>
      <h2 id="modal-title">{title}</h2>
      <button class="icon-btn close" onclick={onclose} aria-label="Fermer">
        <Icon name="x" />
      </button>
    </header>
    <div class="body">{@render children()}</div>
    {#if footer}
      <footer>{@render footer()}</footer>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: var(--overlay);
    display: grid;
    place-items: center;
    padding: 16px;
    z-index: 50;
    animation: fade 120ms ease-out;
  }
  .panel {
    width: 100%;
    max-height: calc(100vh - 32px);
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    animation: rise 140ms ease-out;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 16px 8px 20px;
  }
  h2 {
    font-size: 1.1rem;
    margin: 0;
  }
  .body {
    padding: 8px 20px 16px;
    overflow: auto;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 20px 16px;
    border-top: 1px solid var(--border);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes rise {
    from {
      transform: translateY(6px);
      opacity: 0;
    }
  }
</style>
