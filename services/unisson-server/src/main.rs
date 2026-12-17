//! `unisson-server` : serveur vocal et outils d'administration en ligne de commande.

mod admin;
mod logging;
mod ops;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use unisson_protocol::{ChannelKind, Role};

#[derive(Parser)]
#[command(
    name = "unisson-server",
    version,
    about = "Serveur de communication vocale Unisson",
    long_about = "Serveur de communication vocale Unisson.\n\n\
                  Premiers pas :\n  \
                  unisson-server init\n  \
                  unisson-server admin create <nom>\n  \
                  unisson-server start"
)]
struct Cli {
    /// Fichier de configuration.
    #[arg(short, long, global = true, env = "UNISSON_CONFIG", default_value = "config.toml")]
    config: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Crée la configuration, la base de données et le certificat.
    Init {
        /// Écrase une configuration existante.
        #[arg(long)]
        force: bool,
        /// Nom du serveur affiché aux clients.
        #[arg(long)]
        name: Option<String>,
        /// Adresse d'écoute (ex. 0.0.0.0:9987).
        #[arg(long)]
        bind: Option<String>,
    },
    /// Vérifie la configuration sans démarrer le serveur.
    CheckConfig,
    /// Démarre le serveur au premier plan (Ctrl+C pour l'arrêter proprement).
    Start,
    /// Affiche l'état du serveur (code de sortie 0 s'il tourne, 3 sinon).
    Status {
        /// Sortie JSON, pour la supervision.
        #[arg(long)]
        json: bool,
    },
    /// Affiche l'empreinte du certificat, à communiquer aux utilisateurs.
    Fingerprint,
    /// Gestion des administrateurs.
    #[command(subcommand)]
    Admin(AdminCommand),
    /// Gestion des comptes.
    #[command(subcommand)]
    User(UserCommand),
    /// Gestion des salons.
    #[command(subcommand)]
    Channel(ChannelCommand),
    /// Affiche les journaux.
    Logs {
        /// Nombre de lignes à afficher.
        #[arg(short = 'n', long, default_value_t = 50)]
        lines: usize,
        /// Continue d'afficher les nouvelles lignes.
        #[arg(short, long)]
        follow: bool,
    },
    /// Sauvegarde la base, la configuration et le certificat.
    Backup {
        /// Dossier de destination (par défaut : backups/unisson-<date>).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Restaure une sauvegarde (serveur arrêté).
    Restore {
        /// Dossier créé par `backup`.
        dir: PathBuf,
        /// Restaure aussi le fichier de configuration.
        #[arg(long)]
        with_config: bool,
        /// Confirme le remplacement des données actuelles.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum AdminCommand {
    /// Crée un compte administrateur. Le mot de passe est généré et affiché
    /// une seule fois, sauf avec --password-stdin.
    Create {
        username: String,
        /// Lit le mot de passe sur l'entrée standard.
        #[arg(long)]
        password_stdin: bool,
    },
}

#[derive(Subcommand)]
enum UserCommand {
    /// Liste les comptes.
    List,
    /// Change le rôle d'un compte (guest, member, admin).
    SetRole {
        username: String,
        role: Role,
        /// Autorise à retirer le dernier administrateur.
        #[arg(long)]
        force: bool,
    },
    /// Réinitialise le mot de passe et révoque les sessions mémorisées.
    ResetPassword {
        username: String,
        #[arg(long)]
        password_stdin: bool,
    },
    /// Supprime un compte.
    Delete {
        username: String,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum ChannelCommand {
    /// Liste les salons.
    List,
    /// Crée un salon.
    Create {
        name: String,
        /// Type : voice (vocal) ou text (textuel).
        #[arg(long, default_value = "voice")]
        kind: ChannelKind,
        /// Rôle minimal pour rejoindre (vocal) ou lire (textuel) le salon.
        #[arg(long, default_value = "guest")]
        join_role: Role,
        /// Rôle minimal pour y parler ou écrire.
        #[arg(long, default_value = "guest")]
        speak_role: Role,
    },
    /// Supprime un salon (par identifiant ou nom).
    Delete { channel: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Init { force, name, bind } => ops::init(&cli.config, force, name, bind),
        Command::CheckConfig => ops::check_config(&cli.config),
        Command::Start => ops::start(&cli.config),
        Command::Status { json } => ops::status(&cli.config, json),
        Command::Fingerprint => ops::fingerprint(&cli.config),
        Command::Logs { lines, follow } => ops::logs(&cli.config, lines, follow),
        Command::Backup { out } => ops::backup(&cli.config, out),
        Command::Restore {
            dir,
            with_config,
            yes,
        } => ops::restore(&cli.config, &dir, with_config, yes),
        Command::Admin(AdminCommand::Create {
            username,
            password_stdin,
        }) => admin::create_admin(&cli.config, &username, password_stdin),
        Command::User(cmd) => match cmd {
            UserCommand::List => admin::list_users(&cli.config),
            UserCommand::SetRole {
                username,
                role,
                force,
            } => admin::set_role(&cli.config, &username, role, force),
            UserCommand::ResetPassword {
                username,
                password_stdin,
            } => admin::reset_password(&cli.config, &username, password_stdin),
            UserCommand::Delete { username, force } => {
                admin::delete_user(&cli.config, &username, force)
            }
        },
        Command::Channel(cmd) => match cmd {
            ChannelCommand::List => admin::list_channels(&cli.config),
            ChannelCommand::Create {
                name,
                kind,
                join_role,
                speak_role,
            } => admin::create_channel(&cli.config, &name, kind, join_role, speak_role),
            ChannelCommand::Delete { channel } => admin::delete_channel(&cli.config, &channel),
        },
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("erreur : {e:#}");
            ExitCode::FAILURE
        }
    }
}
