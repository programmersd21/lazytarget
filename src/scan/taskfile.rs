use super::{Provider, Target};
use std::path::Path;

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
    fn parses_taskfile_keys() {
        let raw = "version: '3'\ntasks:\n  lint:\n    cmds:\n      - cargo clippy\n  fmt:\n    cmds:\n      - cargo fmt\n";
        let targets = parse_taskfile(Path::new("Taskfile.yml"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["lint", "fmt"]);
    }

    // documented limitations: same-line deps and included taskfiles are
    // invisible, and quoted keys keep their quotes in the display name
    #[test]
    fn taskfile_limitations_are_visible_not_silent() {
        let raw = "version: '3'\nincludes:\n  other:\n    taskfile: ./other.yml\ntasks:\n  build: [setup]\n  \"quoted task\":\n  plain:\n    cmds: [echo hi]\n";
        let targets = parse_taskfile(Path::new("Taskfile.yml"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["\"quoted task\"", "plain"]);
    }
}
