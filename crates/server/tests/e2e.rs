//! Tests de bout en bout : un vrai serveur QUIC local et de vrais clients.

use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;
use unisson_client::{connect, ConnectError, ConnectOptions, Connection, DisconnectReason, Event};
use unisson_config::ServerConfig;
use unisson_protocol::{
    ChannelKind, ClientMessage, Credentials, ErrorCode, RejectReason, Role, ServerMessage, VoiceUp,
    Welcome,
};
use unisson_server::{auth, db::Db, RunningServer};

const PASSWORD: &str = "mot-de-passe-solide";
const WAIT: Duration = Duration::from_secs(5);

fn config(dir: &Path, tweak: impl FnOnce(&mut ServerConfig)) -> ServerConfig {
    let mut config = ServerConfig::default();
    config.base_dir = dir.to_path_buf();
    config.server.bind = "127.0.0.1:0".into();
    config.server.name = "Test".into();
    tweak(&mut config);
    config
}

async fn start(config: &ServerConfig) -> RunningServer {
    unisson_server::start(config.clone()).await.expect("démarrage du serveur")
}

fn options(server: &RunningServer, user: &str) -> ConnectOptions {
    let mut o = ConnectOptions::new(
        server.local_addr.to_string(),
        user,
        Credentials::Password {
            password: PASSWORD.into(),
        },
    );
    o.pinned_fingerprint = Some(server.fingerprint.clone());
    o
}

struct Client {
    conn: Connection,
    welcome: Welcome,
    events: mpsc::Receiver<Event>,
}

async fn join(server: &RunningServer, user: &str) -> Client {
    let (conn, welcome, events) = connect(options(server, user)).await.expect("connexion");
    Client {
        conn,
        welcome,
        events,
    }
}

impl Client {
    async fn expect<T>(&mut self, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
        tokio::time::timeout(WAIT, async {
            loop {
                let event = self.events.recv().await.expect("flux d'événements fermé");
                if let Some(v) = pick(&event) {
                    return v;
                }
            }
        })
        .await
        .expect("événement attendu non reçu")
    }

    async fn expect_message(&mut self, mut pick: impl FnMut(&ServerMessage) -> bool) -> ServerMessage {
        self.expect(|e| match e {
            Event::Message(m) if pick(m) => Some(m.clone()),
            _ => None,
        })
        .await
    }

    /// Vérifie qu'aucun paquet voix n'arrive pendant `d`.
    async fn assert_no_voice(&mut self, d: Duration) {
        let deadline = tokio::time::Instant::now() + d;
        while let Ok(Some(e)) = tokio::time::timeout_at(deadline, self.events.recv()).await {
            assert!(!matches!(e, Event::Voice(_)), "voix reçue alors qu'elle ne devrait pas");
        }
    }

    async fn join_channel(&mut self, channel: i64) {
        let me = self.welcome.session;
        self.conn.send(ClientMessage::JoinChannel { channel });
        self.expect_message(|m| {
            matches!(m, ServerMessage::UserMoved { session, channel: Some(c) } if *session == me && *c == channel)
        })
        .await;
    }

    fn talk(&self, frames: u16) {
        for seq in 0..frames {
            self.conn.send_voice(&VoiceUp {
                seq,
                end: seq + 1 == frames,
                payload: vec![0xAB; 60],
            });
        }
    }
}

fn general(w: &Welcome) -> i64 {
    w.channels.iter().find(|c| c.name == "Général").unwrap().id
}

