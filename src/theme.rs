use ratatui::style::Color;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

// bg is Reset in every builtin theme on purpose: transparent terminal
// is the default look, and opaque mode swaps bg to `surface` in
// by_name(). hardcode a real bg into a builtin and --opaque starts
// lying about which themes support it.
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub surface: Color,
    pub surface_hi: Color,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub border: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
    pub badge_just: Color,
    pub badge_task: Color,
}

pub const THEME_NAMES: &[&str] = &[
    "catppuccin-mocha",
    "rose-pine",
    "gruvbox-dark",
    "tokyo-night",
    "mono-phosphor",
    "pywal",
    "matugen",
];

impl Theme {
    pub fn by_name(name: &str, transparent: bool) -> Self {
        // unknown names (read: typos in the config file) fall through
        // to catppuccin rather than erroring. a config typo shouldn't
        // brick the tui before it even starts; the colours just won't
        // be the ones asked for, and T cycles you onwards.
        let mut t = match name.trim().to_lowercase().as_str() {
            "auto" => Self::matugen().unwrap_or_else(Self::catppuccin_mocha),
            "rose-pine" => Self::rose_pine(),
            "gruvbox-dark" => Self::gruvbox_dark(),
            "tokyo-night" => Self::tokyo_night(),
            "mono-phosphor" => Self::mono_phosphor(),
            "pywal" => Self::pywal().unwrap_or_else(Self::catppuccin_mocha),
            "matugen" => Self::matugen().unwrap_or_else(Self::catppuccin_mocha),
            _ => Self::catppuccin_mocha(),
        };
        if !transparent {
            t.bg = t.surface;
        }
        t
    }

    pub fn next(&self, transparent: bool) -> Self {
        let start = THEME_NAMES
            .iter()
            .position(|&n| n == self.name)
            .unwrap_or(0);
        for offset in 1..=THEME_NAMES.len() {
            let candidate = THEME_NAMES[(start + offset) % THEME_NAMES.len()];
            // pywal/matugen only join the rotation when their cache file
            // actually parses. cycling onto one that silently falls back to
            // catppuccin would make T feel broken in a hard-to-report way.
            if candidate == "matugen" && Self::matugen().is_none() {
                continue;
            }
            if candidate == "pywal" && Self::pywal().is_none() {
                continue;
            }
            return Self::by_name(candidate, transparent);
        }
        Self::by_name("catppuccin-mocha", transparent)
    }

    pub fn catppuccin_mocha() -> Self {
        Self {
            name: "catppuccin-mocha",
            bg: Color::Reset,
            surface: Color::Rgb(30, 30, 46),
            surface_hi: Color::Rgb(49, 50, 68),
            fg: Color::Rgb(205, 214, 244),
            muted: Color::Rgb(108, 112, 134),
            accent: Color::Rgb(137, 180, 250),
            border: Color::Rgb(69, 71, 90),
            ok: Color::Rgb(166, 227, 161),
            warn: Color::Rgb(249, 226, 175),
            err: Color::Rgb(243, 139, 168),
            badge_just: Color::Rgb(203, 166, 247),
            badge_task: Color::Rgb(137, 220, 235),
        }
    }

    pub fn rose_pine() -> Self {
        Self {
            name: "rose-pine",
            bg: Color::Reset,
            surface: Color::Rgb(25, 23, 36),
            surface_hi: Color::Rgb(42, 39, 63),
            fg: Color::Rgb(224, 222, 244),
            muted: Color::Rgb(110, 106, 134),
            accent: Color::Rgb(235, 188, 186),
            border: Color::Rgb(64, 61, 82),
            ok: Color::Rgb(156, 207, 216),
            warn: Color::Rgb(246, 193, 119),
            err: Color::Rgb(235, 111, 146),
            badge_just: Color::Rgb(196, 167, 231),
            badge_task: Color::Rgb(49, 116, 143),
        }
    }

