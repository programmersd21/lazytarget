use crate::config::Config;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Make,
    Just,
    Pkg,
    Cargo,
    Task,
    Custom,
}

impl Provider {
    pub fn label(&self) -> &'static str {
        match self {
            Provider::Make => "make",
            Provider::Just => "just",
            Provider::Pkg => "pkg",
            Provider::Cargo => "cargo",
            Provider::Task => "task",
            Provider::Custom => "custom",
        }
    }
}

// a Target is deliberately dumb: display name, the shell string we run,
// where it came from (so `e` can jump the editor there), and the cwd to
// run it in. cwd often isn't where we found the file -- in a monorepo the
// root Makefile's targets still have to run at the root.
#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    pub cmd: String,
    pub provider: Provider,
    pub file: PathBuf,
    pub line: usize,
    pub cwd: PathBuf,
    pub recipe: String,
}

impl Target {
    // i wish this handled quoting properly. it doesn't: split_whitespace
    // means FOO="a b" turns into two tokens and the second one goes
    // looking for its parent. what it does get right is the common case
    // people actually type at the `a` prompt: leading KEY=VAL pairs get
    // hoisted in front of the command so sh treats them as env
    // assignments, everything after the first real argument is passed
    // through verbatim. that boundary is arbitrary, yes, but it's the
    // least surprising arbitrary i could think of.
    pub fn resolved_cmd(&self, extra: &str) -> String {
        let extra = extra.trim();
        if extra.is_empty() {
            return self.cmd.clone();
        }
        let mut envs = Vec::new();
        let mut args = Vec::new();
        for tok in extra.split_whitespace() {
            if args.is_empty() && tok.contains('=') && !tok.starts_with('-') {
                envs.push(tok);
            } else {
                args.push(tok);
            }
        }
        let mut out = String::new();
        if !envs.is_empty() {
            out.push_str(&envs.join(" "));
            out.push(' ');
        }
        out.push_str(&self.cmd);
        if !args.is_empty() {
            out.push(' ');
            out.push_str(&args.join(" "));
        }
        out
    }
}

// walk from start_dir up to the .git root (inclusive). no .git anywhere?
// we just keep going to / and scan what's there, which is usually nothing.
// dying because someone launched us outside a repo would be silly.
//
// order is leaf-first on purpose: dirs are collected child->parent and
// scanned in that order, so targets for the package you're standing in
// show up before the monorepo root's.
pub fn discover(start_dir: &Path, cfg: &Config) -> Vec<Target> {
    let mut dirs = Vec::new();
    let mut cur = start_dir.to_path_buf();
    loop {
        dirs.push(cur.clone());
        if cur.join(".git").exists() {
            break;
        }
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent.to_path_buf();
    }

    let mut targets = Vec::new();
    let mut seen = HashSet::new();

    for dir in &dirs {
        scan_dir(dir, &mut targets, &mut seen);
    }

    for c in &cfg.commands {
        let cwd = c
            .cwd
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| start_dir.to_path_buf());
        let t = Target {
            name: c.name.to_lowercase(),
            cmd: c.cmd.clone(),
            provider: Provider::Custom,
            file: cwd.clone(),
            line: 1,
            cwd,
            recipe: c.cmd.clone(),
        };
        // customs go through the same seen-set as scanned targets. paste
        // a [[commands]] block twice in your config and you'd otherwise
        // get the same row twice, which looks like a rendering bug and
        // isn't one.
        let key = (
            t.cwd.clone(),
            t.provider.label().to_string(),
            t.name.clone(),
        );
        if seen.insert(key) {
            targets.push(t);
        }
    }

    targets
}

