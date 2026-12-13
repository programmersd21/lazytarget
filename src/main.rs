mod config;
mod err;
mod scan;
mod theme;
mod ui;
mod pty;
mod watch;
// @@mods2@@

use crate::config::Config;
use crate::err::Result;
use crate::ui::UiState;
use crate::pty::{PtyEvent, PtySession};
use crate::ui::{Focus, InspectorTab};
use ratatui::layout::Rect;
use std::sync::{Arc, Mutex, mpsc};
use crate::watch::WatchHandle;
use std::path::PathBuf;
// @@imports@@
use crossterm::{
    event::{
        self, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
};
use std::time::Duration;

fn main() {
    if let Err(e) = run() {
        eprintln!("lazytarget: {}", e);
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut cli_theme: Option<String> = None;
    let mut cli_opaque = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("lazytarget - a minimal tui for running targets without remembering flags");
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
            "--opaque" => cli_opaque = true,
            other => return Err(err::Err::Msg(format!("unknown flag: {}", other))),
        }
    }

    let cfg = Config::load();
    let transparent = if cli_opaque { false } else { cfg.transparent };
    let theme_name = cli_theme
        .or_else(|| cfg.theme.clone())
        .unwrap_or_else(|| "auto".to_string());
    let mut theme = crate::theme::Theme::by_name(&theme_name, transparent);
    let cwd = std::env::current_dir()?;
    let mut targets = scan::discover(&cwd, &cfg);
    let mut terminal = ratatui::init();
    let _ = crossterm::execute!(
        std::io::stdout(),
        crossterm::event::EnableMouseCapture
    );
    let mut ui = UiState::new(cwd.clone(), targets, theme, transparent);
    if let Some(e) = &cfg.load_error {
        ui.status_msg = format!("config ignored: {}", e);
    }
    let (pty_tx, pty_rx) = mpsc::channel::<PtyEvent>();
    let mut pty_sess: Option<PtySession> = None;
    let mut last_parser: Option<Arc<Mutex<vt100::Parser>>> = None;
    let mut output_rect = Rect::new(0, 0, 80, 24);
    let (watch_tx, watch_rx) = mpsc::channel::<PathBuf>();
    let mut watch_handle: Option<WatchHandle> = None;
    let (matugen_tx, matugen_rx) = mpsc::channel::<()>();
    let _matugen_watch = WatchHandle::start_matugen(matugen_tx);
    let mut last_tick = std::time::Instant::now();

    loop {
        let now = std::time::Instant::now();
        let dt = now.duration_since(last_tick);
        last_tick = now;
        while let Ok(PtyEvent::Exited(id, code, elapsed)) = pty_rx.try_recv() {
            if pty_sess.as_ref().map(|s| s.id) != Some(id) {
                continue;
            }
            let name = ui.active_name.take().unwrap_or_else(|| "job".to_string());
            ui.history.push(crate::ui::HistoryEntry {
                name,
                code,
                elapsed,
            });
            ui.history_selected = 0;
            ui.history_state.select(Some(0));
            ui.status_msg = match code {
                Some(0) => format!("exited 0 in {:.2}s.", elapsed.as_secs_f32()),
                Some(c) => format!("exited {}.", c),
                None => "process vanished.".to_string(),
            };
            pty_sess = None;
        }
        while let Ok(()) = matugen_rx.try_recv() {
            if ui.theme.name == "matugen" {
                ui.theme = crate::theme::Theme::by_name("matugen", ui.transparent);
                ui.status_msg = "reloaded matugen colors.".to_string();
                ui.trigger_fade();
            }
        }
        while let Ok(changed) = watch_rx.try_recv() {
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
        terminal.draw(|f| {
            output_rect =
                ui::render(f, &mut ui, pty_sess.as_ref(), last_parser.as_ref(), dt);
        })?;
        if !event::poll(Duration::from_millis(33))? {
            continue;
        }
        let ev = event::read()?;
        match ev {
            Event::Resize(_, _) => {
                if let Some(sess) = &pty_sess {
                    sess.resize(output_rect.height, output_rect.width);
                }
            }
            Event::Mouse(m) => {
                let pos = ratatui::layout::Position::new(m.column, m.row);
                match m.kind {
                    crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                        if ui.rects.tab_recipe.contains(pos) {
                            ui.inspector_tab = InspectorTab::Recipe;
                        } else if ui.rects.tab_graph.contains(pos) {
                            ui.inspector_tab = InspectorTab::Graph;
                        } else if ui.rects.targets.contains(pos) {
                            ui.focus = Focus::Targets;
                            if ui.rects.targets_inner.contains(pos) {
                                let row_in_view = (pos.y - ui.rects.targets_inner.y) as usize;
                                let clicked = ui.list_state.offset() + row_in_view;
                                if clicked < ui.filtered.len() {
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
                                        ui.last_click = Some((std::time::Instant::now(), clicked));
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
                    crossterm::event::MouseEventKind::ScrollUp => {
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
                    crossterm::event::MouseEventKind::ScrollDown => {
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
            if ui.show_help {
                if matches!(
                    key.code,
                    KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q')
                ) {
                    ui.show_help = false;
                }
                continue;
            }
            if ui.filter_mode {
                match key.code {
                    KeyCode::Enter | KeyCode::Esc => {
                        ui.filter_mode = false;
                    }
                    KeyCode::Backspace => {
                        ui.filter_query.pop();
                        ui.apply_filter();
                    }
                    KeyCode::Char(c) => {
                        ui.filter_query.push(c);
                        ui.apply_filter();
                    }
                    _ => {}
                }
                continue;
            }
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
                    KeyCode::Char(c) => {
                        buf.push(c);
                        ui.prompt_args = Some(buf);
                    }
                    _ => {
                        ui.prompt_args = Some(buf);
                    }
                }
                continue;
            }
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
                KeyCode::Char('r') => {
                    ui.set_targets(scan::discover(&cwd, &cfg));
                    ui.status_msg = format!("found {} targets.", ui.all_targets.len());
                }
                KeyCode::Char('T') => {
                    ui.theme = ui.theme.next(ui.transparent);
                    ui.status_msg = format!("theme: {}", ui.theme.name);
                    ui.trigger_fade();
                }
                KeyCode::Char('?') => ui.show_help = true,
                KeyCode::Char('/') => ui.filter_mode = true,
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
                KeyCode::Tab => {
                    ui.focus = match ui.focus {
                        Focus::Targets => Focus::History,
                        Focus::History => Focus::Output,
                        Focus::Output => Focus::Targets,
                    };
                                    ui.trigger_fade();
                }
                KeyCode::Enter => {
                    spawn_selected(
                        &mut ui,
                        &mut pty_sess,
                        &mut last_parser,
                        output_rect,
                        &pty_tx,
                    );
                }
                KeyCode::Char('x') => {
                    if let Some(sess) = pty_sess.as_mut() {
                        sess.kill();
                        ui.status_msg = "sent SIGHUP.".to_string();
                    }
                }
                KeyCode::Char('1') => ui.inspector_tab = InspectorTab::Recipe,
                KeyCode::Char('2') => ui.inspector_tab = InspectorTab::Graph,
                KeyCode::Char('I') => {
                    if let Some(t) = ui.current_target().cloned() {
                        let cmd = t.resolved_cmd(&ui.extra_args);
                        let _ = crossterm::execute!(
                            std::io::stdout(),
                            crossterm::event::DisableMouseCapture
                        );
                        ratatui::restore();
                        let result = crate::pty::run_interactive(&cmd, &t.cwd);
                        terminal = ratatui::init();
                        let _ = terminal.clear();
                        let _ = crossterm::execute!(
                            std::io::stdout(),
                            crossterm::event::EnableMouseCapture
                        );
                        ui.status_msg = match result {
                            Ok(code) => format!("interactive exited {}.", code),
                            Err(e) => e.to_string(),
                        };
                    }
                }
                KeyCode::Char('e') => {
                    if let Some(t) = ui.current_target().cloned() {
                        if !t.file.is_file() {
                            ui.status_msg = "no source file for this target.".to_string();
                        } else {
                            let _ = crossterm::execute!(
                                std::io::stdout(),
                                crossterm::event::DisableMouseCapture
                            );
                            ratatui::restore();
                            let result = crate::pty::open_editor(&t.file, t.line);
                            terminal = ratatui::init();
                            let _ = terminal.clear();
                            let _ = crossterm::execute!(
                                std::io::stdout(),
                                crossterm::event::EnableMouseCapture
                            );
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
                        match crate::pty::yank_osc52(&cmd) {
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
                // @@key_arms@@
                _ => {}
            }
            }
            _ => {}
        }
    }
    drop(watch_handle);
    if let Some(mut sess) = pty_sess {
        sess.kill();
    }
    let _ = crossterm::execute!(
        std::io::stdout(),
        crossterm::event::DisableMouseCapture
    );
    ratatui::restore();
    Ok(())
}

// one pty at a time: running a new target kills the old one first.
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
