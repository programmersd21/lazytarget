// splitting the extra-args prompt the way a shell would, instead of
// split_whitespace: FOO="a b" is one env assignment with a space in the
// value, and 'two words' is one argument. this is deliberately the small
// POSIX subset (single/double quotes, backslash escapes, concatenation).
// no expansions, no globs, no comments: the prompt is for flags and env
// overrides, not for writing shell scripts in.

pub fn tokenize(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut tok = String::new();
        let mut started = false;
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            started = true;
            match c {
                '\'' => {
                    chars.next();
                    for c in chars.by_ref() {
                        if c == '\'' {
                            break;
                        }
                        tok.push(c);
                    }
                }
                '"' => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '"' {
                            break;
                        }
                        if c == '\\' {
                            match chars.next() {
                                Some(escaped) => tok.push(escaped),
                                None => tok.push('\\'),
                            }
                        } else {
                            tok.push(c);
                        }
                    }
                }
                '\\' => {
                    chars.next();
                    match chars.next() {
                        Some(escaped) => tok.push(escaped),
                        None => tok.push('\\'),
                    }
                }
                _ => {
                    tok.push(c);
                    chars.next();
                }
            }
        }
        if started {
            out.push(tok);
        }
    }
    out
}

fn parse_assignment(tok: &str) -> Option<(&str, &str)> {
    let (name, value) = tok.split_once('=')?;
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return None,
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((name, value))
}

// leading KEY=VAL tokens become env overrides; the first token that is
// not a valid assignment ends that phase and everything after it (even
// assignment-shaped tokens) is a plain argument. --flag=1 is an argument
// because its name is not a valid env name, which is exactly the old
// "starts with -" rule with the holes plugged.
pub fn split_extra(input: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut envs = Vec::new();
    let mut args = Vec::new();
    for tok in tokenize(input) {
        if args.is_empty()
            && let Some((k, v)) = parse_assignment(&tok)
        {
            envs.push((k.to_string(), v.to_string()));
            continue;
        }
        args.push(tok);
    }
    (envs, args)
}

fn bare_safe(tok: &str) -> bool {
    !tok.is_empty()
        && tok.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'_' | b'@' | b'%' | b'+' | b'=' | b':' | b',' | b'.' | b'/' | b'-'
                )
        })
}

pub fn quote_unix(tok: &str) -> String {
    if bare_safe(tok) {
        return tok.to_string();
    }
    format!("'{}'", tok.replace('\'', "'\\''"))
}

#[cfg(windows)]
fn quote_windows(tok: &str) -> String {
    if !tok.is_empty()
        && !tok
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '"' | '&' | '|' | '<' | '>' | '^' | '%'))
    {
        return tok.to_string();
    }
    format!("\"{}\"", tok.replace('"', "\\\""))
}

// appended arguments, quoted for whichever shell will actually run them
pub fn join_for_shell(args: &[String]) -> String {
    #[cfg(windows)]
    {
        args.iter()
            .map(|a| quote_windows(a))
            .collect::<Vec<_>>()
            .join(" ")
    }
    #[cfg(not(windows))]
    {
        args.iter()
            .map(|a| quote_unix(a))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// the string shown in the recipe pane and yanked with y. always POSIX
// style, on every platform: it is a display string, and execution gets
// the env pairs natively (see Target::exec_parts), so nothing here has
// to be re-parseable by cmd.exe
pub fn render_display(envs: &[(String, String)], cmd: &str, args: &[String]) -> String {
    let mut out = String::new();
    for (k, v) in envs {
        out.push_str(k);
        out.push('=');
        out.push_str(&quote_unix(v));
        out.push(' ');
    }
    out.push_str(cmd);
    for a in args {
        out.push(' ');
        out.push_str(&quote_unix(a));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_plain_and_quoted() {
        assert_eq!(tokenize("a b  c"), ["a", "b", "c"]);
        assert_eq!(tokenize("'two words' x"), ["two words", "x"]);
        assert_eq!(tokenize("\"two words\" x"), ["two words", "x"]);
        assert_eq!(tokenize("a\\ b"), ["a b"]);
        assert_eq!(tokenize("pre'mid dle'post"), ["premid dlepost"]);
        assert_eq!(tokenize("''"), [""]);
        assert_eq!(tokenize(""), Vec::<String>::new());
    }

    #[test]
    fn tokenize_unterminated_quote_takes_the_rest() {
        assert_eq!(tokenize("'abc"), ["abc"]);
        assert_eq!(tokenize("\"a b"), ["a b"]);
    }

    #[test]
    fn escapes_inside_double_quotes() {
        assert_eq!(tokenize("\"say \\\"hi\\\"\""), ["say \"hi\""]);
    }

    #[test]
    fn leading_assignments_become_env() {
        let (envs, args) = split_extra("FOO=1 BAR=two --release");
        assert_eq!(
            envs,
            [("FOO".into(), "1".into()), ("BAR".into(), "two".into())]
        );
        assert_eq!(args, ["--release"]);
    }

    #[test]
    fn quoted_env_value_keeps_its_space() {
        let (envs, args) = split_extra("FOO=\"a b\" 'c d' x");
        assert_eq!(envs, [("FOO".into(), "a b".into())]);
        assert_eq!(args, ["c d", "x"]);
        let (envs, _) = split_extra("FOO='a b'");
        assert_eq!(envs, [("FOO".into(), "a b".into())]);
    }

    #[test]
    fn assignments_after_args_stay_args() {
        let (_, args) = split_extra("--release FOO=1");
        assert_eq!(args, ["--release", "FOO=1"]);
    }

    #[test]
    fn flags_and_bad_names_are_not_env() {
        for input in ["--flag=1", "-Dkey=val", "1FOO=1", "=x", "A-B=1"] {
            let (envs, args) = split_extra(input);
            assert!(envs.is_empty(), "{input} should not be env");
            assert_eq!(args.len(), 1);
        }
    }

    #[test]
    fn quote_unix_cases() {
        assert_eq!(quote_unix("plain"), "plain");
        assert_eq!(quote_unix("--flag=1"), "--flag=1");
        assert_eq!(quote_unix("a b"), "'a b'");
        assert_eq!(quote_unix(""), "''");
        assert_eq!(quote_unix("it's"), "'it'\\''s'");
    }

    #[test]
    fn render_display_old_behavior() {
        assert_eq!(render_display(&[], "cargo test", &[]), "cargo test");
        assert_eq!(
            render_display(&[], "cargo test", &["--release".into()]),
            "cargo test --release"
        );
        assert_eq!(
            render_display(
                &[("FOO".into(), "1".into())],
                "cargo test",
                &["--release".into()]
            ),
            "FOO=1 cargo test --release"
        );
        assert_eq!(
            render_display(&[("FOO".into(), "a b".into())], "cargo test", &[]),
            "FOO='a b' cargo test"
        );
    }
}
