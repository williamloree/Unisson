// État réactif de l'interface, alimenté par les événements du cœur Rust.
import { listen } from "@tauri-apps/api/event";
import {
  api,
  type Activity,
  type Appearance,
  type Attachment,
  type ChatEvent,
  type ChatMessage,
  type ConnectFailure,
  type ConnectRequest,
  type ServerEntry,
  type SettingsView,
  type Snapshot,
} from "./api";

export interface Toast {
  id: number;
  level: "info" | "warning" | "error";
  message: string;
}

/** Dialogue ouvert au-dessus de l'interface. */
export type DialogState =
  | { kind: "none" }
  | { kind: "server"; server: ServerEntry | null }
  | { kind: "login"; server: ServerEntry; error: string | null; request: ConnectRequest }
  | {
      kind: "trust";
      server: ServerEntry;
      fingerprint: string;
      expected: string | null;
      request: ConnectRequest;
    }
  | { kind: "settings"; tab: "audio" | "appearance" | "about" };

const EMPTY: Snapshot = {
  status: "disconnected",
  server_id: null,
  server_name: null,
  motd: null,
  fingerprint: null,
  me: null,
  role: null,
  channels: [],
  users: [],
  muted: false,
  deafened: false,
  can_speak: false,
  error: null,
  attempt: 0,
  audio_running: false,
  ptt_available: true,
};

class Store {
  snapshot = $state<Snapshot>(EMPTY);
  activity = $state<Activity | null>(null);
  settings = $state<SettingsView | null>(null);
  toasts = $state<Toast[]>([]);
  dialog = $state<DialogState>({ kind: "none" });
  /** Serveur sélectionné dans la barre latérale (connecté ou non). */
  selected = $state<string | null>(null);
  /** Fiche d'une personne (volume local, expulsion), ancrée à l'élément cliqué. */
  popover = $state<{ session: number; anchor: DOMRect } | null>(null);

  /** Salon textuel affiché (sinon : vue du salon vocal). */
  textChannel = $state<number | null>(null);
  /** Messages chargés, par salon, en ordre chronologique. */
  messages = $state<Record<number, ChatMessage[]>>({});
  hasMore = $state<Record<number, boolean>>({});
  unread = $state<Record<number, boolean>>({});
  private media = new Map<string, Promise<string>>();
  private lastStatus: Snapshot["status"] = "disconnected";
  private chatServer: string | null = null;

  speaking = $derived(new Set(this.activity?.speaking ?? []));
  me = $derived(this.snapshot.users.find((u) => u.session === this.snapshot.me) ?? null);
  connectedServer = $derived(
    this.settings?.servers.find((s) => s.id === this.snapshot.server_id) ?? null,
  );
  selectedServer = $derived(
    this.settings?.servers.find((s) => s.id === (this.snapshot.server_id ?? this.selected)) ??
      null,
  );

  private nextToast = 1;

  async init() {
    await listen<Snapshot>("state", (e) => this.onState(e.payload));
    await listen<ChatEvent>("chat", (e) => this.onChat(e.payload));
    await listen<Activity | null>("activity", (e) => (this.activity = e.payload));
    await listen<{ level: Toast["level"]; message: string }>("notice", (e) =>
      this.toast(e.payload.level, e.payload.message),
    );
    this.settings = await api.getSettings();
    this.onState(await api.getState());
    this.selected = this.settings.last_server ?? this.settings.servers[0]?.id ?? null;
    this.applyAppearance(this.settings.appearance);
    // Reconnexion au dernier serveur si la session est mémorisée.
    const last = this.settings.servers.find((s) => s.id === this.settings?.last_server);
    if (last?.remembered && this.snapshot.status === "disconnected") {
      this.connect(last);
    }
    window
      .matchMedia("(prefers-color-scheme: light)")
      .addEventListener("change", () => this.settings && this.applyAppearance(this.settings.appearance));
  }

  private onState(s: Snapshot) {
    const previous = this.lastStatus;
    this.lastStatus = s.status;
    this.snapshot = s;
    // Nouvelle session : l'historique a pu évoluer, on recharge à la demande.
    // Après une reconnexion au même serveur, le salon textuel ouvert le reste.
    if (s.status === "connected" && previous !== "connected") {
      const sameServer = this.chatServer === s.server_id;
      this.chatServer = s.server_id;
      this.resetChat(sameServer ? this.textChannel : null);
    } else if (s.status === "disconnected") {
      this.resetChat(null);
    }
    if (this.textChannel !== null && !s.channels.some((c) => c.id === this.textChannel)) {
      this.textChannel = null;
    }
  }

  private resetChat(keepOpen: number | null) {
    this.messages = {};
    this.hasMore = {};
    this.unread = {};
    for (const url of this.media.values()) url.then(URL.revokeObjectURL, () => {});
    this.media.clear();
    this.textChannel = keepOpen;
    if (keepOpen !== null && this.snapshot.status === "connected") {
      this.run(() => api.fetchMessages(keepOpen, null));
    }
  }

