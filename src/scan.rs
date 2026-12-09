use crate::config::Config;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Make,
    Just,
}

impl Provider {
    pub fn label(&self) -> &'static str {
        match self {
            Provider::Make => "make",
            Provider::Just => "just",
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
    pub fn resolved_cmd(&self, extra: &str) -> String {
        let extra = extra.trim();
        if extra.is_empty() {
            self.cmd.clone()
        } else {
            format!("{} {}", self.cmd, extra)
        }
    }
}

// walk from start_dir up to the .git root (inclusive). no .git anywhere?
// we just keep going to / and scan what's there, which is usually nothing.
// order is leaf-first: you get the package you're standing in before the
// monorepo root's targets.
pub fn discover(start_dir: &Path, cfg: &Config) -> Vec<Target> {
    let _ = cfg;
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
    targets
}

// unreadable files are silently skipped: refusing to start over one
// broken symlink would be a great way to get uninstalled.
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
}
