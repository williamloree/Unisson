// Mises à jour du client : vérification des releases GitHub publiées, puis
// téléchargement signé, installation et redémarrage à la demande.
import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";

/** Intervalle entre deux vérifications automatiques. */
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
/** Délai avant la première vérification, pour ne pas ralentir le démarrage. */
const FIRST_CHECK_MS = 5_000;

type Phase = "idle" | "checking" | "available" | "downloading" | "installing" | "error";

class Updates {
  current = $state<string>("");
  phase = $state<Phase>("idle");
  /** Version proposée et ses notes de version. */
  version = $state<string | null>(null);
  notes = $state<string | null>(null);
  /** Progression du téléchargement, de 0 à 1 (null si la taille est inconnue). */
  progress = $state<number | null>(null);
  error = $state<string | null>(null);
  /** Bandeau masqué par « Plus tard » (réaffiché à la version suivante). */
  dismissed = $state<string | null>(null);
  lastCheck = $state<Date | null>(null);

  private pending: Update | null = null;

  get visible() {
    return (
      (this.phase === "available" || this.phase === "downloading" || this.phase === "installing") &&
      this.version !== null &&
      this.dismissed !== this.version
    );
  }

  start() {
    getVersion().then((v) => (this.current = v));
    setTimeout(() => this.check(true), FIRST_CHECK_MS);
    setInterval(() => this.check(true), CHECK_EVERY_MS);
  }

  /** `quiet` : une erreur (hors ligne, version de développement) ne s'affiche pas. */
  async check(quiet = false): Promise<boolean> {
    if (this.phase === "downloading" || this.phase === "installing") return true;
    this.phase = "checking";
    this.error = null;
    try {
      const update = await check();
      this.lastCheck = new Date();
      if (update) {
        this.pending = update;
        this.version = update.version;
        this.notes = update.body ?? null;
        this.phase = "available";
        return true;
      }
      this.phase = "idle";
      return false;
    } catch (e) {
      this.phase = quiet ? "idle" : "error";
      this.error = String(e);
      return false;
    }
  }

  async install() {
    if (!this.pending) return;
    this.phase = "downloading";
    this.progress = null;
    let total = 0;
    let received = 0;
    try {
      await this.pending.downloadAndInstall((event) => {
        switch (event.event) {
          case "Started":
            total = event.data.contentLength ?? 0;
            this.progress = total ? 0 : null;
            break;
          case "Progress":
            received += event.data.chunkLength;
            if (total) this.progress = Math.min(1, received / total);
            break;
          case "Finished":
            this.phase = "installing";
            break;
        }
      });
      await relaunch();
    } catch (e) {
      this.phase = "error";
      this.error = String(e);
    }
  }

  later() {
    this.dismissed = this.version;
  }
}

export const updates = new Updates();
