<script lang="ts">
  import { hue, initials } from "../lib/store.svelte";

  let {
    name,
    size = 32,
    speaking = false,
  }: { name: string; size?: number; speaking?: boolean } = $props();
</script>

<span
  class="avatar"
  class:speaking
  style:--h={hue(name)}
  style:width="{size}px"
  style:height="{size}px"
  style:font-size="{Math.round(size * 0.38)}px"
  aria-hidden="true"
>
  {initials(name)}
</span>

<style>
  .avatar {
    flex: none;
    display: inline-grid;
    place-items: center;
    border-radius: 50%;
    font-weight: 700;
    letter-spacing: 0.02em;
    color: hsl(var(--h) 70% var(--avatar-fg-l));
    background: hsl(var(--h) 45% var(--avatar-bg-l));
    box-shadow: 0 0 0 2px transparent;
    transition: box-shadow 120ms ease-out;
  }
  .speaking {
    box-shadow:
      0 0 0 2px var(--bg-1),
      0 0 0 4px var(--speaking);
  }
</style>
