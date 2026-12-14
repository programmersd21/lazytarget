Output assets/demo.gif

Set FontFamily "JetBrainsMono Nerd Font"
Set FontSize 15
Set Width 1200
Set Height 720
Set Framerate 60

# build first and run the local binary by path. typing bare `lazytarget`
# broke the earlier recording on any machine without it installed: every
# keystroke after that went to bash and the gif showed command-not-found.
Type "cargo build --quiet"
Enter
Sleep 2s

Type "./target/debug/lazytarget"
Enter
Sleep 1s

# navigate down, down, back up
Type "j"
Sleep 400ms
Type "j"
Sleep 400ms
Type "k"
Sleep 400ms

# inspector tabs: graph, then back to recipe
Type "2"
Sleep 700ms
Type "1"
Sleep 400ms

# watch on (header flips to "watching"), then off again
Type "w"
Sleep 800ms
Type "w"
Sleep 400ms

# filter to the cargo targets, look around, clear it with backspace
Type "/cargo"
Sleep 800ms
Backspace
Backspace
Backspace
Backspace
Backspace
Sleep 500ms
Escape
Sleep 300ms

# filter to the test targets and run the selected one in the pty
Type "/test"
Sleep 600ms
Enter
Sleep 400ms
Enter
Sleep 6s

# cycle focus: history (the finished run), then output, scroll it, back
Tab
Sleep 600ms
Tab
Sleep 600ms
Type "j"
Sleep 400ms
Type "k"
Sleep 400ms
Tab
Sleep 500ms

# extra args prompt: set an env override, see it land in the recipe
# pane, then clear it again the same way
Type "a"
Sleep 500ms
Type "FOO=1"
Sleep 500ms
Enter
Sleep 700ms
Type "a"
Sleep 400ms
Backspace
Backspace
Backspace
Backspace
Backspace
Enter
Sleep 500ms

# cycle a couple of themes
Type "T"
Sleep 600ms
Type "T"
Sleep 600ms

# help overlay, then close it and quit
Type "?"
Sleep 1500ms
Type "?"
Sleep 400ms
Type "q"
Sleep 400ms
