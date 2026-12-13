use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::media::default_ignore_list;

#[derive(Clone)]
pub struct Prefs {
    pub recents: Vec<PathBuf>,
    pub saved: Vec<PathBuf>,
    pub flat_mode: bool,
    pub seen_open: bool,
    pub tile_size: f32,
    pub sort: String,
    pub sort_desc: bool,
    pub window: Option<(f32, f32, f32, f32)>,
    pub ignore: Vec<String>,
    pub theme: String,
    pub video_inline: bool,
    pub favorites: Vec<PathBuf>,
    /// Sidebar width in points; `None` is the 216 pt default.
    pub sidebar_width: Option<f32>,
    pub sidebar_hidden: bool,
    /// The folder Browse showed last, restored at launch when still in the library.
    pub last_view: Option<PathBuf>,
    /// Player audio level in [0.0, 1.0], persisted across sessions (§7).
    pub video_volume: f32,
    /// Player mute state, persisted across sessions (§7).
    pub video_muted: bool,
    /// Persisted resume points `(path, position, duration)` for clips > 2 min, newest first.
    pub video_positions: Vec<(PathBuf, f64, f64)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            recents: Vec::new(),
            saved: Vec::new(),
            flat_mode: false,
            seen_open: false,
            tile_size: 160.0,
            sort: "name".into(),
            sort_desc: false,
            window: None,
            ignore: default_ignore_list(),
            theme: "dark".into(),
            video_inline: true,
            favorites: Vec::new(),
            sidebar_width: None,
            sidebar_hidden: false,
            last_view: None,
            video_volume: 1.0,
            video_muted: false,
            video_positions: Vec::new(),
        }
    }
}