    pub fn gruvbox_dark() -> Self {
        Self {
            name: "gruvbox-dark",
            bg: Color::Reset,
            surface: Color::Rgb(40, 40, 40),
            surface_hi: Color::Rgb(60, 56, 54),
            fg: Color::Rgb(235, 219, 178),
            muted: Color::Rgb(146, 131, 116),
            accent: Color::Rgb(250, 189, 47),
            border: Color::Rgb(80, 73, 69),
            ok: Color::Rgb(184, 187, 38),
            warn: Color::Rgb(250, 189, 47),
            err: Color::Rgb(251, 73, 52),
            badge_just: Color::Rgb(211, 134, 155),
            badge_task: Color::Rgb(131, 165, 152),
        }
    }

    pub fn tokyo_night() -> Self {
        Self {
            name: "tokyo-night",
            bg: Color::Reset,
            surface: Color::Rgb(26, 27, 38),
            surface_hi: Color::Rgb(41, 46, 66),
            fg: Color::Rgb(192, 202, 245),
            muted: Color::Rgb(86, 95, 137),
            accent: Color::Rgb(122, 162, 247),
            border: Color::Rgb(59, 66, 97),
            ok: Color::Rgb(158, 206, 106),
            warn: Color::Rgb(224, 175, 104),
            err: Color::Rgb(247, 118, 142),
            badge_just: Color::Rgb(187, 154, 247),
            badge_task: Color::Rgb(125, 207, 255),
        }
    }

    pub fn mono_phosphor() -> Self {
        Self {
            name: "mono-phosphor",
            bg: Color::Reset,
            surface: Color::Rgb(10, 18, 10),
            surface_hi: Color::Rgb(22, 42, 22),
            fg: Color::Rgb(140, 255, 140),
            muted: Color::Rgb(60, 130, 60),
            accent: Color::Rgb(180, 255, 180),
            border: Color::Rgb(45, 95, 45),
            ok: Color::Rgb(140, 255, 140),
            warn: Color::Rgb(200, 255, 120),
            err: Color::Rgb(255, 120, 120),
            badge_just: Color::Rgb(140, 255, 140),
            badge_task: Color::Rgb(140, 255, 140),
        }
    }

    // wal dumps a flat colors.json: special.background/foreground plus
    // color0..15. we only read the slots we map onto ui roles, and each
    // slot falls back individually -- pywal templates in the wild vary
    // wildly in completeness and one missing slot isn't worth losing
    // the whole theme over.
    pub fn pywal() -> Option<Self> {
        let home = std::env::var("HOME").ok()?;
        let path = PathBuf::from(home)
            .join(".cache")
            .join("wal")
            .join("colors.json");
        let raw = fs::read_to_string(path).ok()?;
        let wal: WalFile = serde_json::from_str(&raw).ok()?;
        let c = &wal.colors;
        Some(Self {
            name: "pywal",
            bg: Color::Reset,
            surface: hex_color(&wal.special.background).unwrap_or(Color::Black),
            surface_hi: hex_color(&c.color8).unwrap_or(Color::DarkGray),
            fg: hex_color(&wal.special.foreground).unwrap_or(Color::White),
            muted: hex_color(&c.color8).unwrap_or(Color::DarkGray),
            accent: hex_color(&c.color4).unwrap_or(Color::Blue),
            border: hex_color(&c.color8).unwrap_or(Color::DarkGray),
            ok: hex_color(&c.color2).unwrap_or(Color::Green),
            warn: hex_color(&c.color3).unwrap_or(Color::Yellow),
            err: hex_color(&c.color1).unwrap_or(Color::Red),
            badge_just: hex_color(&c.color5).unwrap_or(Color::Magenta),
            badge_task: hex_color(&c.color6).unwrap_or(Color::Cyan),
        })
    }