#[tokio::test]
async fn two_users_talk_in_the_same_channel() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&config(dir.path(), |_| {})).await;

    let mut alice = join(&server, "alice").await;
    let mut bob = join(&server, "bob").await;
    let channel = general(&alice.welcome);
    assert_eq!(alice.welcome.channels.len(), 5);

    alice.join_channel(channel).await;
    bob.join_channel(channel).await;
    // Alice voit Bob arriver dans le salon.
    let bob_session = bob.welcome.session;
    alice
        .expect_message(|m| matches!(m, ServerMessage::UserMoved { session, .. } if *session == bob_session))
        .await;

    alice.talk(5);
    let packet = bob
        .expect(|e| match e {
            Event::Voice(v) => Some(v.clone()),
            _ => None,
        })
        .await;
    assert_eq!(packet.sender, alice.welcome.session);
    assert_eq!(packet.payload, vec![0xAB; 60]);

    // Dans l'autre sens.
    bob.talk(3);
    let packet = alice
        .expect(|e| match e {
            Event::Voice(v) => Some(v.clone()),
            _ => None,
        })
        .await;
    assert_eq!(packet.sender, bob_session);

    server.shutdown().await;
}

#[tokio::test]
async fn mute_deafen_and_channels_isolate_voice() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&config(dir.path(), |_| {})).await;
    let mut alice = join(&server, "alice").await;
    let mut bob = join(&server, "bob").await;
    let general = general(&alice.welcome);
    let other = alice.welcome.channels.iter().find(|c| c.id != general && c.kind == ChannelKind::Voice).unwrap().id;
    alice.join_channel(general).await;
    bob.join_channel(other).await;

    // Salons différents : rien n'est relayé.
    alice.talk(5);
    bob.assert_no_voice(Duration::from_millis(400)).await;

    bob.join_channel(general).await;
    // Micro coupé : le serveur ignore la voix même si le client en envoie.
    alice.conn.send(ClientMessage::SetSelfState {
        muted: true,
        deafened: false,
    });
    alice
        .expect_message(|m| matches!(m, ServerMessage::UserState { self_muted: true, .. }))
        .await;
    alice.talk(5);
    bob.assert_no_voice(Duration::from_millis(400)).await;

    // Réactivation sans quitter le salon.
    alice.conn.send(ClientMessage::SetSelfState {
        muted: false,
        deafened: false,
    });
    alice
        .expect_message(|m| matches!(m, ServerMessage::UserState { self_muted: false, .. }))
        .await;
    alice.talk(5);
    bob.expect(|e| matches!(e, Event::Voice(_)).then_some(())).await;

    // Casque coupé : Bob ne reçoit plus rien, et son micro est coupé d'office.
    bob.conn.send(ClientMessage::SetSelfState {
        muted: false,
        deafened: true,
    });
    let state = bob
        .expect_message(|m| matches!(m, ServerMessage::UserState { self_deafened: true, .. }))
        .await;
    assert!(matches!(state, ServerMessage::UserState { self_muted: true, .. }));
    // Vide les paquets encore en transit avant de vérifier.
    tokio::time::sleep(Duration::from_millis(200)).await;
    while bob.events.try_recv().is_ok() {}
    alice.talk(5);
    bob.assert_no_voice(Duration::from_millis(400)).await;

    server.shutdown().await;
}

