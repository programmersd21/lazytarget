use super::{Provider, Target};
use std::path::Path;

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
    fn parses_justfile_recipes() {
        let raw = "set dotenv-load\n\n# run dev\ndev arg=\"1\":\n    echo {{arg}}\n";
        let targets = parse_justfile(Path::new("justfile"), Path::new("."), raw);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "dev");
        assert_eq!(targets[0].line, 4);
    }

    #[test]
    fn parses_recipes_with_deps_attributes_and_quiet_prefix() {
        // _-recipes are hidden (just's private convention); attribute
        // lines are skipped over; a recipe with params and a dependency
        // still parses by its first token; @quiet recipes lose the @.
        // note the parser knows nothing about [private] itself: a
        // non-underscore recipe under [private] would still show up
        let raw = "[private]\n_setup:\n    echo hidden\n\n[confirm]\ndeploy env: build\n    echo deploying\n\n@quiet:\n    echo shh\n";
        let targets = parse_justfile(Path::new("justfile"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["deploy", "quiet"]);
    }

    #[test]
    fn skips_assignments_and_alias_lines() {
        let raw = "x := 'y'\nalias b := build\n\nbuild:\n    echo ok\n";
        let targets = parse_justfile(Path::new("justfile"), Path::new("."), raw);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "build");
    }
}