  private onChat(e: ChatEvent) {
    switch (e.type) {
      case "message_created": {
        const m = e.message;
        const list = this.messages[m.channel];
        if (list && !list.some((x) => x.id === m.id)) list.push(m);
        if (m.channel !== this.textChannel || document.hidden) this.unread[m.channel] = true;
        break;
      }
      case "message_deleted": {
        const list = this.messages[e.channel];
        if (list) this.messages[e.channel] = list.filter((m) => m.id !== e.id);
        break;
      }
      case "message_history": {
        const existing = this.messages[e.channel] ?? [];
        const ids = new Set(existing.map((m) => m.id));
        this.messages[e.channel] = [...e.messages.filter((m) => !ids.has(m.id)), ...existing].sort(
          (a, b) => a.id - b.id,
        );
        this.hasMore[e.channel] = e.has_more;
        break;
      }
    }
  }

  /** Affiche un salon textuel et charge son historique au besoin. */
  openText(channel: number) {
    this.textChannel = channel;
    this.unread[channel] = false;
    if (!this.messages[channel]) this.run(() => api.fetchMessages(channel, null));
  }

  loadOlder(channel: number) {
    const first = this.messages[channel]?.[0];
    if (first) this.run(() => api.fetchMessages(channel, first.id));
  }

  /** URL locale d'une image (téléchargée une seule fois). */
  mediaUrl(a: Attachment): Promise<string> {
    let url = this.media.get(a.id);
    if (!url) {
      url = api
        .getMedia(a.id)
        .then((buf) => URL.createObjectURL(new Blob([buf], { type: a.mime })));
      this.media.set(a.id, url);
      url.catch(() => this.media.delete(a.id));
    }
    return url;
  }

  toast(level: Toast["level"], message: string) {
    const id = this.nextToast++;
    this.toasts = [...this.toasts, { id, level, message }].slice(-4);
    setTimeout(() => this.dismiss(id), level === "error" ? 7000 : 4000);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  applyAppearance(a: Appearance) {
    const theme =
      a.theme === "system"
        ? window.matchMedia("(prefers-color-scheme: light)").matches
          ? "light"
          : "dark"
        : a.theme;
    const root = document.documentElement;
    root.dataset.theme = theme;
    root.style.setProperty("--font-scale", String(a.font_scale));
    root.dataset.reduceMotion = String(a.reduce_motion);
  }

  /** Connexion, avec gestion du certificat inconnu et des identifiants. */
  async connect(server: ServerEntry, request: Partial<ConnectRequest> = {}) {
    this.selected = server.id;
    const full: ConnectRequest = { server_id: server.id, ...request };
    if (!server.remembered && !full.password) {
      this.dialog = { kind: "login", server, error: null, request: full };
      return;
    }
    try {
      await api.connect(full);
      this.dialog = { kind: "none" };
    } catch (raw) {
      const f = raw as ConnectFailure;
      switch (f.kind) {
        case "unknown_certificate":
        case "certificate_mismatch":
          this.dialog = {
            kind: "trust",
            server,
            fingerprint: f.fingerprint ?? "",
            expected: f.expected,
            request: full,
          };
          break;
        case "credentials":
          this.settings = await api.getSettings();
          this.dialog = {
            kind: "login",
            server: this.settings.servers.find((s) => s.id === server.id) ?? server,
            error: full.password ? f.message : null,
            request: { ...full, password: null },
          };
          break;
        case "rejected":
          if (this.dialog.kind === "login") {
            this.dialog = { ...this.dialog, error: f.message };
          } else {
            this.toast("error", f.message);
          }
          break;
        case "cancelled":
          break;
        default:
          this.toast("error", f.message ?? String(raw));
      }
      return;
    }
    this.settings = await api.getSettings();
  }

  async run(action: () => Promise<unknown>) {
    try {
      await action();
    } catch (e) {
      this.toast("error", String(e));
    }
  }
}

export const store = new Store();

/** Couleur stable dérivée d'un nom (teinte HSL). */
export function hue(name: string): number {
  let h = 0;
  for (const c of name.toLowerCase()) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

// Mots ignorés pour les initiales : « Guilde des Lucioles » donne « GL ».
const SMALL_WORDS = new Set(["de", "des", "du", "la", "le", "les", "l", "d", "et", "the", "of", "and"]);

export function initials(name: string): string {
  const all = name.split(/[\s._'’-]+/).filter(Boolean);
  const significant = all.filter((w) => !SMALL_WORDS.has(w.toLowerCase()));
  const parts = significant.length ? significant : all;
  const s = parts.length > 1 ? parts[0][0] + parts[1][0] : name.slice(0, 2);
  return s.toUpperCase();
}

const KEY_LABELS: Record<string, string> = {
  ControlLeft: "Ctrl gauche",
  ControlRight: "Ctrl droit",
  ShiftLeft: "Maj gauche",
  ShiftRight: "Maj droit",
  AltLeft: "Alt",
  AltRight: "Alt Gr",
  MetaLeft: "Méta gauche",
  MetaRight: "Méta droit",
  Space: "Espace",
  CapsLock: "Verr. Maj",
  Tab: "Tab",
  Backquote: "²",
  Mouse3: "Clic molette",
  Mouse4: "Souris 4",
  Mouse5: "Souris 5",
};

export function keyLabel(code: string): string {
  if (KEY_LABELS[code]) return KEY_LABELS[code];
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  if (code.startsWith("Numpad")) return "Pavé " + code.slice(6);
  if (code.startsWith("Mouse")) return "Souris " + code.slice(5);
  return code;
}