#[tokio::test]
async fn permissions_are_enforced_server_side() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path(), |c| c.auth.default_role = Role::Guest);
    let restricted = {
        let db = Db::open(&cfg.database_path()).unwrap();
        db.create_user("admin", &auth::hash_password(PASSWORD).unwrap(), Role::Admin)
            .unwrap();
        db.create_channel("Staff", ChannelKind::Voice, Role::Admin, Role::Admin).unwrap();
        db.create_channel("Conférence", ChannelKind::Voice, Role::Guest, Role::Member).unwrap()
    };
    let server = start(&cfg).await;

    let mut guest = join(&server, "invité").await;
    assert_eq!(guest.welcome.role, Role::Guest);
    let staff = guest.welcome.channels.iter().find(|c| c.name == "Staff").unwrap().id;

    // Action d'administration refusée.
    guest.conn.send(ClientMessage::CreateChannel { name: "Pirate".into(), kind: ChannelKind::Voice });
    let err = guest
        .expect_message(|m| matches!(m, ServerMessage::Error { .. }))
        .await;
    assert!(matches!(err, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. }));

    // Salon réservé.
    guest.conn.send(ClientMessage::JoinChannel { channel: staff });
    let err = guest
        .expect_message(|m| matches!(m, ServerMessage::Error { .. }))
        .await;
    assert!(matches!(err, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. }));

    // Peut écouter mais pas parler dans « Conférence ».
    let mut admin = join(&server, "admin").await;
    assert_eq!(admin.welcome.role, Role::Admin);
    guest.join_channel(restricted.id).await;
    admin.join_channel(restricted.id).await;
    guest.talk(5);
    admin.assert_no_voice(Duration::from_millis(400)).await;
    admin.talk(5);
    guest.expect(|e| matches!(e, Event::Voice(_)).then_some(())).await;

    // L'administrateur crée et supprime un salon, diffusé à tous.
    admin.conn.send(ClientMessage::CreateChannel { name: "Raid".into(), kind: ChannelKind::Voice });
    let created = guest
        .expect_message(|m| matches!(m, ServerMessage::ChannelCreated { .. }))
        .await;
    let ServerMessage::ChannelCreated { channel } = created else { unreachable!() };
    admin.conn.send(ClientMessage::DeleteChannel { channel: channel.id });
    guest
        .expect_message(|m| matches!(m, ServerMessage::ChannelDeleted { channel: c } if *c == channel.id))
        .await;

    // L'invité ne peut pas expulser ; l'administrateur si.
    guest.conn.send(ClientMessage::Kick { session: admin.welcome.session, reason: None });
    let err = guest
        .expect_message(|m| matches!(m, ServerMessage::Error { .. }))
        .await;
    assert!(matches!(err, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. }));

    admin.conn.send(ClientMessage::Kick {
        session: guest.welcome.session,
        reason: Some("test".into()),
    });
    let reason = guest
        .expect(|e| match e {
            Event::Disconnected(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!(reason, DisconnectReason::Kicked(Some("test".into())));

    server.shutdown().await;
}

#[tokio::test]
async fn authentication_and_certificate_pinning() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path(), |c| c.auth.registration_password = "sésame".into());
    let server = start(&cfg).await;

    // Certificat inconnu : l'empreinte est remontée pour validation.
    let mut o = options(&server, "carol");
    o.pinned_fingerprint = None;
    match connect(o).await {
        Err(ConnectError::UnknownCertificate { fingerprint }) => assert_eq!(fingerprint, server.fingerprint),
        other => panic!("attendu UnknownCertificate, obtenu {:?}", other.err()),
    }

    // Certificat différent de celui mémorisé.
    let mut o = options(&server, "carol");
    o.pinned_fingerprint = Some("AA:BB".into());
    assert!(matches!(connect(o).await, Err(ConnectError::CertificateMismatch { .. })));

    // Inscription sans le mot de passe du serveur.
    let err = connect(options(&server, "carol")).await.err().unwrap();
    assert!(matches!(err, ConnectError::Rejected { reason: RejectReason::InvalidCredentials, .. }));

    // Inscription valide, avec jeton de reconnexion.
    let mut o = options(&server, "carol");
    o.server_password = Some("sésame".into());
    o.remember = true;
    let (conn, welcome, _) = connect(o).await.unwrap();
    let token = welcome.token.clone().expect("jeton");
    conn.close_and_wait().await;

    // Mauvais mot de passe.
    let mut o = options(&server, "Carol");
    o.credentials = Credentials::Password { password: "faux-mot-de-passe".into() };
    let err = connect(o).await.err().unwrap();
    assert!(matches!(err, ConnectError::Rejected { reason: RejectReason::InvalidCredentials, .. }));

    // Reconnexion par jeton, insensible à la casse du nom.
    let mut o = options(&server, "CAROL");
    o.credentials = Credentials::Token { token };
    let (_conn, welcome, _) = connect(o).await.unwrap();
    assert_eq!(welcome.users.iter().find(|u| u.session == welcome.session).unwrap().username, "carol");

    // Jeton invalide.
    let mut o = options(&server, "carol");
    o.credentials = Credentials::Token { token: "0".repeat(64) };
    assert!(connect(o).await.is_err());

    server.shutdown().await;
}