// unreadable/undecodable files are silently skipped here, and that's
// intentional: this runs at startup over whatever repo the user happened
// to be standing in. refusing to start over one broken symlink would be
// a great way to get uninstalled.
fn scan_dir(dir: &Path, out: &mut Vec<Target>, seen: &mut HashSet<(PathBuf, String, String)>) {
    let mut push_unique = |t: Target| {
        let key = (
            t.cwd.clone(),
            t.provider.label().to_string(),
            t.name.clone(),
        );
        if seen.insert(key) {
            out.push(t);
        }
    };

    for name in ["Makefile", "makefile", "GNUmakefile"] {
        let p = dir.join(name);
        if p.is_file()
            && let Ok(raw) = fs::read_to_string(&p)
        {
            for t in parse_makefile(&p, dir, &raw) {
                push_unique(t);
            }
        }
    }

    for name in ["justfile", ".justfile"] {
        let p = dir.join(name);
        if p.is_file()
            && let Ok(raw) = fs::read_to_string(&p)
        {
            for t in parse_justfile(&p, dir, &raw) {
                push_unique(t);
            }
        }
    }

    let pkg = dir.join("package.json");
    if pkg.is_file()
        && let Ok(raw) = fs::read_to_string(&pkg)
    {
        for t in parse_package_json(&pkg, dir, &raw) {
            push_unique(t);
        }
    }

    let cargo = dir.join("Cargo.toml");
    if cargo.is_file()
        && let Ok(raw) = fs::read_to_string(&cargo)
    {
        for t in parse_cargo_toml(&cargo, dir, &raw) {
            push_unique(t);
        }
    }

    let cargo_cfg = dir.join(".cargo").join("config.toml");
    if cargo_cfg.is_file()
        && let Ok(raw) = fs::read_to_string(&cargo_cfg)
    {
        for t in parse_cargo_aliases(&cargo_cfg, dir, &raw) {
            push_unique(t);
        }
    }

    for name in ["Taskfile.yml", "Taskfile.yaml"] {
        let p = dir.join(name);
        if p.is_file()
            && let Ok(raw) = fs::read_to_string(&p)
        {
            for t in parse_taskfile(&p, dir, &raw) {
                push_unique(t);
            }
        }
    }
}

// yes, this is a hand-rolled makefile "parser". no, i'm not shelling out
// to `make -n` to ask it what the targets are: that runs make's parser over
// arbitrary user makefiles (side effects! $(shell ...)!) and it's slow.
// we only need names at column 0 before a colon, and honestly that gets
// us 90% of real-world makefiles. the other 10% (multi-target rules,
// continuations, cursed conditionals) we just shrug at and move on. :)
pub fn parse_makefile(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let mut out = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || line.starts_with('\t')
            || line.starts_with(' ')
        {
            i += 1;
            continue;
        }
        // skip variable assignments like FOO := bar
        if let Some(colon_idx) = line.find(':') {
            let before = &line[..colon_idx];
            let after = &line[colon_idx + 1..];
            if after.starts_with('=') || before.contains('=') {
                i += 1;
                continue;
            }
            let name = before.trim();
            // .PHONY and friends, pattern rules (%), $(VAR) targets:
            // make understands all of that and we absolutely do not.
            // skip them instead of showing junk rows in the list.
            if name.is_empty()
                || name.starts_with('.')
                || name.contains('$')
                || name.contains('%')
                || name.contains(' ')
            {
                i += 1;
                continue;
            }
            let mut recipe_lines = vec![line.to_string()];
            let mut j = i + 1;
            while j < lines.len() && (lines[j].starts_with('\t') || lines[j].trim().is_empty()) {
                if !lines[j].trim().is_empty() {
                    recipe_lines.push(lines[j].to_string());
                }
                j += 1;
            }
            out.push(Target {
                name: name.to_string(),
                cmd: format!("make {}", name),
                provider: Provider::Make,
                file: file.to_path_buf(),
                line: i + 1,
                cwd: cwd.to_path_buf(),
                recipe: recipe_lines.join("\n"),
            });
            i = j;
            continue;
        }
        i += 1;
    }

    out
}

