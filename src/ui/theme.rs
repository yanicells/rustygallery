use std::cell::Cell;

use gpui::WindowAppearance;

/// Named colors for chrome. Surfaces read `Theme::current()` after render sets it.
///
/// The Browse tokens (`side` … `ring_hover`) follow the design mockups and are
/// `0xRRGGBBAA` values for `gpui::rgba`. The older `0xRRGGBB` tokens below them
/// serve the Stage and overlays until those areas move to the new tokens.
#[derive(Clone, Copy)]
pub struct Theme {
    /// Sidebar surface.
    pub side: u32,
    /// Raised cards: folder tiles, menus' inner rows, unreadable tiles.
    pub panel: u32,
    /// The lit segment in a segmented control.
    pub raise: u32,
    /// Hairlines between regions.
    pub line: u32,
    /// Stronger hairlines: menu borders, field borders, digit badges.
    pub line2: u32,
    pub tx: u32,
    pub tx2: u32,
    pub tx3: u32,
    /// The accent: the lit row's icon, selection, focus of a menu row.
    pub sel: u32,
    /// Accent wash behind selected tiles and tokens.
    pub selbg: u32,
    /// The one lit sidebar row.
    pub rowsel: u32,
    /// Row and button hover wash.
    pub hover: u32,
    pub field: u32,
    /// A tile whose thumbnail hasn't arrived.
    pub ph: u32,
    /// Menus and popovers.
    pub sheet: u32,
    /// Pointer-hover ring on tiles (D7).
    pub ring_hover: u32,

    pub bg: u32,
    pub surface: u32,
    pub tile_media: u32,
    pub border: u32,
    pub text: u32,
    pub text_muted: u32,
    pub text_dim: u32,
    pub text_faint: u32,
    pub text_hint: u32,
    pub accent: u32,
    pub accent_soft: u32,
    pub btn: u32,
    pub btn_active: u32,
    pub btn_hover: u32,
    pub btn_text: u32,
    pub row_active: u32,
    pub prominent: u32,
    pub prominent_text: u32,
    pub prominent_hover: u32,
    pub lightbox: u32,
    pub on_accent: u32,
}

/// Star badge amber, the same in both themes.
pub const STAR: u32 = 0xffb224ff;
/// Floating pills: near-black with a hairline, the same in both themes.
pub const PILL: u32 = 0x18181ceb;
pub const PILL_LINE: u32 = 0xffffff1f;

thread_local! {
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::DARK) };
}

impl Theme {
    pub const DARK: Self = Self {
        side: 0x1b1b1eff,
        panel: 0x222226ff,
        raise: 0x38383eff,
        line: 0xffffff13,
        line2: 0xffffff24,
        tx: 0xececefff,
        tx2: 0xa3a3abff,
        tx3: 0x6d6d76ff,
        sel: 0x0a84ffff,
        selbg: 0x0a84ff3d,
        rowsel: 0xffffff1a,
        hover: 0xffffff0f,
        field: 0x1f1f23ff,
        ph: 0x1f1f23ff,
        sheet: 0x232327ff,
        ring_hover: 0xffffff6b,

        bg: 0x141416,
        surface: 0x1b1b1e,
        tile_media: 0x1f1f23,
        border: 0x28282c,
        text: 0xececef,
        text_muted: 0xa3a3ab,
        text_dim: 0x8a8a92,
        text_faint: 0x6d6d76,
        text_hint: 0x5a5a62,
        accent: 0xf0f0f0,
        accent_soft: 0xd0d0d0,
        btn: 0x2e2e33,
        btn_active: 0x3a3a40,
        btn_hover: 0x34343a,
        btn_text: 0xc8c8cc,
        row_active: 0x2e2e33,
        prominent: 0x0a84ff,
        prominent_text: 0xffffff,
        prominent_hover: 0x3d9bff,
        lightbox: 0x0a0a0a,
        on_accent: 0xffffff,
    };

    pub const LIGHT: Self = Self {
        side: 0xf3f3f5ff,
        panel: 0xffffffff,
        raise: 0xffffffff,
        line: 0x00000016,
        line2: 0x00000026,
        tx: 0x1d1d1fff,
        tx2: 0x5f5f67ff,
        tx3: 0x9a9aa2ff,
        sel: 0x007affff,
        selbg: 0x007aff24,
        rowsel: 0x00000013,
        hover: 0x0000000b,
        field: 0xffffffff,
        ph: 0xececefff,
        sheet: 0xf6f6f7ff,
        ring_hover: 0x00000052,

        bg: 0xffffff,
        surface: 0xf3f3f5,
        tile_media: 0xececef,
        border: 0xe0e0e3,
        text: 0x1d1d1f,
        text_muted: 0x5f5f67,
        text_dim: 0x6a6a72,
        text_faint: 0x9a9aa2,
        text_hint: 0xa8a8b0,
        accent: 0x1d1d1f,
        accent_soft: 0x3a3a3e,
        btn: 0xffffff,
        btn_active: 0xe4e4e8,
        btn_hover: 0xececf0,
        btn_text: 0x2a2a2e,
        row_active: 0xe4e4e8,
        prominent: 0x007aff,
        prominent_text: 0xffffff,
        prominent_hover: 0x2b8cff,
        lightbox: 0xf7f7f4,
        on_accent: 0x1d1d1f,
    };

    pub fn resolve(pref: &str, appearance: WindowAppearance) -> Self {
        match pref {
            "light" => Self::LIGHT,
            "system"
                if matches!(
                    appearance,
                    WindowAppearance::Light | WindowAppearance::VibrantLight
                ) =>
            {
                Self::LIGHT
            }
            _ => Self::DARK,
        }
    }

    pub fn set_current(theme: Self) {
        CURRENT.set(theme);
    }

    pub fn current() -> Self {
        CURRENT.get()
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;
    use gpui::WindowAppearance;

    #[test]
    fn resolve_follows_pref_then_system() {
        assert_eq!(
            Theme::resolve("light", WindowAppearance::Dark).bg,
            Theme::LIGHT.bg
        );
        assert_eq!(
            Theme::resolve("system", WindowAppearance::Light).bg,
            Theme::LIGHT.bg
        );
        assert_eq!(
            Theme::resolve("system", WindowAppearance::Dark).bg,
            Theme::DARK.bg
        );
        assert_eq!(
            Theme::resolve("dark", WindowAppearance::Light).bg,
            Theme::DARK.bg
        );
    }
}