#[tokio::test]
async fn disconnections_and_replacement_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(&config(dir.path(), |_| {})).await;
    let mut alice = join(&server, "alice").await;
    let bob = join(&server, "bob").await;
    let bob_session = bob.welcome.session;
    alice
        .expect_message(|m| matches!(m, ServerMessage::UserConnected { user } if user.session == bob_session))
        .await;

    bob.conn.close_and_wait().await;
    alice
        .expect_message(|m| matches!(m, ServerMessage::UserDisconnected { session } if *session == bob_session))
        .await;

    // Une seconde connexion du même compte remplace la première.
    let mut alice2 = join(&server, "alice").await;
    let reason = alice
        .expect(|e| match e {
            Event::Disconnected(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert_eq!(reason, DisconnectReason::Replaced);
    assert_eq!(alice2.welcome.users.len(), 1);

    // Arrêt du serveur : le client est prévenu et peut tenter de se reconnecter.
    server.shutdown().await;
    let reason = alice2
        .expect(|e| match e {
            Event::Disconnected(r) => Some(r.clone()),
            _ => None,
        })
        .await;
    assert!(reason.should_reconnect(), "{reason:?}");
}

#[tokio::test]
async fn state_survives_restart_and_limits_apply() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path(), |c| {
        c.server.max_clients = 1;
        c.auth.default_role = Role::Admin;
    });
    let server = start(&cfg).await;
    let fingerprint = server.fingerprint.clone();
    // Un second serveur ne peut pas partager le même dossier de données.
    assert!(unisson_server::start(cfg.clone()).await.is_err());
    let mut admin = join(&server, "root").await;
    admin.conn.send(ClientMessage::CreateChannel { name: "Persistant".into(), kind: ChannelKind::Text });
    admin
        .expect_message(|m| matches!(m, ServerMessage::ChannelCreated { .. }))
        .await;

    // Serveur complet.
    let err = connect(options(&server, "autre")).await.err().unwrap();
    assert!(matches!(err, ConnectError::Rejected { reason: RejectReason::ServerFull, .. }));
    drop(admin);
    server.shutdown().await;
    assert!(!cfg.status_path().exists(), "fichier d'état supprimé à l'arrêt");

    // Redémarrage : même certificat, même salon, même compte.
    let server = start(&cfg).await;
    assert_eq!(server.fingerprint, fingerprint);
    let admin = join(&server, "root").await;
    assert!(admin.welcome.channels.iter().any(|c| c.name == "Persistant"));
    server.shutdown().await;
}

#[tokio::test]
async fn brute_force_is_throttled() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path(), |c| {
        c.auth.allow_registration = false;
        c.limits.auth_failures_per_minute = 3;
    });
    let server = start(&cfg).await;
    for _ in 0..3 {
        let err = connect(options(&server, "intrus")).await.err().unwrap();
        assert!(matches!(err, ConnectError::Rejected { reason: RejectReason::RegistrationClosed, .. }));
    }
    // L'adresse est désormais bloquée : la connexion est refusée d'emblée.
    assert!(connect(options(&server, "intrus")).await.is_err());
    server.shutdown().await;
}

