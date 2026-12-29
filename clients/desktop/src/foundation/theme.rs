use gpui::{Rgba, rgb};
use std::cell::Cell;
thread_local! {static DARK: Cell<bool> = const {Cell::new(true)};}
fn tone(light: u32, dark: u32) -> Rgba {
    rgb(if DARK.get() { dark } else { light })
}
pub struct Theme;
impl Theme {
    pub fn dark() -> bool {
        DARK.get()
    }
    pub fn toggle() {
        DARK.set(!DARK.get());
    }
    /// L0: Unified outer shell (app frame, topbar, statusbar, left explorer, right Agent pane).
    pub fn bg_app() -> Rgba {
        tone(0xedf1f7, 0x0e131e)
    }
    pub fn bg_topbar() -> Rgba {
        tone(0xedf1f7, 0x0e131e)
    }
    pub fn bg_panel() -> Rgba {
        tone(0xedf1f7, 0x0e131e)
    }
    pub fn bg_panel_header() -> Rgba {
        tone(0xe5eaf2, 0x111725)
    }
    /// L1: Core canvas & left mode project directory (one step brighter than L0 shell).
    pub fn bg_canvas() -> Rgba {
        tone(0xf7f9fc, 0x151c2c)
    }
    /// L2: Focused mode stage (UI Design stage, Spec stage, inline Inspector — one step brighter than L1).
    pub fn bg_stage() -> Rgba {
        tone(0xffffff, 0x1c2538)
    }
    /// L3: Highlighted input boxes (e.g. Agent composer dock) that stand out cleanly on L0 shell.
    pub fn bg_input() -> Rgba {
        tone(0xffffff, 0x1b2436)
    }
    pub fn bg_card() -> Rgba {
        tone(0xffffff, 0x1c2538)
    }
    pub fn bg_card_header() -> Rgba {
        tone(0xf4f7fb, 0x202b40)
    }
    pub fn bg_hover() -> Rgba {
        tone(0xe5ecf8, 0x26324a)
    }
    pub fn bg_selected() -> Rgba {
        tone(0xe2ecff, 0x233455)
    }
    pub fn bg_popover() -> Rgba {
        tone(0xffffff, 0x182132)
    }
    pub fn border() -> Rgba {
        tone(0xdce3ef, 0x2b3550)
    }
    pub fn border_strong() -> Rgba {
        tone(0xc5d1e5, 0x435270)
    }
    pub fn border_active() -> Rgba {
        tone(0x2563eb, 0x5b8cff)
    }
    pub fn text_primary() -> Rgba {
        tone(0x182235, 0xe8edf7)
    }
    pub fn text_secondary() -> Rgba {
        tone(0x475569, 0xcbd5e1)
    }
    pub fn text_muted() -> Rgba {
        tone(0x5f6f8a, 0x93a0b8)
    }
    pub fn accent_blue() -> Rgba {
        tone(0x2563eb, 0x5b8cff)
    }
    pub fn accent_purple() -> Rgba {
        tone(0x7c3aed, 0xb9a6ff)
    }
    pub fn accent_purple_dim() -> Rgba {
        tone(0xf2edff, 0x332b51)
    }
    pub fn accent_green() -> Rgba {
        tone(0x059669, 0x3ddc97)
    }
    pub fn accent_amber() -> Rgba {
        tone(0xb45309, 0xf5b942)
    }
    pub fn accent_red() -> Rgba {
        tone(0xdc2626, 0xff6b6b)
    }
    pub fn accent_cyan() -> Rgba {
        tone(0x0369a1, 0x7fc7ff)
    }
    pub fn primary_fg() -> Rgba {
        tone(0xffffff, 0x08101f)
    }
    pub fn layer_color(layer: &str) -> Rgba {
        match layer {
            "entry" => tone(0x2563eb, 0x60a5fa),
            "function" => tone(0xe11d48, 0xfb7185),
            "foundation" | "table" => tone(0xd97706, 0xfbbf24),
            "data" => tone(0x059669, 0x34d399),
            "support" | "request" => tone(0x7c3aed, 0xa78bfa),
            "ui" => tone(0xea580c, 0xff9d5c),
            _ => tone(0x64748b, 0x8b93a7),
        }
    }
    pub fn layer_tint(layer: &str) -> Rgba {
        let mut c = Self::layer_color(layer);
        c.a = if DARK.get() { 0.14 } else { 0.08 };
        c
    }
    pub fn layer_lane_bg(layer: &str) -> Rgba {
        let mut c = Self::layer_color(layer);
        c.a = if DARK.get() { 0.08 } else { 0.045 };
        c
    }
    pub fn layer_border(layer: &str) -> Rgba {
        let mut c = Self::layer_color(layer);
        c.a = if DARK.get() { 0.48 } else { 0.36 };
        c
    }
    pub fn layer_label(layer: &str) -> String {
        let role = match layer {
            "entry" => "entry",
            "function" | "core" => "core",
            "foundation" | "table" | "exit" => "exit",
            "support" => "support",
            "data" => "data",
            _ => "unclassified",
        };
        crate::i18n::role_label(role)
    }
}

/// Logical pixel sizes. GPUI applies the display scale at paint time.
pub(crate) mod icon_size {
    pub const INLINE: f32 = 14.;
    pub const TOOLBAR: f32 = 16.;
    pub const PRIMARY: f32 = 18.;
    pub const BUTTON: f32 = 26.;
}

/// Fixed spacing scale (px): 4 (micro) + 8 / 12 / 16 / 24 / 32 / 48.
#[allow(dead_code)]
pub(crate) mod space {
    pub const XS: f32 = 4.;
    pub const SM: f32 = 8.;
    pub const MD: f32 = 12.;
    pub const LG: f32 = 16.;
    pub const XL: f32 = 24.;
    pub const XXL: f32 = 32.;
    pub const HUGE: f32 = 48.;
}

/// Fixed border radius scale (px).
#[allow(dead_code)]
pub(crate) mod radius {
    pub const SM: f32 = 4.;
    pub const MD: f32 = 6.;
    pub const LG: f32 = 8.;
    pub const XL: f32 = 10.;
    pub const MODAL: f32 = 12.;
}

/// Constrained typography scale (px).
#[allow(dead_code)]
pub(crate) mod text_size {
    pub const BODY: f32 = 12.;
    pub const TITLE: f32 = 14.;
}
