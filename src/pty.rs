use crate::err::{Err, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum PtyEvent {
    Exited(u64, Option<i32>, Duration),
}

// ids exist because exits are async: kill A, start B, and A's exit event
// can land after B is already the active session. without an id we'd
// happily record B as "exited 137" while it's still running. ask me how
// i know. (i still don't want to talk about it)
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

// a session is three things in a trench coat: the master side we
// resize/write to, a killer handle that can signal without waiting, and
// the vt100 parser the reader thread feeds while the ui renders from it.
// the child process itself mostly lives on the waiter thread after spawn.
pub struct PtySession {
    pub id: u64,
    pub parser: Arc<Mutex<vt100::Parser>>,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pub started_at: Instant,
}

// the shell a target string runs through. unix gets sh -c. windows has
// no sh on a stock install (Git Bash is not guaranteed), so it gets
// %ComSpec% /C instead. LAZYTARGET_SHELL overrides either way, but it is
// treated as sh-compatible (program, -c, cmd): point it at Git Bash if
// you want, not at PowerShell, whose flags differ.
// env overrides from the args prompt never reach this string; callers
// pass them through CommandBuilder::env, which works on both platforms
// (a hoisted "FOO=bar cmd" prefix would just be a syntax error in cmd).
fn shell_argv(cmd: &str) -> (String, Vec<String>) {
    if let Ok(shell) = std::env::var("LAZYTARGET_SHELL") {
        let shell = shell.trim();
        if !shell.is_empty() {
            return (shell.to_string(), vec!["-c".to_string(), cmd.to_string()]);
        }
    }
    #[cfg(windows)]
    {
        let comspec = std::env::var("ComSpec")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "cmd".to_string());
        (comspec, vec!["/C".to_string(), cmd.to_string()])
    }
    #[cfg(not(windows))]
    {
        ("sh".to_string(), vec!["-c".to_string(), cmd.to_string()])
    }
}

impl PtySession {
    pub fn spawn(
        cmd: &str,
        cwd: &Path,
        rows: u16,
        cols: u16,
        tx: mpsc::Sender<PtyEvent>,
        envs: &[(String, String)],
    ) -> Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(4),
                cols: cols.max(10),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| Err::Pty(e.to_string()))?;

        // everything goes through the platform shell on purpose. targets
        // are already shell strings ("make x", whatever someone put in
        // their custom commands) and splitting them ourselves would break
        // quoting in ways that are miserable to debug. the user pointed
        // this at their own repo; we're a runner, not a sandbox.
        let (program, argv) = shell_argv(cmd);
        let mut command = CommandBuilder::new(program);
        for arg in &argv {
            command.arg(arg);
        }
        for (key, value) in envs {
            command.env(key, value);
        }
        command.cwd(cwd);

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| Err::Pty(e.to_string()))?;

        // drop our slave copy right away or the reader never sees EOF when
        // the child dies (we're still holding the other end open) and the
        // waiter sits there forever, for a process that's long gone lol.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| Err::Pty(e.to_string()))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| Err::Pty(e.to_string()))?;

        // clamp once, here, so the pty size and the parser can't disagree
        // later. vt100 also flat-out refuses zero-sized parsers.
        let nz_rows = std::num::NonZeroU16::new(rows.max(4)).unwrap();
        let nz_cols = std::num::NonZeroU16::new(cols.max(10)).unwrap();
        let parser = Arc::new(Mutex::new(vt100::Parser::new(nz_rows, nz_cols, 2000)));
        // the waiter thread holds this mutex for the entire wait() call, so
        // kill() must never touch it. clone_killer() exists specifically so
        // another thread can signal a child that's blocked in wait. use it.
        let killer = child.clone_killer();
        let child = Arc::new(Mutex::new(child));
        let started_at = Instant::now();
        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);

        let parser_bg = Arc::clone(&parser);
        let child_bg = Arc::clone(&child);
        let tx_bg = tx.clone();

        // this thread's only job is pumping bytes into the parser. it used
        // to also post an event per chunk; the ui loop redraws on a timer
        // anyway so those events were pure channel spam. exit is the only
        // thing worth interrupting the loop for now.
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        // poisoned lock = ui thread died mid-render. losing
                        // some output beats taking this thread down too.
                        if let Ok(mut p) = parser_bg.lock() {
                            p.process(&buf[..n]);
                        }
                    }
                    Err(_) => break,
                }
            }
            let code = child_bg
                .lock()
                .ok()
                .and_then(|mut c| c.wait().ok())
                .map(|status| status.exit_code() as i32);
            let _ = tx_bg.send(PtyEvent::Exited(id, code, started_at.elapsed()));
        });

        Ok(Self {
            id,
            parser,
            master: pair.master,
            writer,
            killer,
            started_at,
        })
    }

    // both halves get resized or they drift apart: the master side is
    // what makes the child reap SIGWINCH, the parser is what we draw.
    pub fn resize(&self, rows: u16, cols: u16) {
        let r = rows.max(4);
        let c = cols.max(10);
        let _ = self.master.resize(PtySize {
            rows: r,
            cols: c,
            pixel_width: 0,
            pixel_height: 0,
        });
        if let Ok(mut p) = self.parser.lock() {
            let nz_r = std::num::NonZeroU16::new(r).unwrap();
            let nz_c = std::num::NonZeroU16::new(c).unwrap();
            p.screen_mut().set_size(nz_r, nz_c);
        }
    }

    // best-effort on purpose: if the child just died this write fails and
    // the exit event is already in flight. yelling about it here would
    // only fight the real "exited N" message for the status bar.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    // saturating on both ends so holding k at the top doesn't wrap you
    // to the bottom of scrollback like some kind of cursed elevator.
    pub fn scroll_by(&self, delta: isize) {
        if let Ok(mut p) = self.parser.lock() {
            let cur = p.screen().scrollback();
            let next = if delta < 0 {
                cur.saturating_add((-delta) as usize)
            } else {
                cur.saturating_sub(delta as usize)
            };
            p.screen_mut().set_scrollback(next);
        }
    }

    // signal via the killer handle only. never lock the child here--
    // that's the freeze-the-whole-ui bug the test below guards against.
    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

