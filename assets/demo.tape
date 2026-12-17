# full walkthrough: every provider, every pane, every key that does
# something visible. recorded against the fixture project in
# assets/demo-project (make, just, npm, cargo, taskfile and a custom
# config command, all with instant echo targets) instead of this repo,
# whose real targets take forever and prove nothing about scanning.
# setup happens hidden, and the app is driven by path because bare
# `lazytarget` only works on machines that have it installed.

Output assets/demo.gif

Require cargo
Require make
Require just
Require npm

Set Shell "bash"
Set FontFamily "JetBrainsMono Nerd Font"
Set FontSize 16
Set Width 1200
Set Height 720
Set Padding 20
Set Framerate 60
Set TypingSpeed 50ms

# hidden setup: build the app and the fixture, clear, then start recording
Hide
Type "cargo build && cargo build --manifest-path assets/demo-project/Cargo.toml"
Enter
Wait+Screen@120s /Finished/
Type "clear"
Enter
Show
Sleep 500ms

# launch in the fixture project. EDITOR and XDG_CONFIG_HOME point at the
# fixture too, so the custom `party` command and gruvbox-dark come from
# assets/demo-project/.demo-config, not the recorder's real config
Type@30ms "cd assets/demo-project && EDITOR=vim XDG_CONFIG_HOME=$PWD/.demo-config ../../target/debug/lazytarget"
Enter
Wait+Screen@10s /targets/
Sleep 1500ms

# navigate: j/k and the arrow keys
Type "j"
Sleep 300ms
Type "j"
Sleep 300ms
Type "k"
Sleep 300ms
Down
Sleep 300ms
Up
Sleep 600ms

# inspector tabs: graph, then back to recipe
Type "2"
Sleep 1000ms
Type "1"
Sleep 600ms

# help overlay
Type "?"
Sleep 1800ms
Type "?"
Sleep 400ms

# filter to make targets, leave typing mode with esc (the query stays),
# then clear the query properly with backspaces
Type "/make"
Sleep 900ms
Escape
Sleep 400ms
Type "/"
Sleep 300ms
Backspace 4
Sleep 300ms
Enter
Sleep 600ms

# rescan
Type "r"
Sleep 800ms

# extra args prompt: append an arg, see it in the recipe pane, clear it
Type "a"
Sleep 600ms
Type " world"
Sleep 400ms
Enter
Sleep 800ms
Type "a"
Sleep 500ms
Backspace 6
Sleep 300ms
Enter
Sleep 600ms

# editor: open the Makefile at line 1 in vim, quit, app rescans after
Type "e"
Sleep 1800ms
Type ":q"
Sleep 300ms
Enter
Sleep 800ms

# cycle through every built-in theme (pywal and matugen skip themselves
# when their cache files are not there). five presses land back on
# gruvbox-dark, having shown all five along the way
Type "T"
Sleep 800ms
Type "T"
Sleep 800ms
Type "T"
Sleep 800ms
Type "T"
Sleep 800ms
Type "T"
Sleep 800ms

# filter "hello": make, just, npm and task all have one. run make's in
# the embedded pty (first esc leaves filter typing, enter runs)
Type "/hello"
Sleep 900ms
Escape
Sleep 300ms
Enter
Sleep 1600ms

# clear the hello query (esc keeps it applied, remember) before searching again
Type "/"
Sleep 300ms
Backspace 5
Sleep 300ms
Enter
Sleep 600ms

# a slow job: run it, tab over to the output pane, scroll, kill it with x
Type "/slow"
Sleep 800ms
Escape
Sleep 300ms
Enter
Sleep 2600ms
Tab
Sleep 500ms
Tab
Sleep 500ms
Type "j"
Sleep 400ms
Type "k"
Sleep 400ms
Type "x"
Sleep 1000ms
Tab
Sleep 500ms

# clear the slow query before the next search
Type "/"
Sleep 300ms
Backspace 4
Sleep 300ms
Enter
Sleep 600ms

# history pane: the runs so far, navigate them, tab back to targets
Tab
Sleep 800ms
Type "j"
Sleep 400ms
Type "k"
Sleep 400ms
Tab
Sleep 400ms
Tab
Sleep 400ms

# interactive mode: run the selected hello in the real foreground tty
Type "/hello"
Sleep 800ms
Escape
Sleep 300ms
Type "I"
Sleep 1800ms

# watch mode on and off (the header flips to "watching"). a save-triggered
# rerun cannot be shown here: the tui owns the only terminal in the tape
Type "w"
Sleep 1000ms
Type "w"
Sleep 500ms

# clear the hello filter
Type "/"
Sleep 300ms
Backspace 5
Sleep 300ms
Enter
Sleep 600ms

# custom config command: filter "party" shows npm's, task's and ours
# (in that order), so down twice lands on ours, then run it
Type "/party"
Sleep 900ms
Escape
Sleep 300ms
Type "j"
Sleep 400ms
Type "j"
Sleep 400ms
Enter
Sleep 1400ms

# ctrl-c goes to the child when output is focused: start slow again,
# tab to output, interrupt it, x as cleanup in case it survives.
# clear the party query first so slow does not append to it
Type "/"
Sleep 300ms
Backspace 5
Sleep 300ms
Enter
Sleep 600ms
Type "/slow"
Sleep 800ms
Escape
Sleep 300ms
Enter
Sleep 2000ms
Tab
Sleep 400ms
Tab
Sleep 400ms
Ctrl+C
Sleep 1200ms
Type "x"
Sleep 600ms
Tab
Sleep 400ms

# quit, closing line, hidden cleanup of the fixture build artifacts
Type "q"
Sleep 800ms
Type@30ms "echo one tui for every target in your repo"
Enter
Sleep 1500ms
Hide
Type "rm -rf target Cargo.lock"
Enter
