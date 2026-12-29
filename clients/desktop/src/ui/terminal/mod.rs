pub mod session;
pub mod view;

use gpui::{App, Keystroke};
pub use view::TerminalView;

#[derive(Clone)]
pub enum TerminalLabel {
    Project(String),
    Workspace(Option<String>),
    Default,
}

impl TerminalLabel {
    pub fn display(&self) -> String {
        match self {
            Self::Project(name) => name.clone(),
            Self::Workspace(Some(name)) => crate::i18n::t_with("panel-workspace", &[("value", name.clone())]),
            Self::Workspace(None) => crate::i18n::t("panel-root"),
            Self::Default => crate::i18n::t("chrome-terminal"),
        }
    }
}

pub fn install(_cx: &mut App) {}

/// Matches Ctrl+Shift+` (and Cmd+Shift+` on macOS), accounting for Windows/IME
/// normalizing Shift+` to `~` (or full-width `～`/`·`).
pub fn is_toggle_bottom_panel_keystroke(k: &Keystroke) -> bool {
    let primary = k.modifiers.control || k.modifiers.platform;
    if !primary || k.modifiers.alt {
        return false;
    }
    let key = k.key.as_str();
    let kc = k.key_char.as_deref();
    key == "~"
        || (k.modifiers.shift && matches!(key, "`" | "·" | "～" | "quoteleft" | "grave"))
        || matches!(kc, Some("~" | "～"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    #[test]
    fn matches_ctrl_shift_backtick_variants() {
        let mut ctrl_shift = Modifiers::default();
        ctrl_shift.control = true;
        ctrl_shift.shift = true;

        let mut ctrl_only = Modifiers::default();
        ctrl_only.control = true;

        assert!(is_toggle_bottom_panel_keystroke(&Keystroke {
            modifiers: ctrl_shift,
            key: "`".into(),
            key_char: None,
        }));
        assert!(is_toggle_bottom_panel_keystroke(&Keystroke {
            modifiers: ctrl_only,
            key: "~".into(),
            key_char: Some("~".into()),
        }));
        assert!(is_toggle_bottom_panel_keystroke(&Keystroke {
            modifiers: ctrl_shift,
            key: "·".into(),
            key_char: Some("～".into()),
        }));
        assert!(!is_toggle_bottom_panel_keystroke(&Keystroke {
            modifiers: ctrl_only,
            key: "`".into(),
            key_char: Some("`".into()),
        }));
    }
}
