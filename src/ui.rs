mod button;
mod icon;
mod menu;
mod text;
mod theme;
mod tooltip;

pub use button::{btn, icon_button, seg, seg_disabled, segmented};
pub use icon::{icon, Assets, Icon};
pub use menu::{menu_header, menu_item, menu_panel, menu_separator, pill};
pub use text::{fit, line_break, text_width};
pub use theme::{Theme, STAR};
pub use tooltip::text_tooltip;

/// Sidebar width by default and its drag range (D2).
pub const SIDEBAR_W: f32 = 216.0;
pub const SIDEBAR_MIN: f32 = 180.0;
pub const SIDEBAR_MAX: f32 = 360.0;
/// Below this window width the sidebar auto-hides (D2).
pub const SIDEBAR_AUTOHIDE: f32 = 1000.0;
/// The one Browse titlebar height.
pub const TITLEBAR_H: f32 = 52.0;
