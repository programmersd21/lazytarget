use crate::config::Config;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

mod cargo;
mod just;
mod make;
mod pkg;
mod taskfile;

pub use cargo::{parse_cargo_aliases, parse_cargo_toml};
pub use just::parse_justfile;
pub use make::parse_makefile;
pub use pkg::parse_package_json;
pub use taskfile::parse_taskfile;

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
    // Display/yank string. The extra-args prompt is tokenized the way a
    // shell would (see args.rs), so FOO="a b" stays one assignment with a
    // space in the value instead of splitting into two tokens, and the
    // rendering re-quotes anything that needs it. Leading KEY=VAL pairs
    // are hoisted in front of the command; everything after the first
    // plain argument stays an argument, assignments included. That
    // boundary is arbitrary, yes, but it is the least surprising one.
    pub fn resolved_cmd(&self, extra: &str) -> String {
        let (envs, args) = crate::args::split_extra(extra);
        crate::args::render_display(&envs, &self.cmd, &args)
    }

    // What actually runs: the command string with extra args appended
    // (quoted for the platform shell), plus the env overrides kept
    // separate so the pty spawner can pass them natively instead of
    // relying on sh interpreting "FOO=bar cmd" — which cmd.exe would
    // not do at all.
    pub fn exec_parts(&self, extra: &str) -> (String, Vec<(String, String)>) {
        let (envs, args) = crate::args::split_extra(extra);
        let mut cmd = self.cmd.clone();
        if !args.is_empty() {
            cmd.push(' ');
            cmd.push_str(&crate::args::join_for_shell(&args));
        }
        (cmd, envs)
    }
}

// walk from start_dir up to the .git root (inclusive). no .git anywhere?
// we just keep going to / and scan what's there, which is usually nothing.
// dying because someone launched us outside a repo would be silly.
//
// order is leaf-first on purpose: dirs are collected child->parent and
// scanned in that order, so targets for the package you're standing in
// show up before the monorepo root's.
fn ancestor_dirs(start_dir: &Path) -> Vec<PathBuf> {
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
    dirs
}

// discovery walks from the launch dir up to the .git root, so watch mode
// has to cover that same span: watching only the launch dir means editing
// an ancestor Makefile (a monorepo root recipe, say) never fires a rerun.
// with no .git anywhere the walk goes to the filesystem root, and watching
// that recursively would be absurd, so fall back to just the launch dir.
pub fn watch_root(start_dir: &Path) -> PathBuf {
    let dirs = ancestor_dirs(start_dir);
    dirs.last()
        .filter(|d| d.join(".git").exists())
        .cloned()
        .unwrap_or_else(|| start_dir.to_path_buf())
}

pub fn discover(start_dir: &Path, cfg: &Config) -> Vec<Target> {
    let dirs = ancestor_dirs(start_dir);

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn exec_parts_extracts_env_and_keeps_quoted_values_together() {
        let t = dummy_target("cargo test");
        let (cmd, envs) = t.exec_parts("FOO=\"a b\" --release 'x y'");
        assert_eq!(envs, [("FOO".to_string(), "a b".to_string())]);
        // args are quoted for the platform shell; simple cases look the
        // same everywhere, quoted ones differ by design
        #[cfg(not(windows))]
        assert_eq!(cmd, "cargo test --release 'x y'");
        #[cfg(windows)]
        assert_eq!(cmd, "cargo test --release \"x y\"");
        assert_eq!(t.exec_parts(""), ("cargo test".to_string(), Vec::new()));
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

    #[test]
    fn watch_root_is_the_git_ancestor() {
        let root = temp_dir("watch-root");
        let nested = root.join("a").join("b").join("c");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(root.join("a").join(".git")).unwrap();
        assert_eq!(watch_root(&nested), root.join("a"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn watch_root_without_git_is_the_start_dir() {
        let root = temp_dir("watch-root-nogit");
        let nested = root.join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        // temp dirs live under the system temp dir, which has no .git of
        // its own in practice; if it ever gains one this test deserves to
        // fail loudly instead of passing by accident
        assert_eq!(watch_root(&nested), nested);
        let _ = fs::remove_dir_all(&root);
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lazytarget-test-{}-{}", std::process::id(), label));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
