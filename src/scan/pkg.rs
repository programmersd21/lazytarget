use super::{Provider, Target};
use std::path::Path;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lazytarget-test-{}-{}", std::process::id(), label));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
    fn skips_non_string_script_values() {
        let dir = temp_dir("package-json-nonstring");
        let raw = "{\"scripts\":{\"good\":\"echo hi\",\"num\":42,\"obj\":{}}}";
        let targets = parse_package_json(dir.join("package.json").as_path(), &dir, raw);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "good");
    }

    #[test]
    fn missing_scripts_is_just_empty() {
        let dir = temp_dir("package-json-empty");
        let targets = parse_package_json(dir.join("package.json").as_path(), &dir, "{}");
        let _ = fs::remove_dir_all(&dir);
        assert!(targets.is_empty());
    }
}
