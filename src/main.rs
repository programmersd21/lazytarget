// one event loop, three channels, no async runtime. i'd rather poll the
// channels every 33ms and redraw than drag tokio in just to wait on a terminal.
mod config;
mod err;
mod pty;
mod scan;
mod theme;
mod ui;
mod watch;

use crate::config::Config;
use crate::err::Result;
use crate::pty::{PtyEvent, PtySession};
use crate::theme::Theme;
use crate::ui::{Focus, HistoryEntry, InspectorTab, UiState};
use crate::watch::WatchHandle;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
};
use ratatui::layout::{Position, Rect};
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
                spawn_selected(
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
                    let pos = Position::new(m.column, m.row);
                    match m.kind {
                        MouseEventKind::Down(MouseButton::Left) => {
                            if ui.rects.tab_recipe.contains(pos) {
                                ui.inspector_tab = InspectorTab::Recipe;
                            } else if ui.rects.tab_graph.contains(pos) {
                                ui.inspector_tab = InspectorTab::Graph;
                            } else if ui.rects.targets.contains(pos) {
                                ui.focus = Focus::Targets;
                                if ui.rects.targets_inner.contains(pos) {
                                    // mouse row is viewport-relative, so click
                                    // math needs ratatui's scroll offset. forget
                                    // offset() and clicks pick the wrong row
                                    // the moment the list scrolls one screen.
                                    let row_in_view = (pos.y - ui.rects.targets_inner.y) as usize;
                                    let clicked = ui.list_state.offset() + row_in_view;
                                    if clicked < ui.filtered.len() {
                                        // crossterm doesn't give us a clean
                                        // double-click event, so we track the
                                        // last click ourselves: same row within
                                        // 400ms counts. crude, works fine.
                                        let is_double = ui
                                            .last_click
                                            .map(|(t, r)| {
                                                r == clicked
                                                    && t.elapsed() < Duration::from_millis(400)
                                            })
                                            .unwrap_or(false);
                                        ui.select_row(clicked);
                                        if is_double {
                                            ui.last_click = None;
                                            spawn_selected(
                                                &mut ui,
                                                &mut pty_sess,
                                                &mut last_parser,
                                                output_rect,
                                                &pty_tx,
                                            );
                                        } else {
                                            ui.last_click = Some((Instant::now(), clicked));
                                        }
                                    }
                                }
                            } else if ui.rects.history.contains(pos) {
                                ui.focus = Focus::History;
                                if ui.rects.history_inner.contains(pos) {
                                    let row_in_view = (pos.y - ui.rects.history_inner.y) as usize;
                                    let clicked = ui.history_state.offset() + row_in_view;
                                    if clicked < ui.history.len() {
                                        ui.select_history_row(clicked);
                                    }
                                }
                            } else if ui.rects.output.contains(pos) {
                                ui.focus = Focus::Output;
                            }
                        }
                        MouseEventKind::ScrollUp => {
                            if ui.rects.output.contains(pos) {
                                if let Some(sess) = &pty_sess {
                                    sess.scroll_by(-3);
                                }
                            } else if ui.rects.history.contains(pos) {
                                ui.move_history(-1);
                            } else if ui.rects.targets.contains(pos) {
                                ui.move_sel(-1);
                            }
                        }
                        MouseEventKind::ScrollDown => {
                            if ui.rects.output.contains(pos) {
                                if let Some(sess) = &pty_sess {
                                    sess.scroll_by(3);
                                }
                            } else if ui.rects.history.contains(pos) {
                                ui.move_history(1);
                            } else if ui.rects.targets.contains(pos) {
                                ui.move_sel(1);
                            }
                        }
                        _ => {}
                    }
                }
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    // modals eat keys before any global binding sees them.
                    // forget this ordering and typing "q" into a filter
                    // quits the app, which is funny exactly once.
                    if ui.show_help {
                        if matches!(
                            key.code,
                            KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q')
                        ) {
                            ui.show_help = false;
                        }
                        continue;
                    }

                    // ctrl+letter is a shortcut, not text, so it shouldn't
                    // type "c" into the filter. we deliberately don't
                    // suppress alt+ctrl though: altgr sends both on some
                    // windows layouts and people still deserve to type @.
                    let ctrl_letter = matches!(key.code, KeyCode::Char(_))
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT);

                    if ui.filter_mode {
                        match key.code {
                            // enter/esc only leave typing mode, the query
                            // stays applied. esc = "let me navigate again",
                            // not "show me everything".
                            KeyCode::Enter | KeyCode::Esc => {
                                ui.filter_mode = false;
                            }
                            KeyCode::Backspace => {
                                ui.filter_query.pop();
                                ui.apply_filter();
                            }
                            KeyCode::Char(c) if !ctrl_letter => {
                                ui.filter_query.push(c);
                                ui.apply_filter();
                            }
                            _ => {}
                        }
                        continue;
                    }

                    // take()/put-back dance: most arms must restore the
                    // buffer, including the catch-all arm below. drop that
                    // restore and random keys silently eat your args input.
                    if let Some(mut buf) = ui.prompt_args.take() {
                        match key.code {
                            KeyCode::Enter => {
                                ui.extra_args = buf;
                                ui.status_msg = if ui.extra_args.is_empty() {
                                    "cleared extra args.".to_string()
                                } else {
                                    format!("args set: {}", ui.extra_args)
                                };
                            }
                            KeyCode::Esc => {}
                            KeyCode::Backspace => {
                                buf.pop();
                                ui.prompt_args = Some(buf);
                            }
                            KeyCode::Char(c) if !ctrl_letter => {
                                buf.push(c);
                                ui.prompt_args = Some(buf);
                            }
                            _ => {
                                ui.prompt_args = Some(buf);
                            }
                        }
                        continue;
                    }

                    // ctrl-c goes to the child when the output pane is
                    // focused -- that's the entire point of running in a
                    // pty. anywhere else it quits, same as q.
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.code == KeyCode::Char('c')
                    {
                        if ui.focus == Focus::Output
                            && let Some(sess) = pty_sess.as_mut()
                        {
                            sess.write_bytes(&[3]);
                            continue;
                        }
                        break;
                    }

                    match key.code {
                        KeyCode::Char('q') => break,
                        KeyCode::Char('?') => ui.show_help = true,
                        KeyCode::Char('/') => {
                            ui.filter_mode = true;
                        }
                        KeyCode::Tab => {
                            ui.focus = match ui.focus {
                                Focus::Targets => Focus::History,
                                Focus::History => Focus::Output,
                                Focus::Output => Focus::Targets,
                            };
                            ui.trigger_fade();
                        }
                        KeyCode::Char('1') => ui.inspector_tab = InspectorTab::Recipe,
                        KeyCode::Char('2') => ui.inspector_tab = InspectorTab::Graph,
                        KeyCode::Char('j') | KeyCode::Down => match ui.focus {
                            Focus::Output => {
                                if let Some(sess) = &pty_sess {
                                    sess.scroll_by(3);
                                }
                            }
                            Focus::History => ui.move_history(1),
                            Focus::Targets => ui.move_sel(1),
                        },
                        KeyCode::Char('k') | KeyCode::Up => match ui.focus {
                            Focus::Output => {
                                if let Some(sess) = &pty_sess {
                                    sess.scroll_by(-3);
                                }
                            }
                            Focus::History => ui.move_history(-1),
                            Focus::Targets => ui.move_sel(-1),
                        },
                        KeyCode::Enter => {
                            spawn_selected(
                                &mut ui,
                                &mut pty_sess,
                                &mut last_parser,
                                output_rect,
                                &pty_tx,
                            );
                        }
                        // I and e both fully leave the alternate screen
                        // first. these run real foreground programs that
                        // own the tty; ratatui writing over them afterwards
                        // would garble both outputs.
                        KeyCode::Char('I') => {
                            if let Some(t) = ui.current_target().cloned() {
                                let cmd = t.resolved_cmd(&ui.extra_args);
                                let _ = execute!(io::stdout(), DisableMouseCapture);
                                ratatui::restore();
                                let result = pty::run_interactive(&cmd, &t.cwd);
                                terminal = ratatui::init();
                                let _ = terminal.clear();
                                let _ = execute!(io::stdout(), EnableMouseCapture);
                                ui.status_msg = match result {
                                    Ok(code) => format!("interactive exited {}.", code),
                                    Err(e) => e.to_string(),
                                };
                            }
                        }
                        KeyCode::Char('e') => {
                            if let Some(t) = ui.current_target().cloned() {
                                // custom config targets have no source file
                                // (their `file` is a directory). $EDITOR on a
                                // directory is a vim error jump scare, so no.
                                if !t.file.is_file() {
                                    ui.status_msg = "no source file for this target.".to_string();
                                } else {
                                    let _ = execute!(io::stdout(), DisableMouseCapture);
                                    ratatui::restore();
                                    let result = pty::open_editor(&t.file, t.line);
                                    terminal = ratatui::init();
                                    let _ = terminal.clear();
                                    let _ = execute!(io::stdout(), EnableMouseCapture);
                                    match result {
                                        Ok(()) => {
                                            ui.set_targets(scan::discover(&cwd, &cfg));
                                            ui.status_msg = "rescanned after editor.".to_string();
                                        }
                                        Err(e) => ui.status_msg = e.to_string(),
                                    }
                                }
                            }
                        }
                        KeyCode::Char('a') => {
                            ui.prompt_args = Some(ui.extra_args.clone());
                        }
                        KeyCode::Char('y') => {
                            if let Some(t) = ui.current_target() {
                                let cmd = t.resolved_cmd(&ui.extra_args);
                                match pty::yank_osc52(&cmd) {
                                    Ok(()) => ui.status_msg = format!("yanked: {}", cmd),
                                    Err(e) => ui.status_msg = e.to_string(),
                                }
                            }
                        }
                        KeyCode::Char('w') => {
                            if ui.watching {
                                ui.watching = false;
                                watch_handle = None;
                                ui.status_msg = "watch off.".to_string();
                            } else {
                                match WatchHandle::start(&cwd, watch_tx.clone()) {
                                    Ok(h) => {
                                        watch_handle = Some(h);
                                        ui.watching = true;
                                        ui.status_msg = "watch on.".to_string();
                                    }
                                    Err(e) => ui.status_msg = e.to_string(),
                                }
                            }
                        }
                        KeyCode::Char('x') => {
                            if let Some(sess) = pty_sess.as_mut() {
                                sess.kill();
                                ui.status_msg = "sent SIGHUP. if it survives, that's between you and the kernel.".to_string();
                            }
                        }
                        KeyCode::Char('T') => {
                            ui.theme = ui.theme.next(ui.transparent);
                            ui.status_msg = format!("theme: {}", ui.theme.name);
                            ui.trigger_fade();
                        }
                        KeyCode::Char('r') => {
                            ui.set_targets(scan::discover(&cwd, &cfg));
                            ui.status_msg = format!("found {} targets.", ui.all_targets.len());
                        }
                        _ => {}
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

// one pty at a time, full stop. running a new target means the old one
// gets killed first -- running two jobs into one scrollback pane would
// be chaos nobody asked for.
fn spawn_selected(
    ui: &mut UiState,
    pty_sess: &mut Option<PtySession>,
    last_parser: &mut Option<Arc<Mutex<vt100::Parser>>>,
    output_rect: Rect,
    pty_tx: &mpsc::Sender<PtyEvent>,
) {
    let Some(t) = ui.current_target().cloned() else {
        return;
    };
    if let Some(mut old) = pty_sess.take() {
        old.kill();
    }
    let cmd = t.resolved_cmd(&ui.extra_args);
    match PtySession::spawn(
        &cmd,
        &t.cwd,
        output_rect.height,
        output_rect.width,
        pty_tx.clone(),
    ) {
        Ok(sess) => {
            ui.active_name = Some(t.name.clone());
            *last_parser = Some(Arc::clone(&sess.parser));
            *pty_sess = Some(sess);
            ui.status_msg = format!("running: {}", cmd);
            ui.trigger_fade();
        }
        Err(e) => {
            ui.active_name = None;
            ui.status_msg = e.to_string();
        }
    }
}
