//! Push-to-talk global.
//!
//! L'état du clavier et de la souris est interrogé toutes les 10 ms sans
//! intercepter la touche : elle reste utilisable dans le jeu, même quand la
//! fenêtre de Unisson n'a pas le focus.

use device_query::{DeviceQuery, DeviceState, Keycode};
use parking_lot::Mutex;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use unisson_audio::Controls;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Key(Keycode),
    /// Bouton de souris (numérotation 1 = gauche, 4/5 = boutons latéraux).
    Mouse(usize),
}

/// Convertit un `KeyboardEvent.code` du navigateur (ou `MouseN`) en raccourci.
pub fn parse_binding(code: &str) -> Option<Binding> {
    if let Some(n) = code.strip_prefix("Mouse") {
        return n.parse().ok().filter(|n| *n >= 3).map(Binding::Mouse);
    }
    let name = if let Some(letter) = code.strip_prefix("Key") {
        letter.to_string()
    } else if let Some(digit) = code.strip_prefix("Digit") {
        format!("Key{digit}")
    } else {
        match code {
            "ControlLeft" => "LControl",
            "ControlRight" => "RControl",
            "ShiftLeft" => "LShift",
            "ShiftRight" => "RShift",
            "AltLeft" => "LAlt",
            "AltRight" => "RAlt",
            "MetaLeft" | "OSLeft" => "LMeta",
            "MetaRight" | "OSRight" => "RMeta",
            "ArrowUp" => "Up",
            "ArrowDown" => "Down",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "Backquote" => "Grave",
            "BracketLeft" => "LeftBracket",
            "BracketRight" => "RightBracket",
            "Backslash" | "IntlBackslash" => "BackSlash",
            "Quote" => "Apostrophe",
            "Period" => "Dot",
            "Equal" => "Equal",
            "NumpadEnter" => "NumpadEnter",
            other => other,
        }
        .to_string()
    };
    Keycode::from_str(&name).ok().map(Binding::Key)
}

pub struct PushToTalk {
    binding: Arc<Mutex<Option<Binding>>>,
    enabled: Arc<AtomicBool>,
    available: Arc<AtomicBool>,
}

impl PushToTalk {
    pub fn spawn(controls: Arc<Controls>) -> Self {
        let binding = Arc::new(Mutex::new(None));
        let enabled = Arc::new(AtomicBool::new(false));
        let available = Arc::new(AtomicBool::new(true));
        let (b, e, a) = (binding.clone(), enabled.clone(), available.clone());
        let _ = std::thread::Builder::new()
            .name("unisson-ptt".into())
            .spawn(move || {
                let Some(state) = DeviceState::checked_new() else {
                    tracing::warn!("lecture du clavier indisponible : push-to-talk global désactivé");
                    a.store(false, Ordering::Relaxed);
                    return;
                };
                let mut was_pressed = false;
                loop {
                    let pressed = if e.load(Ordering::Relaxed) {
                        match *b.lock() {
                            Some(Binding::Key(k)) => state.get_keys().contains(&k),
                            Some(Binding::Mouse(n)) => state
                                .get_mouse()
                                .button_pressed
                                .get(n)
                                .copied()
                                .unwrap_or(false),
                            None => false,
                        }
                    } else {
                        false
                    };
                    if pressed != was_pressed {
                        controls.set_ptt_pressed(pressed);
                        was_pressed = pressed;
                    }
                    std::thread::sleep(if e.load(Ordering::Relaxed) {
                        Duration::from_millis(10)
                    } else {
                        Duration::from_millis(200)
                    });
                }
            });
        Self {
            binding,
            enabled,
            available,
        }
    }

    pub fn configure(&self, enabled: bool, code: &str) {
        *self.binding.lock() = parse_binding(code);
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_browser_codes() {
        assert_eq!(parse_binding("KeyV"), Some(Binding::Key(Keycode::V)));
        assert_eq!(parse_binding("Digit4"), Some(Binding::Key(Keycode::Key4)));
        assert_eq!(parse_binding("F13"), Some(Binding::Key(Keycode::F13)));
        assert_eq!(parse_binding("ControlLeft"), Some(Binding::Key(Keycode::LControl)));
        assert_eq!(parse_binding("Backquote"), Some(Binding::Key(Keycode::Grave)));
        assert_eq!(parse_binding("CapsLock"), Some(Binding::Key(Keycode::CapsLock)));
        assert_eq!(parse_binding("Numpad5"), Some(Binding::Key(Keycode::Numpad5)));
        assert_eq!(parse_binding("Mouse4"), Some(Binding::Mouse(4)));
        assert_eq!(parse_binding("Mouse1"), None, "le clic gauche n'est pas un raccourci raisonnable");
        assert_eq!(parse_binding("Unknown"), None);
    }
}
