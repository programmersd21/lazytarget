use super::{Provider, Target};
use std::path::Path;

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

    // documented limitation: pattern rules and multi-target rules are
    // skipped rather than approximated, because guessing wrong shows
    // junk rows that do not run
    #[test]
    fn skips_pattern_and_multi_target_rules() {
        let raw = "%.o: %.c\n\tcc -c $<\n\nbuild test: deps\n\techo hi\n\nall: build test\n\t@echo done\n";
        let targets = parse_makefile(Path::new("Makefile"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["all"]);
    }

    #[test]
    fn handles_target_specific_vars_and_dotted_names() {
        let raw = "build-fast: CFLAGS=-O2\n\t@echo fast\n\nmy.target:\n\t@echo dot\n";
        let targets = parse_makefile(Path::new("Makefile"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["build-fast", "my.target"]);
    }

    #[test]
    fn skips_exports_and_conditionals() {
        let raw = "export FOO := bar\nifeq (a,b)\nendif\n\nbuild:\n\t@echo ok\n";
        let targets = parse_makefile(Path::new("Makefile"), Path::new("."), raw);
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["build"]);
    }
}
