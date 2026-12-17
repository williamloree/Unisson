<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { api, type Appearance, type AudioSettings, type DeviceList } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { keyLabel, store } from "../lib/store.svelte";
  import { updates } from "../lib/updates.svelte";
  import Modal from "./Modal.svelte";

  let { tab: initialTab }: { tab: "audio" | "appearance" | "about" } = $props();
  let tab = $state(untrack(() => initialTab));

  let audio = $state<AudioSettings>({ ...store.settings!.audio });
  let appearance = $state<Appearance>({ ...store.settings!.appearance });
  let devices = $state<DeviceList | null>(null);
  let capturing = $state(false);
  let testing = $state(false);

  api.listAudioDevices().then((d) => (devices = d));

  // Enregistre les réglages audio peu après la dernière modification.
  let timer: ReturnType<typeof setTimeout> | undefined;
  function saveAudio() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      store.settings = await api.updateAudio($state.snapshot(audio));
    }, 150);
  }

  async function saveAppearance() {
    store.applyAppearance(appearance);
    store.settings = await api.updateAppearance($state.snapshot(appearance));
  }

  async function toggleTest() {
    testing = !testing;
    await api.audioTest(testing);
  }

  onDestroy(() => {
    clearTimeout(timer);
    if (testing) api.audioTest(false);
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("mousedown", onMouse, true);
  });

  function stopCapture() {
    capturing = false;
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("mousedown", onMouse, true);
  }

  function onKey(e: KeyboardEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (e.code !== "Escape") {
      audio.ptt_key = e.code;
      saveAudio();
    }
    stopCapture();
  }

  // Numérotation du navigateur (1 molette, 3/4 latéraux) -> numérotation système (3, 4, 5).
  // Les clics gauche et droit ne sont pas proposés.
  const MOUSE: Record<number, number> = { 1: 3, 3: 4, 4: 5 };

  function onMouse(e: MouseEvent) {
    if (MOUSE[e.button]) {
      e.preventDefault();
      e.stopPropagation();
      audio.ptt_key = `Mouse${MOUSE[e.button]}`;
      saveAudio();
      stopCapture();
    }
  }

  function capture() {
    capturing = true;
    // Laisse passer le clic qui a déclenché la capture.
    setTimeout(() => {
      window.addEventListener("keydown", onKey, true);
      window.addEventListener("mousedown", onMouse, true);
    });
  }

  let checked = $state(false);
  async function checkUpdates() {
    await updates.check(false);
    checked = true;
  }
  const updateStatus = $derived.by(() => {
    if (updates.phase === "available" || updates.phase === "downloading") {
      return `Version ${updates.version} disponible.`;
    }
    if (updates.phase === "error") return `Vérification impossible : ${updates.error}`;
    if (checked && updates.phase === "idle") return "Vous avez la dernière version.";
    return updates.lastCheck ? `Dernière vérification : ${updates.lastCheck.toLocaleTimeString("fr-FR")}` : "";
  });

  const level = $derived(store.activity?.level_db ?? -100);
  const toPct = (db: number) => Math.max(0, Math.min(100, ((db + 80) / 80) * 100));
  const engineOff = $derived(!store.snapshot.audio_running);
</script>