// just is make with different punctuation, so same deal: recipes are
// `name params:` at column 0 with indented bodies. `@name:` is just the
// quiet variant of the same recipe, hence trim_start_matches('@') below.
// leading-underscore recipes are just's private convention and we hide
// them, otherwise helper recipes nobody runs directly drown the list.
pub fn parse_justfile(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let mut out = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with('@') && !trimmed.contains(':')
            || line.starts_with(' ')
            || line.starts_with('\t')
            || trimmed.starts_with("set ")
            || trimmed.starts_with("alias ")
            || trimmed.starts_with("export ")
            || trimmed.starts_with("import ")
        {
            i += 1;
            continue;
        }
        if let Some(colon_idx) = line.find(':') {
            let after = &line[colon_idx + 1..];
            // skip := variable assignments
            if after.starts_with('=') {
                i += 1;
                continue;
            }
            let head = line[..colon_idx].trim().trim_start_matches('@');
            let name = head.split_whitespace().next().unwrap_or("");
            if name.is_empty() || name.starts_with('_') {
                i += 1;
                continue;
            }
            let mut recipe_lines = vec![line.to_string()];
            let mut j = i + 1;
            while j < lines.len()
                && (lines[j].starts_with(' ')
                    || lines[j].starts_with('\t')
                    || lines[j].trim().is_empty())
            {
                if !lines[j].trim().is_empty() {
                    recipe_lines.push(lines[j].to_string());
                }
                j += 1;
            }
            out.push(Target {
                name: name.to_string(),
                cmd: format!("just {}", name),
                provider: Provider::Just,
                file: file.to_path_buf(),
                line: i + 1,
                cwd: cwd.to_path_buf(),
                recipe: recipe_lines.join("\n"),
            });
            i = j;
            continue;
        }
        i += 1;
    }

    out
}

// the lockfile is the only honest signal we get. package.json itself
// never says which manager you use, it just says "node, somehow".
fn detect_pkg_runner(dir: &Path) -> &'static str {
    if dir.join("bun.lockb").exists() || dir.join("bun.lock").exists() {
        "bun"
    } else if dir.join("pnpm-lock.yaml").exists() {
        "pnpm"
    } else if dir.join("yarn.lock").exists() {
        "yarn"
    } else {
        "npm"
    }
}

pub fn parse_package_json(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(scripts) = val.get("scripts").and_then(|s| s.as_object()) else {
        return Vec::new();
    };
    let runner = detect_pkg_runner(cwd);
    let mut out = Vec::new();

    for (name, script_val) in scripts {
        let Some(script_cmd) = script_val.as_str() else {
            continue;
        };
        let line = find_json_key_line(raw, name).unwrap_or(1);
        // yarn takes the script name directly (`yarn dev`); bun/pnpm/npm
        // want `run`. get this wrong and every pkg target fails with
        // "command not found", which is the worst bug report to receive.
        let cmd = match runner {
            "yarn" => format!("yarn {}", name),
            _ => format!("{} run {}", runner, name),
        };
        out.push(Target {
            name: name.clone(),
            cmd,
            provider: Provider::Pkg,
            file: file.to_path_buf(),
            line,
            cwd: cwd.to_path_buf(),
            recipe: script_cmd.to_string(),
        });
    }

    out
}

// dumb string search because serde_json doesn't hand us spans. good
// enough to land the editor *near* the right line; it can absolutely
// match an earlier same-named key and i've made peace with that ¯\_(ツ)_/¯
fn find_json_key_line(raw: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{}\"", key);
    for (idx, line) in raw.lines().enumerate() {
        if line.contains(&needle) {
            return Some(idx + 1);
        }
    }
    None
}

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

