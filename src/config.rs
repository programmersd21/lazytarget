use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

// user config is optional by design. missing file: defaults, no drama.
// broken file: also defaults, because a tui that refuses to start over
// one typo gets uninstalled -- but the parse error is parked in
// load_error so main can put "config ignored: ..." in the status bar
// instead of gaslighting the user about why their theme didn't apply.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default = "default_true")]
    pub transparent: bool,
    #[serde(default)]
    pub commands: Vec<CustomCmd>,
    #[serde(skip)]
    pub load_error: Option<String>,
}

// serde wants a fn pointer for `default = ...`, so this little guy
// exists purely to return true.
fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: None,
            transparent: true,
            commands: Vec::new(),
            load_error: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CustomCmd {
    pub name: String,
    pub cmd: String,
    #[serde(default)]
    pub cwd: Option<String>,
}

impl Config {
    // every failure path in here is "return defaults". see the struct
    // comment -- starting the app matters more than the config does.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::from_toml(&raw)
    }

    fn from_toml(raw: &str) -> Self {
        match toml::from_str(raw) {
            Ok(cfg) => cfg,
            Err(e) => Self {
                load_error: Some(e.to_string()),
                ..Self::default()
            },
        }
    }
}

// XDG_CONFIG_HOME wins when it's set (plenty of containers set it),
// otherwise ~/.config. HOME is all we've got on unix here; on windows
// this depends on whatever HOME the shell felt like setting.
fn config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("lazytarget").join("config.toml"));
    }
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("lazytarget")
            .join("config.toml"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_config_falls_back_and_reports() {
        let cfg = Config::from_toml("theme = [");
        assert!(cfg.load_error.is_some());
        assert!(cfg.theme.is_none());
        assert!(cfg.transparent);
    }

    #[test]
    fn valid_config_parses() {
        let cfg = Config::from_toml("theme = \"matugen\"\ntransparent = false\n");
        assert!(cfg.load_error.is_none());
        assert_eq!(cfg.theme.as_deref(), Some("matugen"));
        assert!(!cfg.transparent);
    }
}