impl Prefs {
    /// Where prefs, keys.txt and the counts cache live. `GALLERY_SUPPORT_DIR`
    /// overrides it so test runs never touch the owner's real settings.
    pub(crate) fn support_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("GALLERY_SUPPORT_DIR").filter(|d| !d.is_empty()) {
            return PathBuf::from(dir);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("rusty-gallery");
        }
        std::env::temp_dir().join("rusty-gallery")
    }

    pub(crate) fn path() -> PathBuf {
        Self::support_dir().join("prefs.txt")
    }

    pub fn load() -> Self {
        let Ok(text) = fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        let mut section = "";
        let mut saw_ignore = false;
        let mut win_x = None;
        let mut win_y = None;
        let mut win_w = None;
        let mut win_h = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line;
                continue;
            }
            match section {
                "[recents]" => prefs.recents.push(PathBuf::from(line)),
                "[saved]" => prefs.saved.push(PathBuf::from(line)),
                "[flags]" => match line {
                    "flat=1" => prefs.flat_mode = true,
                    "flat=0" => prefs.flat_mode = false,
                    "seen_open=1" => prefs.seen_open = true,
                    _ => {
                        if let Some(value) = line.strip_prefix("density=") {
                            prefs.tile_size = parse_tile_size(value);
                        } else if let Some(value) = line.strip_prefix("sort=") {
                            prefs.sort = value.to_string();
                        } else if line == "sort_desc=1" {
                            prefs.sort_desc = true;
                        } else if let Some(value) = line.strip_prefix("theme=") {
                            prefs.theme = value.to_string();
                        } else if line == "video_inline=0" {
                            prefs.video_inline = false;
                        } else if line == "video_inline=1" {
                            prefs.video_inline = true;
                        } else if let Some(value) = line.strip_prefix("sidebar_width=") {
                            prefs.sidebar_width =
                                value.parse().ok().filter(|w: &f32| w.is_finite());
                        } else if line == "sidebar_hidden=1" {
                            prefs.sidebar_hidden = true;
                        } else if let Some(value) = line.strip_prefix("last_view=") {
                            prefs.last_view = Some(PathBuf::from(value));
                        } else if let Some(value) = line.strip_prefix("video_volume=") {
                            if let Ok(v) = value.parse::<f32>() {
                                if v.is_finite() {
                                    prefs.video_volume = v.clamp(0.0, 1.0);
                                }
                            }
                        } else if line == "video_muted=1" {
                            prefs.video_muted = true;
                        } else if line == "video_muted=0" {
                            prefs.video_muted = false;
                        }
                    }
                },
                "[favorites]" => prefs.favorites.push(PathBuf::from(line)),
                "[video_positions]" => {
                    let mut parts = line.splitn(3, '\t');
                    if let (Some(pos), Some(dur), Some(path)) =
                        (parts.next(), parts.next(), parts.next())
                    {
                        if let (Ok(pos), Ok(dur)) = (pos.parse::<f64>(), dur.parse::<f64>()) {
                            if pos.is_finite() && dur.is_finite() && pos > 0.0 && dur > 0.0 {
                                prefs.video_positions.push((PathBuf::from(path), pos, dur));
                            }
                        }
                    }
                }
                "[ignore]" => {
                    if !saw_ignore {
                        prefs.ignore.clear();
                        saw_ignore = true;
                    }
                    if !line.is_empty() {
                        prefs.ignore.push(line.to_string());
                    }
                }
                "[window]" => {
                    if let Some(value) = line.strip_prefix("x=") {
                        win_x = value.parse().ok();
                    } else if let Some(value) = line.strip_prefix("y=") {
                        win_y = value.parse().ok();
                    } else if let Some(value) = line.strip_prefix("w=") {
                        win_w = value.parse().ok();
                    } else if let Some(value) = line.strip_prefix("h=") {
                        win_h = value.parse().ok();
                    }
                }
                _ => {}
            }
        }
        if !prefs.recents.is_empty() {
            prefs.seen_open = true;
        }
        if let (Some(x), Some(y), Some(w), Some(h)) = (win_x, win_y, win_w, win_h) {
            prefs.window = Self::valid_window(x, y, w, h);
        }
        prefs
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, self.serialize());
    }

    fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("[flags]\n");
        out.push_str(if self.flat_mode {
            "flat=1\n"
        } else {
            "flat=0\n"
        });
        if self.seen_open {
            out.push_str("seen_open=1\n");
        }
        out.push_str(&format!("density={}\n", self.tile_size));
        out.push_str("sort=");
        out.push_str(&self.sort);
        out.push('\n');
        if self.sort_desc {
            out.push_str("sort_desc=1\n");
        }
        out.push_str("theme=");
        out.push_str(&self.theme);
        out.push('\n');
        out.push_str(if self.video_inline {
            "video_inline=1\n"
        } else {
            "video_inline=0\n"
        });
        if let Some(width) = self.sidebar_width {
            out.push_str(&format!("sidebar_width={width}\n"));
        }
        if self.sidebar_hidden {
            out.push_str("sidebar_hidden=1\n");
        }
        if let Some(path) = &self.last_view {
            out.push_str("last_view=");
            out.push_str(&path.to_string_lossy());
            out.push('\n');
        }
        out.push_str(&format!(
            "video_volume={:.3}\n",
            self.video_volume.clamp(0.0, 1.0)
        ));
        if self.video_muted {
            out.push_str("video_muted=1\n");
        }
        if let Some((x, y, w, h)) = self.window {
            out.push_str("\n[window]\n");
            out.push_str(&format!("x={x}\ny={y}\nw={w}\nh={h}\n"));
        }
        out.push_str("\n[recents]\n");
        for p in self.recents.iter().take(12) {
            out.push_str(&p.to_string_lossy());
            out.push('\n');
        }
        out.push_str("\n[saved]\n");
        for p in &self.saved {
            out.push_str(&p.to_string_lossy());
            out.push('\n');
        }
        out.push_str("\n[ignore]\n");
        for name in &self.ignore {
            out.push_str(name);
            out.push('\n');
        }
        out.push_str("\n[favorites]\n");
        for p in &self.favorites {
            out.push_str(&p.to_string_lossy());
            out.push('\n');
        }
        if !self.video_positions.is_empty() {
            out.push_str("\n[video_positions]\n");
            for (path, pos, dur) in self.video_positions.iter().take(200) {
                out.push_str(&format!("{pos:.2}\t{dur:.2}\t{}\n", path.to_string_lossy()));
            }
        }
        out
    }

    pub fn touch_recent(&mut self, folder: &Path) {
        let folder = folder.to_path_buf();
        self.recents.retain(|p| p != &folder);
        self.recents.insert(0, folder);
        self.recents.truncate(12);
        self.save();
    }

    pub fn is_saved(&self, folder: &Path) -> bool {
        self.saved.iter().any(|p| p == folder)
    }

    pub fn mark_opened(&mut self) {
        if self.seen_open {
            return;
        }
        self.seen_open = true;
        self.save();
    }

    pub fn valid_window(x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
        if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
            return None;
        }
        if w < 400.0 || h < 300.0 {
            return None;
        }
        Some((x, y, w, h))
    }

    pub fn set_window(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some(next) = Self::valid_window(x.round(), y.round(), w.round(), h.round()) else {
            return false;
        };
        if self.window == Some(next) {
            return false;
        }
        self.window = Some(next);
        true
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite(&mut self, path: &Path) {
        if self.is_favorite(path) {
            self.favorites.retain(|p| p != path);
        } else {
            self.favorites.insert(0, path.to_path_buf());
        }
        self.save();
    }

    pub fn cycle_theme(&mut self) {
        self.theme = match self.theme.as_str() {
            "dark" => "light".into(),
            "light" => "system".into(),
            _ => "dark".into(),
        };
        self.save();
    }
}