    pub fn matugen() -> Option<Self> {
        let path = matugen_paths().into_iter().find(|p| p.is_file())?;
        let raw = fs::read_to_string(path).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        // matugen output shape depends on the user's template: nested
        // colors.dark/light, flat keys at the top, or values wrapped as
        // {default: {color: "..."}}. pick() below smooths over the
        // variants i've actually seen. an unseen variant degrades to a
        // fallback colour further down, not a crash, which is the deal.
        let map = val
            .get("colors")
            .and_then(|c| c.get("dark").or_else(|| c.get("light")).or(Some(c)))
            .unwrap_or(&val);

        let pick = |k: &str| -> Option<Color> {
            let v = map.get(k)?;
            if let Some(s) = v.as_str() {
                return hex_color(s);
            }
            v.get("default")
                .and_then(|d| d.get("color"))
                .and_then(|c| c.as_str())
                .and_then(hex_color)
        };

        let primary = pick("primary").unwrap_or(Color::Rgb(137, 180, 250));
        let tertiary = pick("tertiary").unwrap_or(primary);
        let secondary = pick("secondary").unwrap_or(primary);

        Some(Self {
            name: "matugen",
            bg: Color::Reset,
            surface: pick("surface_container")
                .or_else(|| pick("surface"))
                .unwrap_or(Color::Rgb(24, 24, 32)),
            surface_hi: pick("surface_container_high")
                .or_else(|| pick("surface_variant"))
                .unwrap_or(Color::Rgb(42, 42, 54)),
            fg: pick("on_surface").unwrap_or(Color::Rgb(220, 220, 230)),
            muted: pick("outline").unwrap_or(Color::Rgb(120, 120, 135)),
            accent: primary,
            border: pick("outline_variant")
                .or_else(|| pick("outline"))
                .unwrap_or(Color::Rgb(70, 70, 85)),
            ok: tertiary,
            warn: secondary,
            err: pick("error").unwrap_or(Color::Rgb(243, 139, 168)),
            badge_just: tertiary,
            badge_task: tertiary,
        })
    }
}

// XDG cache first, then the spots matugen has historically used.
// duplicates are possible when XDG_CACHE_HOME is just ~/.cache again;
// harmless, matugen() takes the first path that actually exists.
pub fn matugen_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        paths.push(PathBuf::from(xdg).join("matugen").join("colors.json"));
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        paths.push(h.join(".cache").join("matugen").join("colors.json"));
        paths.push(h.join(".config").join("matugen").join("colors.json"));
    }
    paths
}

// serde fails the whole WalFile if any required field is missing, so
// pywal() treats an unparseable file as "no theme" instead of trying
// to salvage half a palette out of it. a half palette looks worse.
#[derive(Deserialize)]
struct WalFile {
    special: WalSpecial,
    colors: WalColors,
}

#[derive(Deserialize)]
struct WalSpecial {
    background: String,
    foreground: String,
}

#[derive(Deserialize)]
struct WalColors {
    color1: String,
    color2: String,
    color3: String,
    color4: String,
    color5: String,
    color6: String,
    color8: String,
}

// #rrggbb -> ratatui rgb. returns None on anything malformed; callers
// all have per-slot fallbacks so None is a normal outcome here.
fn hex_color(s: &str) -> Option<Color> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    // get() instead of [0..2] indexing. a 6-byte string of multibyte
    // chars passes the len check and then panics slicing mid-char.
    // wal/matugen files are user-controlled-ish, so don't trust them.
    let r = u8::from_str_radix(h.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(h.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(h.get(4..6)?, 16).ok()?;
    Some(Color::Rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_color_parses_valid() {
        assert_eq!(hex_color("#FF8000"), Some(Color::Rgb(255, 128, 0)));
        assert_eq!(hex_color("#ff8000"), Some(Color::Rgb(255, 128, 0)));
    }

    #[test]
    fn hex_color_rejects_malformed_without_panicking() {
        assert_eq!(hex_color("FF8000"), None);
        assert_eq!(hex_color("#FFF"), None);
        assert_eq!(hex_color("#GGGGGG"), None);
        // 6 bytes but the slices below would split a char pre-fix.
        assert_eq!(hex_color("#a\u{00e9}abc"), None);
    }
}
