// Types et appels vers le cœur Rust (commandes Tauri).
import { invoke } from "@tauri-apps/api/core";

export type Role = "guest" | "member" | "admin";
export type Status = "disconnected" | "connecting" | "connected" | "reconnecting";
export type InputMode = "voice_activity" | "push_to_talk";

export type ChannelKind = "voice" | "text";

export interface Attachment {
  id: string;
  filename: string;
  mime: string;
  size: number;
}

export interface ChatMessage {
  id: number;
  channel: number;
  author: string;
  text: string;
  attachments?: Attachment[];
  created_at: number;
}

export type ChatEvent =
  | { type: "message_created"; message: ChatMessage }
  | { type: "message_deleted"; channel: number; id: number }
  | { type: "message_history"; channel: number; messages: ChatMessage[]; has_more: boolean };

export interface ChannelInfo {
  id: number;
  name: string;
  kind: ChannelKind;
  position: number;
  join_role: Role;
  speak_role: Role;
}

export interface UserInfo {
  session: number;
  username: string;
  role: Role;
  channel: number | null;
  self_muted: boolean;
  self_deafened: boolean;
}

export interface Snapshot {
  status: Status;
  server_id: string | null;
  server_name: string | null;
  motd: string | null;
  fingerprint: string | null;
  me: number | null;
  role: Role | null;
  channels: ChannelInfo[];
  users: UserInfo[];
  muted: boolean;
  deafened: boolean;
  can_speak: boolean;
  error: string | null;
  attempt: number;
  audio_running: boolean;
  ptt_available: boolean;
}

export interface Activity {
  speaking: number[];
  level_db: number;
  transmitting: boolean;
  rtt_ms: number | null;
}

export interface ServerEntry {
  id: string;
  label: string;
  address: string;
  username: string;
  fingerprint: string | null;
  remembered: boolean;
}

export interface AudioSettings {
  input_device: string | null;
  output_device: string | null;
  mode: InputMode;
  ptt_key: string;
  vad_threshold_db: number;
  noise_suppression: boolean;
  input_gain: number;
  output_volume: number;
  bitrate: number;
}

export interface Appearance {
  theme: "dark" | "light" | "system";
  font_scale: number;
  reduce_motion: boolean;
}

export interface SettingsView {
  servers: ServerEntry[];
  last_server: string | null;
  audio: AudioSettings;
  appearance: Appearance;
}

export interface DeviceList {
  inputs: string[];
  outputs: string[];
  default_input: string | null;
  default_output: string | null;
}

export interface ConnectFailure {
  kind:
    | "unknown_certificate"
    | "certificate_mismatch"
    | "credentials"
    | "rejected"
    | "error"
    | "cancelled";
  message: string;
  fingerprint: string | null;
  expected: string | null;
}

export interface ConnectRequest {
  server_id: string;
  password?: string | null;
  server_password?: string | null;
  remember?: boolean;
  trust?: string | null;
}

export interface UserAudio {
  volume: number;
  muted: boolean;
}

export const api = {
  getState: () => invoke<Snapshot>("get_state"),
  getSettings: () => invoke<SettingsView>("get_settings"),
  listAudioDevices: () => invoke<DeviceList>("list_audio_devices"),
  saveServer: (form: { id?: string; label: string; address: string; username: string }) =>
    invoke<SettingsView>("save_server", { form }),
  deleteServer: (id: string) => invoke<SettingsView>("delete_server", { id }),
  forgetLogin: (id: string) => invoke<SettingsView>("forget_login", { id }),
  updateAudio: (audio: AudioSettings) => invoke<SettingsView>("update_audio", { audio }),
  updateAppearance: (appearance: Appearance) =>
    invoke<SettingsView>("update_appearance", { appearance }),
  connect: (request: ConnectRequest) => invoke<void>("connect", { request }),
  disconnect: () => invoke<void>("disconnect"),
  joinChannel: (channel: number) => invoke<void>("join_channel", { channel }),
  leaveChannel: () => invoke<void>("leave_channel"),
  setSelfState: (muted: boolean, deafened: boolean) =>
    invoke<void>("set_self_state", { muted, deafened }),
  getUserAudio: (username: string) => invoke<UserAudio>("get_user_audio", { username }),
  setUserAudio: (username: string, volume: number, muted: boolean) =>
    invoke<void>("set_user_audio", { username, volume, muted }),
  createChannel: (name: string, kind: ChannelKind) => invoke<void>("create_channel", { name, kind }),
  sendMessage: (channel: number, text: string, attachments: string[]) =>
    invoke<void>("send_message", { channel, text, attachments }),
  fetchMessages: (channel: number, before: number | null) =>
    invoke<void>("fetch_messages", { channel, before }),
  deleteMessage: (id: number) => invoke<void>("delete_message", { id }),
  uploadImage: async (file: File) =>
    invoke<Attachment>("upload_image", new Uint8Array(await file.arrayBuffer()), {
      headers: {
        "x-filename": encodeURIComponent(file.name),
        "x-mime": encodeURIComponent(file.type),
      },
    }),
  getMedia: (id: string) => invoke<ArrayBuffer>("get_media", { id }),
  deleteChannel: (channel: number) => invoke<void>("delete_channel", { channel }),
  kick: (session: number, reason: string | null) => invoke<void>("kick", { session, reason }),
  audioTest: (enabled: boolean) => invoke<void>("audio_test", { enabled }),
};

const ROLE_RANK: Record<Role, number> = { guest: 0, member: 1, admin: 2 };
export const atLeast = (role: Role | null, required: Role) =>
  role !== null && ROLE_RANK[role] >= ROLE_RANK[required];

export const ROLE_LABEL: Record<Role, string> = {
  guest: "Invité",
  member: "Membre",
  admin: "Admin",
};