/// Plus petit PNG valide (1×1).
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[tokio::test]
async fn text_channels_with_history_and_images() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path(), |c| c.auth.default_role = Role::Member);
    let staff_room = {
        let db = Db::open(&cfg.database_path()).unwrap();
        db.create_channel("staff", ChannelKind::Text, Role::Admin, Role::Admin).unwrap()
    };
    let server = start(&cfg).await;
    let mut alice = join(&server, "alice").await;
    let mut bob = join(&server, "bob").await;
    let text = alice.welcome.channels.iter().find(|c| c.name == "discussion").unwrap().clone();
    assert_eq!(text.kind, ChannelKind::Text);

    // Un salon textuel ne se « rejoint » pas comme un salon vocal.
    alice.conn.send(ClientMessage::JoinChannel { channel: text.id });
    alice.expect_message(|m| matches!(m, ServerMessage::Error { code: ErrorCode::InvalidRequest, .. })).await;

    // Message texte diffusé aux lecteurs.
    alice.conn.send(ClientMessage::SendMessage { channel: text.id, text: "  salut !  ".into(), attachments: vec![] });
    let ServerMessage::MessageCreated { message } = bob
        .expect_message(|m| matches!(m, ServerMessage::MessageCreated { .. }))
        .await
    else {
        unreachable!()
    };
    assert_eq!((message.author.as_str(), message.text.as_str()), ("alice", "salut !"));

    // Image : téléversement, envoi, téléchargement par un autre membre.
    let uploaded = alice.conn.upload("C:\\perso\\chat.png", "image/png", PNG).await.unwrap();
    assert_eq!(uploaded.filename, "chat.png");
    assert_eq!(uploaded.mime, "image/png");
    // Pas encore envoyée : Bob ne peut pas la voir.
    assert!(bob.conn.download(&uploaded.id).await.is_err());
    alice.conn.send(ClientMessage::SendMessage {
        channel: text.id,
        text: String::new(),
        attachments: vec![uploaded.id.clone()],
    });
    let ServerMessage::MessageCreated { message: with_image } = bob
        .expect_message(|m| matches!(m, ServerMessage::MessageCreated { message } if !message.attachments.is_empty()))
        .await
    else {
        unreachable!()
    };
    let (mime, data) = bob.conn.download(&with_image.attachments[0].id).await.unwrap();
    assert_eq!((mime.as_str(), data.as_slice()), ("image/png", PNG));

    // Les fichiers qui ne sont pas des images sont refusés, comme les images trop lourdes.
    assert!(alice.conn.upload("x.png", "image/png", b"<script>alert(1)</script>").await.is_err());
    assert!(alice.conn.upload("big.png", "image/png", &vec![0u8; 9 * 1024 * 1024]).await.is_err());

    // Historique paginé, dans l'ordre chronologique.
    bob.conn.send(ClientMessage::FetchMessages { channel: text.id, before: None, limit: 1 });
    let ServerMessage::MessageHistory { messages, has_more, .. } = bob
        .expect_message(|m| matches!(m, ServerMessage::MessageHistory { .. }))
        .await
    else {
        unreachable!()
    };
    assert!(has_more);
    assert_eq!(messages[0].id, with_image.id);

    // Bob ne peut pas supprimer le message d'Alice ; Alice si, et l'image disparaît.
    bob.conn.send(ClientMessage::DeleteMessage { id: with_image.id });
    bob.expect_message(|m| matches!(m, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. })).await;
    alice.conn.send(ClientMessage::DeleteMessage { id: with_image.id });
    bob.expect_message(|m| matches!(m, ServerMessage::MessageDeleted { id, .. } if *id == with_image.id)).await;
    assert!(bob.conn.download(&uploaded.id).await.is_err());
    assert!(!cfg.media_dir().join(&uploaded.id).exists());

    // Salon réservé aux admins : ni lecture ni écriture pour un membre.
    alice.conn.send(ClientMessage::FetchMessages { channel: staff_room.id, before: None, limit: 10 });
    alice.expect_message(|m| matches!(m, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. })).await;
    alice.conn.send(ClientMessage::SendMessage { channel: staff_room.id, text: "?".into(), attachments: vec![] });
    alice.expect_message(|m| matches!(m, ServerMessage::Error { code: ErrorCode::PermissionDenied, .. })).await;

    // L'historique survit au redémarrage.
    drop((alice, bob));
    server.shutdown().await;
    let server = start(&cfg).await;
    let mut carol = join(&server, "carol").await;
    carol.conn.send(ClientMessage::FetchMessages { channel: text.id, before: None, limit: 50 });
    let ServerMessage::MessageHistory { messages, .. } = carol
        .expect_message(|m| matches!(m, ServerMessage::MessageHistory { .. }))
        .await
    else {
        unreachable!()
    };
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "salut !");
    server.shutdown().await;
}
