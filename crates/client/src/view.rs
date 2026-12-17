use serde::Serialize;
use unisson_protocol::{ChannelId, ChannelInfo, Role, ServerMessage, SessionId, UserInfo, Welcome};

/// Vue locale de l'état du serveur, tenue à jour par [`ServerView::apply`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct ServerView {
    pub session: SessionId,
    pub server_name: String,
    pub motd: String,
    pub role: Option<Role>,
    pub max_bitrate: u32,
    pub channels: Vec<ChannelInfo>,
    pub users: Vec<UserInfo>,
}

impl ServerView {
    pub fn from_welcome(w: &Welcome) -> Self {
        let mut view = Self {
            session: w.session,
            server_name: w.server_name.clone(),
            motd: w.motd.clone(),
            role: Some(w.role),
            max_bitrate: w.max_bitrate,
            channels: w.channels.clone(),
            users: w.users.clone(),
        };
        view.sort();
        view
    }

    fn sort(&mut self) {
        self.channels.sort_by_key(|c| (c.position, c.id));
        self.users
            .sort_by(|a, b| a.username.to_lowercase().cmp(&b.username.to_lowercase()));
    }

    /// Applique un message serveur. Renvoie `true` si l'état a changé.
    pub fn apply(&mut self, msg: &ServerMessage) -> bool {
        match msg {
            ServerMessage::ChannelCreated { channel } => {
                self.channels.retain(|c| c.id != channel.id);
                self.channels.push(channel.clone());
            }
            ServerMessage::ChannelDeleted { channel } => {
                self.channels.retain(|c| c.id != *channel);
                for u in &mut self.users {
                    if u.channel == Some(*channel) {
                        u.channel = None;
                    }
                }
            }
            ServerMessage::UserConnected { user } => {
                self.users.retain(|u| u.session != user.session);
                self.users.push(user.clone());
            }
            ServerMessage::UserDisconnected { session } => {
                self.users.retain(|u| u.session != *session);
            }
            ServerMessage::UserMoved { session, channel } => match self.user_mut(*session) {
                Some(u) => u.channel = *channel,
                None => return false,
            },
            ServerMessage::UserState {
                session,
                self_muted,
                self_deafened,
            } => match self.user_mut(*session) {
                Some(u) => {
                    u.self_muted = *self_muted;
                    u.self_deafened = *self_deafened;
                }
                None => return false,
            },
            _ => return false,
        }
        self.sort();
        true
    }

    fn user_mut(&mut self, session: SessionId) -> Option<&mut UserInfo> {
        self.users.iter_mut().find(|u| u.session == session)
    }

    pub fn user(&self, session: SessionId) -> Option<&UserInfo> {
        self.users.iter().find(|u| u.session == session)
    }

    pub fn me(&self) -> Option<&UserInfo> {
        self.user(self.session)
    }

    pub fn my_channel(&self) -> Option<ChannelId> {
        self.me().and_then(|u| u.channel)
    }

    pub fn channel(&self, id: ChannelId) -> Option<&ChannelInfo> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn channel_by_name(&self, name: &str) -> Option<&ChannelInfo> {
        self.channels
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// Peut-on parler dans le salon actuel ?
    pub fn can_speak(&self) -> bool {
        match (self.role, self.my_channel().and_then(|c| self.channel(c))) {
            (Some(role), Some(channel)) => role >= channel.speak_role,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(session: SessionId, name: &str) -> UserInfo {
        UserInfo {
            session,
            username: name.into(),
            role: Role::Member,
            channel: None,
            self_muted: false,
            self_deafened: false,
        }
    }

    #[test]
    fn applies_updates() {
        let mut view = ServerView::from_welcome(&Welcome {
            session: 1,
            server_name: "s".into(),
            motd: String::new(),
            role: Role::Member,
            token: None,
            max_bitrate: 64_000,
            channels: vec![ChannelInfo {
                id: 10,
                name: "Général".into(),
                kind: unisson_protocol::ChannelKind::Voice,
                position: 0,
                join_role: Role::Guest,
                speak_role: Role::Member,
            }],
            users: vec![user(1, "me")],
        });
        assert!(!view.can_speak());
        assert!(view.apply(&ServerMessage::UserMoved { session: 1, channel: Some(10) }));
        assert!(view.can_speak());
        assert!(view.apply(&ServerMessage::UserConnected { user: user(2, "Bob") }));
        assert_eq!(view.users[0].username, "Bob");
        assert!(view.apply(&ServerMessage::ChannelDeleted { channel: 10 }));
        assert_eq!(view.my_channel(), None);
        assert!(view.apply(&ServerMessage::UserDisconnected { session: 2 }));
        assert_eq!(view.users.len(), 1);
        assert!(!view.apply(&ServerMessage::Pong { nonce: 1 }));
    }
}