<Modal title="Paramètres" onclose={() => (store.dialog = { kind: "none" })} width={560}>
  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === "audio"} onclick={() => (tab = "audio")}>Audio</button>
    <button role="tab" aria-selected={tab === "appearance"} onclick={() => (tab = "appearance")}>Apparence</button>
    <button role="tab" aria-selected={tab === "about"} onclick={() => (tab = "about")}>À propos</button>
  </div>

  {#if tab === "audio"}
    <div class="grid2">
      <label>
        Micro
        <select bind:value={audio.input_device} onchange={saveAudio}>
          <option value={null}>Par défaut{devices?.default_input ? ` (${devices.default_input})` : ""}</option>
          {#each devices?.inputs ?? [] as d}<option value={d}>{d}</option>{/each}
        </select>
      </label>
      <label>
        Sortie
        <select bind:value={audio.output_device} onchange={saveAudio}>
          <option value={null}>Par défaut{devices?.default_output ? ` (${devices.default_output})` : ""}</option>
          {#each devices?.outputs ?? [] as d}<option value={d}>{d}</option>{/each}
        </select>
      </label>
    </div>

    <fieldset>
      <legend>Mode d'émission</legend>
      <div class="segmented">
        <label class:on={audio.mode === "voice_activity"}>
          <input type="radio" bind:group={audio.mode} value="voice_activity" onchange={saveAudio} />
          Activation vocale
        </label>
        <label class:on={audio.mode === "push_to_talk"}>
          <input type="radio" bind:group={audio.mode} value="push_to_talk" onchange={saveAudio} />
          Push-to-talk
        </label>
      </div>
    </fieldset>

    {#if audio.mode === "push_to_talk"}
      <div class="row">
        <span>Touche</span>
        <button class="btn keycap" class:capturing onclick={capture} aria-live="polite">
          {capturing ? "Appuyez sur une touche ou un bouton de souris…" : keyLabel(audio.ptt_key)}
        </button>
      </div>
      <p class="note">La touche fonctionne même quand Unisson est en arrière-plan, sans être bloquée pour le jeu.</p>
    {:else}
      <label>
        Seuil d'activation : {audio.vad_threshold_db.toFixed(0)} dB
        <div class="meter" aria-hidden="true">
          <div class="fill" class:over={level >= audio.vad_threshold_db} style:width="{toPct(level)}%"></div>
          <div class="mark" style:left="{toPct(audio.vad_threshold_db)}%"></div>
        </div>
        <input type="range" min="-80" max="-10" step="1" bind:value={audio.vad_threshold_db} oninput={saveAudio} />
        <small>
          {engineOff ? "Lancez le test du micro pour voir votre niveau." : "La barre devient verte quand votre voix dépasse le seuil."}
        </small>
      </label>
    {/if}

    <div class="row">
      <button class="btn" class:primary={testing} onclick={toggleTest}>
        <Icon name="mic" size={16} />
        {testing ? "Arrêter le test" : "Tester le micro"}
      </button>
      <small class="note">{testing ? "Vous vous entendez ; votre voix n'est pas transmise pendant le test." : "Écoutez-vous avec les réglages actuels."}</small>
    </div>

    <label class="check">
      <input type="checkbox" bind:checked={audio.noise_suppression} onchange={saveAudio} />
      Réduction du bruit (RNNoise)
    </label>

    <div class="grid2">
      <label>
        Gain du micro : {Math.round(audio.input_gain * 100)} %
        <input type="range" min="0" max="3" step="0.05" bind:value={audio.input_gain} oninput={saveAudio} />
      </label>
      <label>
        Volume de sortie : {Math.round(audio.output_volume * 100)} %
        <input type="range" min="0" max="2" step="0.05" bind:value={audio.output_volume} oninput={saveAudio} />
      </label>
    </div>

    <label>
      Qualité de la voix
      <select bind:value={audio.bitrate} onchange={saveAudio}>
        <option value={24000}>Économe (24 kbit/s)</option>
        <option value={32000}>Standard (32 kbit/s)</option>
        <option value={40000}>Haute (40 kbit/s)</option>
        <option value={64000}>Très haute (64 kbit/s)</option>
      </select>
      <small>Limitée par le maximum fixé par le serveur.</small>
    </label>
  {:else if tab === "appearance"}
    <fieldset>
      <legend>Thème</legend>
      <div class="segmented">
        {#each [["dark", "Sombre"], ["light", "Clair"], ["system", "Système"]] as [value, text]}
          <label class:on={appearance.theme === value}>
            <input type="radio" bind:group={appearance.theme} {value} onchange={saveAppearance} />
            {text}
          </label>
        {/each}
      </div>
    </fieldset>
    <label>
      Taille du texte : {Math.round(appearance.font_scale * 100)} %
      <input type="range" min="0.85" max="1.4" step="0.05" bind:value={appearance.font_scale} onchange={saveAppearance} />
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={appearance.reduce_motion} onchange={saveAppearance} />
      Réduire les animations
    </label>
  {:else}
    <div class="about">
      <p><strong>Unisson</strong> {updates.current} — communication vocale open source, auto-hébergeable.</p>
      <div class="row">
        <button class="btn" disabled={updates.phase === "checking"} onclick={checkUpdates}>
          <Icon name="download" size={16} />
          {updates.phase === "checking" ? "Recherche…" : "Rechercher des mises à jour"}
        </button>
        <small class="note" aria-live="polite">{updateStatus}</small>
      </div>
      <p>Voix Opus 48 kHz, transport QUIC chiffré (TLS 1.3), réduction de bruit RNNoise.</p>
      {#if updates.phase === "available"}
        <button class="btn primary" onclick={() => updates.install()}>Installer la version {updates.version}</button>
      {/if}
      <p class="note">Distribué sous licence Apache 2.0. Les mises à jour sont vérifiées au lancement puis toutes les 6 heures.</p>
      {#if store.snapshot.fingerprint}
        <p class="note">Certificat du serveur actuel :<br /><code>{store.snapshot.fingerprint}</code></p>
      {/if}
    </div>
  {/if}
</Modal>

<style>
  .tabs {
    display: flex;
    gap: 4px;
    margin-bottom: 16px;
    border-bottom: 1px solid var(--border);
  }
  .tabs button {
    padding: 8px 12px;
    color: var(--text-dim);
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
  }
  .tabs button[aria-selected="true"] {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .grid2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  @media (max-width: 520px) {
    .grid2 {
      grid-template-columns: 1fr;
    }
  }
  fieldset {
    border: none;
    padding: 0;
    margin: 0 0 14px;
  }
  legend {
    font-size: 0.85rem;
    font-weight: 600;
    margin-bottom: 6px;
  }
  .segmented {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .segmented label {
    margin: 0;
    padding: 7px 14px;
    cursor: pointer;
    font-weight: 500;
    color: var(--text-dim);
  }
  .segmented label.on {
    background: var(--selected);
    color: var(--text);
  }
  .segmented label:focus-within {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .segmented input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 12px;
  }
  .keycap {
    min-width: 120px;
    font-weight: 700;
  }
  .keycap.capturing {
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 500;
  }
  .note {
    color: var(--text-dim);
    font-size: 0.8rem;
  }
  .meter {
    position: relative;
    height: 8px;
    margin: 8px 0 4px;
    border-radius: 4px;
    background: var(--bg-0);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--text-faint);
    transition: width 80ms linear;
  }
  .fill.over {
    background: var(--accent);
  }
  .mark {
    position: absolute;
    top: -2px;
    bottom: -2px;
    width: 2px;
    background: var(--warn);
  }
  .about code {
    word-break: break-all;
    font-size: 0.75rem;
  }
</style>
