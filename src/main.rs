// one event loop, three channels, no async runtime. i'd rather poll the
// channels every 33ms and redraw than drag tokio in just to wait on a terminal.
mod args;
mod config;
mod err;
mod input;
mod pty;
mod scan;
mod theme;
mod ui;
mod watch;

use crate::config::Config;
use crate::err::Result;
use crate::pty::{PtyEvent, PtySession};
use crate::theme::Theme;
use crate::ui::{HistoryEntry, UiState};
use crate::watch::WatchHandle;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind},
    execute,
};
use ratatui::layout::Rect;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

// deliberately boring. run() does all the work; anything it hands back
// just gets printed here and we exit 1.
fn main() {
    if let Err(e) = run() {
        eprintln!("lazytarget: {}", e);
        std::process::exit(1);
    }
}

// if we panic with mouse capture still on, every mouse move afterwards
// dumps escape-sequence garbage all over the user's scrollback. nobody
// wants cleanup duty for that. we chain the previous hook so the actual
// panic message still gets printed once the screen is sane again.
fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        ratatui::restore();
        prev(info);
    }));
}

fn run() -> Result<()> {
    let mut cli_theme: Option<String> = None;
    let mut cli_opaque = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "lazytarget - a minimal tui for running targets without remembering flags"
                );
                println!("usage: lazytarget [--theme <name>] [--opaque] [--version]");
                return Ok(());
            }
            "-v" | "--version" => {
                println!("lazytarget {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--theme" => {
                cli_theme = args.next();
                if cli_theme.is_none() {
                    return Err(err::Err::Msg("--theme requires a value".to_string()));
                }
            }
            "--opaque" => {
                cli_opaque = true;
            }
            other => {
                return Err(err::Err::Msg(format!("unknown flag: {}", other)));
            }
        }
    }

    let cfg = Config::load();
    // precedence is flag > config > auto, and auto means "matugen if it's
    // around, otherwise the catppuccin default". --opaque just forces the
    // config's transparent=true off, it doesn't replace the whole config.
    let transparent = if cli_opaque { false } else { cfg.transparent };
    let theme_name = cli_theme
        .or_else(|| cfg.theme.clone())
        .unwrap_or_else(|| "auto".to_string());
    let theme = Theme::by_name(&theme_name, transparent);

    let cwd = std::env::current_dir()?;
    // scan before touching the terminal. if discover ever dies on a cursed
    // repo (broken symlink farm, unreadable everything) we want a normal
    // stderr message, not a half-initialised alternate screen.
    let targets = scan::discover(&cwd, &cfg);

    install_panic_hook();
    let mut terminal = ratatui::init();
    let _ = execute!(io::stdout(), EnableMouseCapture);

    let mut ui = UiState::new(cwd.clone(), targets, theme, transparent);
    if let Some(e) = &cfg.load_error {
        ui.status_msg = format!("config ignored: {}", e);
    }
    let (pty_tx, pty_rx) = mpsc::channel::<PtyEvent>();
    let (watch_tx, watch_rx) = mpsc::channel::<PathBuf>();
    let (matugen_tx, matugen_rx) = mpsc::channel::<()>();

    let mut pty_sess: Option<PtySession> = None;
    let mut last_parser: Option<Arc<Mutex<vt100::Parser>>> = None;
    let mut watch_handle: Option<WatchHandle> = None;
    let _matugen_watch = WatchHandle::start_matugen(matugen_tx);
    let mut last_tick = Instant::now();
    let mut output_rect = Rect::new(0, 0, 80, 24);
    // don't stick `?` on draw/poll/read in this loop. we've already taken
    // over the terminal by then, and bailing straight out of run() would
    // leave it in raw/alternate-screen mode. capture the error, fall out
    // of the loop, restore below, *then* propagate. order matters here.
    let mut loop_result: Result<()> = Ok(());

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_tick);
        last_tick = now;

        // side channels get drained before we draw, so an exit/watch event
        // that landed during the last poll is reflected in this frame
        // instead of showing up one frame late like a bad decision.
        while let Ok(ev) = pty_rx.try_recv() {
            match ev {
                PtyEvent::Exited(id, code, elapsed) => {
                    // this one's bitten me before: kill job A, immediately
                    // start B, and A's exit event strolls in late and
                    // clears B / steals its history slot. the id check
                    // makes that a no-op. don't remove it lol
                    if pty_sess.as_ref().map(|s| s.id) != Some(id) {
                        continue;
                    }
                    let name = ui.active_name.take().unwrap_or_else(|| "job".to_string());
                    ui.history.push(HistoryEntry {
                        name,
                        code,
                        elapsed,
                    });
                    ui.history_selected = 0;
                    ui.history_state.select(Some(0));
                    ui.status_msg = match code {
                        Some(0) => format!("exited 0 in {:.2}s.", elapsed.as_secs_f32()),
                        Some(c) => format!("exited {}. fix your code, not mine.", c),
                        None => "process vanished.".to_string(),
                    };
                    pty_sess = None;
                }
            }
        }

        while let Ok(()) = matugen_rx.try_recv() {
            // only react if we're actually on matugen. yanking someone's
            // chosen theme away because their wallpaper regenerated would
            // be rude, and they'd file a bug titled "app haunted".
            if ui.theme.name == "matugen" {
                ui.theme = Theme::by_name("matugen", ui.transparent);
                ui.status_msg = "reloaded matugen colors.".to_string();
                ui.trigger_fade();
            }
        }

        while let Ok(changed) = watch_rx.try_recv() {
            // watch never spawns over a running job. a save during a build
            // is not a request to kill the build and start it again.
            if ui.watching && pty_sess.is_none() {
                input::spawn_selected(
                    &mut ui,
                    &mut pty_sess,
                    &mut last_parser,
                    output_rect,
                    &pty_tx,
                );
                ui.status_msg = format!("watch triggered by {}", changed.display());
            }
        }

        // render() returns the *inner* output rect and we reuse it as the
        // pty size below. using the bordered outer rect would make every
        // tool wrap a couple columns early and look noticeably drunk.
        if let Err(e) = terminal.draw(|f| {
            output_rect = ui::render(f, &mut ui, pty_sess.as_ref(), last_parser.as_ref(), dt);
        }) {
            loop_result = Err(e.into());
            break;
        }

        // 33ms poll instead of blocking forever: crossterm knows nothing
        // about our pty/watch/matugen channels, and the elapsed timer +
        // fade effect need regular frames even when nobody's pressing keys.
        let polled = match event::poll(Duration::from_millis(33)) {
            Ok(v) => v,
            Err(e) => {
                loop_result = Err(e.into());
                break;
            }
        };
        let read_ev = if polled {
            match event::read() {
                Ok(v) => Some(v),
                Err(e) => {
                    loop_result = Err(e.into());
                    break;
                }
            }
        } else {
            None
        };
        if let Some(ev) = read_ev {
            match ev {
                Event::Resize(_, _) => {
                    // we ignore the resize event's own size and reuse last
                    // frame's inner rect. it'll be off by one frame at
                    // worst; the event size is the outer rect anyway.
                    if let Some(sess) = &pty_sess {
                        sess.resize(output_rect.height, output_rect.width);
                    }
                }
                Event::Mouse(m) => {
                    input::handle_mouse(
                        &mut ui,
                        &mut pty_sess,
                        &mut last_parser,
                        output_rect,
                        &pty_tx,
                        m,
                    );
                }
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    let mut ctx = input::Ctx {
                        terminal: &mut terminal,
                        ui: &mut ui,
                        pty_sess: &mut pty_sess,
                        last_parser: &mut last_parser,
                        output_rect,
                        pty_tx: &pty_tx,
                        cfg: &cfg,
                        cwd: &cwd,
                        watch_handle: &mut watch_handle,
                        watch_tx: &watch_tx,
                    };
                    if input::handle_key(&mut ctx, key) == input::Flow::Quit {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    // dropping the handle is what stops the watcher; notify doesn't
    // really offer a nicer off switch and this runs once at exit anyway.
    drop(watch_handle);
    if let Some(mut sess) = pty_sess {
        sess.kill();
    }
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    loop_result
}