// most fragile parser in this file and i know it. we only recognise
// `tasks:` at column 0 with task names at exactly two-space indent
// ending in ':'. same-line deps (`build: [setup]`), quoted keys, and
// included taskfiles are all invisible to us. a real yaml parser would
// fix the parsing and lose the line numbers we want for $EDITOR, so
// for now i've chosen to be lazy in this specific direction.
pub fn parse_taskfile(file: &Path, cwd: &Path, raw: &str) -> Vec<Target> {
    let mut out = Vec::new();
    let mut in_tasks = false;

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_tasks = trimmed.starts_with("tasks:");
            continue;
        }
        if in_tasks && line.starts_with("  ") && !line.starts_with("   ") {
            let key = trimmed.trim_end_matches(':').trim();
            if !key.is_empty() && trimmed.ends_with(':') {
                out.push(Target {
                    name: key.to_string(),
                    cmd: format!("task {}", key),
                    provider: Provider::Task,
                    file: file.to_path_buf(),
                    line: idx + 1,
                    cwd: cwd.to_path_buf(),
                    recipe: format!("task {}", key),
                });
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_makefile_and_skips_vars() {
        let raw = "CC := gcc\n\n.PHONY: build\nbuild:\n\t@echo hi\n\ntest: build\n\tcargo test\n";
        let targets = parse_makefile(Path::new("Makefile"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["build", "test"]);
        assert_eq!(targets[0].line, 4);
        assert_eq!(targets[1].line, 7);
    }

    #[test]
    fn parses_justfile_recipes() {
        let raw = "set dotenv-load\n\n# run dev\ndev arg=\"1\":\n    echo {{arg}}\n";
        let targets = parse_justfile(Path::new("justfile"), Path::new("."), raw);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "dev");
        assert_eq!(targets[0].line, 4);
    }

    #[test]
    fn parses_taskfile_keys() {
        let raw = "version: '3'\ntasks:\n  lint:\n    cmds:\n      - cargo clippy\n  fmt:\n    cmds:\n      - cargo fmt\n";
        let targets = parse_taskfile(Path::new("Taskfile.yml"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["lint", "fmt"]);
    }

    fn dummy_target(cmd: &str) -> Target {
        Target {
            name: "test".to_string(),
            cmd: cmd.to_string(),
            provider: Provider::Cargo,
            file: PathBuf::from("Cargo.toml"),
            line: 1,
            cwd: PathBuf::from("."),
            recipe: cmd.to_string(),
        }
    }

    #[test]
    fn resolved_cmd_appends_args_and_hoists_leading_env() {
        let t = dummy_target("cargo test");
        assert_eq!(t.resolved_cmd(""), "cargo test");
        assert_eq!(t.resolved_cmd(" --release "), "cargo test --release");
        assert_eq!(
            t.resolved_cmd("FOO=1 --release"),
            "FOO=1 cargo test --release"
        );
        // Once a plain argument appears, later KEY=VAL stays an argument.
        assert_eq!(
            t.resolved_cmd("--release FOO=1"),
            "cargo test --release FOO=1"
        );
        // Flags with '=' are arguments, not env assignments.
        assert_eq!(t.resolved_cmd("--flag=1"), "cargo test --flag=1");
    }

    #[test]
    fn parses_package_json_scripts() {
        let dir = temp_dir("package-json");
        let raw = "{\"scripts\":{\"lint\":\"cargo clippy\",\"ci\":\"cargo test\"}}";
        let targets = parse_package_json(dir.join("package.json").as_path(), &dir, raw);
        let _ = fs::remove_dir_all(&dir);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(targets.iter().all(|t| t.cmd.starts_with("npm run ")));
    }

    #[test]
    fn parses_package_json_yarn_without_run() {
        let dir = temp_dir("package-json-yarn");
        fs::write(dir.join("yarn.lock"), "").unwrap();
        let raw = "{\"scripts\":{\"dev\":\"vite\"}}";
        let targets = parse_package_json(dir.join("package.json").as_path(), &dir, raw);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].cmd, "yarn dev");
    }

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

    #[test]
    fn discover_dedups_custom_commands() {
        let dir = temp_dir("discover-custom");
        let cfg = Config {
            theme: None,
            transparent: true,
            load_error: None,
            commands: vec![
                crate::config::CustomCmd {
                    name: "Dup".to_string(),
                    cmd: "echo hi".to_string(),
                    cwd: None,
                },
                crate::config::CustomCmd {
                    name: "dup".to_string(),
                    cmd: "echo hi".to_string(),
                    cwd: None,
                },
            ],
        };
        let targets = discover(&dir, &cfg);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            targets
                .iter()
                .filter(|t| t.provider == Provider::Custom && t.name == "dup")
                .count(),
            1
        );
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lazytarget-test-{}-{}", std::process::id(), label));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