fn parse_tile_size(value: &str) -> f32 {
    match value {
        "small" => 120.0,
        "medium" => 160.0,
        "large" => 248.0,
        other => other
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map_or(160.0, |v| v.clamp(64.0, 4096.0)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Prefs;

    #[test]
    fn unavailable_paths_survive_preference_changes() {
        let text = "[recents]\n/Volumes/Disconnected/photos\n[saved]\n/Volumes/Disconnected/library\n[favorites]\n/Volumes/Disconnected/photo.jpg\n";
        let mut prefs = Prefs::parse(text);
        assert_eq!(prefs.recents.len(), 1);
        assert_eq!(prefs.saved.len(), 1);
        assert_eq!(prefs.favorites.len(), 1);
        prefs.theme = "light".into();
        let restored = Prefs::parse(&prefs.serialize());
        assert_eq!(restored.recents, prefs.recents);
        assert_eq!(restored.saved, prefs.saved);
        assert_eq!(restored.favorites, prefs.favorites);
        assert_eq!(restored.theme, "light");
    }

    #[test]
    fn sidebar_and_last_view_round_trip() {
        let prefs = Prefs {
            sidebar_width: Some(260.0),
            sidebar_hidden: true,
            last_view: Some("/Photos/Trips".into()),
            ..Prefs::default()
        };
        let restored = Prefs::parse(&prefs.serialize());
        assert_eq!(restored.sidebar_width, Some(260.0));
        assert!(restored.sidebar_hidden);
        assert_eq!(restored.last_view, prefs.last_view);
        assert_eq!(Prefs::parse("").sidebar_width, None);
    }

    #[test]
    fn video_audio_prefs_round_trip_and_clamp() {
        let prefs = Prefs {
            video_volume: 0.65,
            video_muted: true,
            ..Prefs::default()
        };
        let restored = Prefs::parse(&prefs.serialize());
        assert!((restored.video_volume - 0.65).abs() < 0.002);
        assert!(restored.video_muted);

        let clamped = Prefs::parse("[flags]\nvideo_volume=2.5\n");
        assert_eq!(clamped.video_volume, 1.0);
        let invalid = Prefs::parse("[flags]\nvideo_volume=NaN\n");
        assert_eq!(invalid.video_volume, 1.0);
    }

    #[test]
    fn video_positions_round_trip_with_spaces_in_paths() {
        let prefs = Prefs {
            video_positions: vec![
                (
                    PathBuf::from("/Photos/My Trip/harbor dusk.mov"),
                    64.25,
                    188.0,
                ),
                (PathBuf::from("/Photos/talk.mp4"), 300.5, 600.0),
            ],
            ..Prefs::default()
        };
        let restored = Prefs::parse(&prefs.serialize());
        assert_eq!(restored.video_positions, prefs.video_positions);
    }

    #[test]
    fn rejects_tiny_or_invalid_window() {
        assert!(Prefs::valid_window(10.0, 10.0, 100.0, 100.0).is_none());
        assert!(Prefs::valid_window(f32::NAN, 10.0, 800.0, 600.0).is_none());
        assert_eq!(
            Prefs::valid_window(12.0, 40.0, 1200.0, 800.0),
            Some((12.0, 40.0, 1200.0, 800.0))
        );
    }

    #[test]
    fn tile_size_migrates_legacy_density_and_round_trips() {
        assert_eq!(Prefs::parse("[flags]\ndensity=small\n").tile_size, 120.0);
        assert_eq!(Prefs::parse("[flags]\ndensity=medium\n").tile_size, 160.0);
        assert_eq!(Prefs::parse("[flags]\ndensity=large\n").tile_size, 248.0);
        assert_eq!(Prefs::parse("[flags]\ndensity=bogus\n").tile_size, 160.0);
        assert_eq!(Prefs::parse("[flags]\ndensity=NaN\n").tile_size, 160.0);
        assert_eq!(Prefs::parse("[flags]\ndensity=20\n").tile_size, 64.0);

        let prefs = Prefs {
            tile_size: 215.5,
            ..Prefs::default()
        };
        let restored = Prefs::parse(&prefs.serialize());
        assert_eq!(restored.tile_size, 215.5);
    }
}