// run in the real foreground tty instead of the embedded pane, for the
// stuff that genuinely wants a terminal (interactive debuggers and the
// like). the caller has already torn the tui down before calling this
// and puts it back afterwards, so we don't touch terminal state here.
pub fn run_interactive(cmd: &str, cwd: &Path, envs: &[(String, String)]) -> Result<i32> {
    let (program, argv) = shell_argv(cmd);
    let mut command = Command::new(program);
    command.args(&argv).current_dir(cwd);
    for (key, value) in envs {
        command.env(key, value);
    }
    let status = command.status()?;
    Ok(status.code().unwrap_or(1))
}

// open $EDITOR +<line> <file> in the foreground tty. we ignore the
// editor's exit status on purpose: quitting vim with :cq is a perfectly
// normal way to leave and it's not an error worth reporting. failing to
// *spawn* the editor is the real error, and that one propagates.
pub fn open_editor(file: &Path, line: usize) -> Result<()> {
    let editor = std::env::var("EDITOR")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "vi".to_string());
    let _ = editor_command(&editor, file, line).status()?;
    Ok(())
}

// EDITOR is allowed to carry flags ("code --wait" is everywhere), so we
// split on whitespace and pass the tail through as args. yes, this means
// an editor path with a space in it breaks. trade-off i'm fine with; the
// other option was running it through sh -c and i like my shell injection
// surface exactly where it is.
fn editor_command(editor: &str, file: &Path, line: usize) -> Command {
    let mut parts = editor.split_whitespace();
    let program = parts.next().unwrap_or("vi");
    let mut cmd = Command::new(program);
    cmd.args(parts).arg(format!("+{}", line.max(1))).arg(file);
    cmd
}

// osc52 so yank works over ssh/tmux where there's no local clipboard to
// talk to. the base64 is load-bearing, not decoration: it means a command
// containing raw ESC bytes can't smuggle its own terminal escapes into
// the sequence we're printing. cheap insurance, keep it that way.
pub fn yank_osc52(text: &str) -> Result<()> {
    let encoded = b64_encode(text.as_bytes());
    let seq = format!("\x1b]52;c;{}\x07", encoded);
    let mut out = std::io::stdout().lock();
    out.write_all(seq.as_bytes())?;
    out.flush()?;
    Ok(())
}

// hand-rolled because we only need to encode, never decode, and i don't
// want a whole base64 crate for six lines. the padding branches are the
// annoying part and i always mix up which chunk sizes earn an '='. the
// test covers all three lengths; if you touch this, run it.
fn b64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_base64_works() {
        assert_eq!(b64_encode(b""), "");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"cargo test"), "Y2FyZ28gdGVzdA==");
    }

    #[test]
    fn editor_command_splits_editor_flags() {
        let cmd = editor_command("code --wait", Path::new("src/main.rs"), 3);
        assert_eq!(cmd.get_program(), "code");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["--wait", "+3", "src/main.rs"]);
    }

    #[test]
    fn editor_command_defaults_to_vi() {
        let cmd = editor_command("  ", Path::new("a.rs"), 0);
        assert_eq!(cmd.get_program(), "vi");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["+1", "a.rs"]);
    }

    #[cfg(unix)]
    #[test]
    fn shell_argv_is_sh_c_on_unix() {
        let (program, argv) = shell_argv("make x");
        assert_eq!(program, "sh");
        assert_eq!(argv, ["-c", "make x"]);
    }

    #[cfg(windows)]
    #[test]
    fn shell_argv_is_comspec_c_on_windows() {
        let (program, argv) = shell_argv("make x");
        assert!(program.to_lowercase().ends_with("cmd.exe") || program == "cmd");
        assert_eq!(argv, ["/C", "make x"]);
    }

    // Regression: kill must not block behind the waiter thread's `wait`.
    #[cfg(unix)]
    #[test]
    fn kill_does_not_block_on_waiter() {
        let (tx, rx) = mpsc::channel();
        let mut sess = PtySession::spawn("exec sleep 5", Path::new("."), 24, 80, tx, &[]).unwrap();
        let id = sess.id;
        let started = Instant::now();
        sess.kill();
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "kill blocked behind wait"
        );
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(PtyEvent::Exited(seen, _, _)) => assert_eq!(seen, id),
            other => panic!("expected exit event for session {id}, got {other:?}"),
        }
    }
}
