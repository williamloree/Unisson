<script lang="ts">
  import { api } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { keyLabel, store } from "../lib/store.svelte";
  import Avatar from "./Avatar.svelte";

  const snap = $derived(store.snapshot);
  const audio = $derived(store.settings?.audio);
  const name = $derived(store.me?.username ?? store.selectedServer?.username ?? "—");
  const transmitting = $derived(store.activity?.transmitting ?? false);

  const subtitle = $derived.by(() => {
    if (snap.status !== "connected") return "Hors ligne";
    if (snap.deafened) return "Casque coupé";
    if (snap.muted) return "Micro coupé";
    if (store.me?.channel == null) return "Rejoignez un salon";
    if (!snap.can_speak) return "Écoute seule";
    if (audio?.mode === "push_to_talk") {
      return transmitting ? "Émission…" : `Maintenez ${keyLabel(audio.ptt_key)}`;
    }
    return transmitting ? "Émission…" : "Activation vocale";
  });
</script>

<section class="panel" aria-label="Votre statut">
  <Avatar {name} size={34} speaking={transmitting && snap.status === "connected"} />
  <div class="who">
    <strong>{name}</strong>
    <span class:live={transmitting}>{subtitle}</span>
  </div>
  <div class="controls">
    <button
      class="icon-btn"
      class:off={snap.muted}
      aria-pressed={snap.muted}
      title={snap.muted ? "Réactiver le micro" : "Couper le micro"}
      aria-label={snap.muted ? "Réactiver le micro" : "Couper le micro"}
      onclick={() => api.setSelfState(!snap.muted, snap.deafened && snap.muted ? false : snap.deafened)}
    >
      <Icon name={snap.muted ? "micOff" : "mic"} />
    </button>
    <button
      class="icon-btn"
      class:off={snap.deafened}
      aria-pressed={snap.deafened}
      title={snap.deafened ? "Réactiver le son" : "Couper le son"}
      aria-label={snap.deafened ? "Réactiver le son" : "Couper le son"}
      onclick={() => api.setSelfState(snap.deafened ? false : snap.muted, !snap.deafened)}
    >
      <Icon name={snap.deafened ? "headphonesOff" : "headphones"} />
    </button>
    <button
      class="icon-btn"
      title="Paramètres"
      aria-label="Paramètres"
      onclick={() => (store.dialog = { kind: "settings", tab: "audio" })}
    >
      <Icon name="settings" />
    </button>
  </div>
</section>

<style>
  .panel {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 8px 10px 12px;
    background: var(--bg-0);
    border-top: 1px solid var(--border);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .who strong,
  .who span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who span {
    font-size: 0.78rem;
    color: var(--text-dim);
  }
  .who span.live {
    color: var(--accent);
  }
  .controls {
    display: flex;
    gap: 2px;
  }
  .off {
    color: var(--danger);
  }
</style>
