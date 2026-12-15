# Security policy

## Supported versions

| Version | Supported          |
| ------- | ------------------ |
| 0.1.x   | :white_check_mark: |
| < 0.1   | :x:                |

## Reporting a vulnerability

Please report security issues privately through GitHub's private
vulnerability reporting:

<https://github.com/programmersd21/lazytarget/security/advisories/new>

Do not open a public issue for a suspected vulnerability. Reports made
in good faith are appreciated; please allow a reasonable amount of time
for a response before disclosing further.

## Scope notes

lazytarget is a local developer tool. Its whole job is to run commands
from your project files (`Makefile`, `justfile`, `Cargo.toml`,
`package.json`, `Taskfile.yml`, your own config) in a shell when you
select them. Treat running targets from a repository you don't trust
the same way you would run its scripts directly: that's code execution
by design, not a vulnerability in lazytarget.

Things that *are* in scope: terminal escape-sequence handling for
child output, clipboard (OSC 52) handling, file parsing robustness,
and anything that lets a malicious repository affect your machine
beyond the command you explicitly chose to run.
