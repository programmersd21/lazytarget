use super::{Provider, Target};
use std::path::Path;

pub fn parse_cargo_toml(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let Ok(val) = toml::from_str::<toml::Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    // cargo has no named targets for check/test/build, so we invent rows
    // to keep a plain crate from showing an empty list. `run` only
    // appears when src/main.rs exists because `cargo run` on a library
    // crate just errors, and a row that always errors is worse than none.
    if val.get("package").is_some() {
        out.push(Target {
            name: "check".to_string(),
            cmd: "cargo check".to_string(),
            provider: Provider::Cargo,
            file: file.to_path_buf(),
            line: 1,
            cwd: cwd.to_path_buf(),
            recipe: "cargo check".to_string(),
        });
        out.push(Target {
            name: "test".to_string(),
            cmd: "cargo test".to_string(),
            provider: Provider::Cargo,
            file: file.to_path_buf(),
            line: 1,
            cwd: cwd.to_path_buf(),
            recipe: "cargo test".to_string(),
        });
        out.push(Target {
            name: "build".to_string(),
            cmd: "cargo build".to_string(),
            provider: Provider::Cargo,
            file: file.to_path_buf(),
            line: 1,
            cwd: cwd.to_path_buf(),
            recipe: "cargo build".to_string(),
        });
        if cwd.join("src").join("main.rs").is_file() {
            out.push(Target {
                name: "run".to_string(),
                cmd: "cargo run".to_string(),
                provider: Provider::Cargo,
                file: file.to_path_buf(),
                line: 1,
                cwd: cwd.to_path_buf(),
                recipe: "cargo run".to_string(),
            });
        }
    }

    if let Some(bins) = val.get("bin").and_then(|b| b.as_array()) {
        for bin in bins {
            if let Some(name) = bin.get("name").and_then(|n| n.as_str()) {
                let line = find_bin_name_line(raw, name).unwrap_or(1);
                out.push(Target {
                    name: format!("bin:{}", name),
                    cmd: format!("cargo run --bin {}", name),
                    provider: Provider::Cargo,
                    file: file.to_path_buf(),
                    line,
                    cwd: cwd.to_path_buf(),
                    recipe: format!("cargo run --bin {}", name),
                });
            }
        }
    }

    // xtask-by-directory is the convention (`cargo run -p xtask`). we
    // don't verify it's actually a workspace member named xtask; if
    // your xtask/ dir is a lie, cargo will be the one to tell you.
    if cwd.join("xtask").is_dir() {
        out.push(Target {
            name: "xtask".to_string(),
            cmd: "cargo run -p xtask --".to_string(),
            provider: Provider::Cargo,
            file: file.to_path_buf(),
            line: 1,
            cwd: cwd.to_path_buf(),
            recipe: "cargo run -p xtask --".to_string(),
        });
    }

    out
}

pub fn parse_cargo_aliases(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let Ok(val) = toml::from_str::<toml::Value>(raw) else {
        return Vec::new();
    };
    let Some(aliases) = val.get("alias").and_then(|a| a.as_table()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, cmd_val) in aliases {
        let line = find_toml_key_line(raw, name).unwrap_or(1);
        let recipe = match cmd_val {
            toml::Value::String(s) => format!("cargo {}", s),
            toml::Value::Array(arr) => {
                let parts: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
                format!("cargo {}", parts.join(" "))
            }
            _ => format!("cargo {}", name),
        };
        out.push(Target {
            name: format!("alias:{}", name),
            cmd: format!("cargo {}", name),
            provider: Provider::Cargo,
            file: file.to_path_buf(),
            line,
            cwd: cwd.to_path_buf(),
            recipe,
        });
    }
    out
}

// find a `name = "<bin>"` line specifically. a plain value search
// matches `package.name = "app"` first and we'd open the editor at the
// wrong line every time.
fn find_bin_name_line(raw: &str, name: &str) -> Option<usize> {
    let quoted = format!("\"{}\"", name);
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("name")
            && trimmed[4..].trim_start().starts_with('=')
            && trimmed.contains(&quoted)
        {
            return Some(idx + 1);
        }
    }
    None
}

// find the line that actually defines a bare/quoted TOML key. a correct
// contains() search for alias "t" matches the first line containing the
// letter t, which is to say: every file ever. anchor to line start + '='.
fn find_toml_key_line(raw: &str, key: &str) -> Option<usize> {
    let quoted = format!("\"{}\"", key);
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim_start();
        let rest = trimmed
            .strip_prefix(key)
            .or_else(|| trimmed.strip_prefix(&quoted));
        if let Some(rest) = rest
            && rest.trim_start().starts_with('=')
        {
            return Some(idx + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_cargo_aliases_and_locates_key_line() {
        // The comment mentions "t" first; the definition line must win.
        let raw =
            "# t is for test\n[alias]\nt = \"test --locked\"\nc = [\"check\", \"--all-targets\"]\n";
        let targets = parse_cargo_aliases(Path::new(".cargo/config.toml"), Path::new("."), raw);
        assert_eq!(targets.len(), 2);
        let t = targets.iter().find(|t| t.name == "alias:t").unwrap();
        assert_eq!(t.line, 3);
        assert_eq!(t.cmd, "cargo t");
        assert_eq!(t.recipe, "cargo test --locked");
        let c = targets.iter().find(|t| t.name == "alias:c").unwrap();
        assert_eq!(c.recipe, "cargo check --all-targets");
    }

    #[test]
    fn parses_cargo_bin_line() {
        let raw =
            "# app\npackage.name = \"app\"\n[[bin]]\nname = \"app\"\npath = \"src/main.rs\"\n";
        let targets = parse_cargo_toml(Path::new("Cargo.toml"), Path::new("."), raw);
        let bin = targets.iter().find(|t| t.name == "bin:app").unwrap();
        assert_eq!(bin.line, 4);
    }

    // a virtual workspace root has no [package], so no invented
    // check/test/build rows: cargo run at a virtual root is an error,
    // and a row that always errors is worse than none
    #[test]
    fn virtual_workspace_gets_no_invented_rows() {
        let raw = "[workspace]\nmembers = [\"crates/*\"]\n";
        let targets = parse_cargo_toml(Path::new("Cargo.toml"), Path::new("."), raw);
        assert!(targets.is_empty());
    }

    #[test]
    fn xtask_directory_adds_xtask_target() {
        let dir =
            std::env::temp_dir().join(format!("lazytarget-test-{}-xtask", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("xtask")).unwrap();
        let raw = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n";
        let targets = parse_cargo_toml(dir.join("Cargo.toml").as_path(), &dir, raw);
        let _ = std::fs::remove_dir_all(&dir);
        let xtask = targets.iter().find(|t| t.name == "xtask").unwrap();
        assert_eq!(xtask.cmd, "cargo run -p xtask --");
    }
}
