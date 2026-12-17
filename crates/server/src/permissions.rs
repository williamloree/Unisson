//! Règles d'autorisation, toujours évaluées côté serveur.

use unisson_protocol::{ChannelInfo, Role};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action<'a> {
    Join(&'a ChannelInfo),
    Speak(&'a ChannelInfo),
    /// Créer ou supprimer des salons.
    ManageChannels,
    /// Expulser une personne ayant ce rôle.
    Kick { target: Role },
}

pub fn allowed(role: Role, action: Action<'_>) -> bool {
    match action {
        Action::Join(channel) => role >= channel.join_role,
        Action::Speak(channel) => role >= channel.speak_role,
        Action::ManageChannels => role == Role::Admin,
        Action::Kick { target } => role == Role::Admin && target < Role::Admin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(join: Role, speak: Role) -> ChannelInfo {
        ChannelInfo {
            id: 1,
            name: "c".into(),
            kind: unisson_protocol::ChannelKind::Voice,
            position: 0,
            join_role: join,
            speak_role: speak,
        }
    }

    #[test]
    fn channel_roles() {
        let c = channel(Role::Guest, Role::Member);
        assert!(allowed(Role::Guest, Action::Join(&c)));
        assert!(!allowed(Role::Guest, Action::Speak(&c)));
        assert!(allowed(Role::Member, Action::Speak(&c)));
        let staff = channel(Role::Admin, Role::Admin);
        assert!(!allowed(Role::Member, Action::Join(&staff)));
        assert!(allowed(Role::Admin, Action::Join(&staff)));
    }

    #[test]
    fn administration() {
        assert!(!allowed(Role::Member, Action::ManageChannels));
        assert!(allowed(Role::Admin, Action::ManageChannels));
        assert!(allowed(Role::Admin, Action::Kick { target: Role::Member }));
        assert!(!allowed(Role::Admin, Action::Kick { target: Role::Admin }));
        assert!(!allowed(Role::Member, Action::Kick { target: Role::Guest }));
    }
}
