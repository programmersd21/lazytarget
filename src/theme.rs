use ratatui::style::Color;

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
];

impl Theme {
    pub fn by_name(name: &str, transparent: bool) -> Self {
        // unknown names (typos in the config file) fall through to
        // catppuccin rather than erroring before the tui even starts.
        let mut t = match name.trim().to_lowercase().as_str() {
            "rose-pine" => Self::rose_pine(),
            "gruvbox-dark" => Self::gruvbox_dark(),
            "tokyo-night" => Self::tokyo_night(),
            "mono-phosphor" => Self::mono_phosphor(),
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
        Self::by_name(THEME_NAMES[(start + 1) % THEME_NAMES.len()], transparent)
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

}
