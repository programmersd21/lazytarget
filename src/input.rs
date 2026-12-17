use crate::config::Config;
use crate::pty::{PtyEvent, PtySession};
use crate::ui::{Focus, InspectorTab, UiState};
use crate::watch::WatchHandle;
use crossterm::{
    event::{
        DisableMouseCapture, EnableMouseCapture, KeyCode, KeyEvent, KeyModifiers, MouseButton,
        MouseEvent, MouseEventKind,
    },
    execute,
};
use ratatui::DefaultTerminal;
use ratatui::layout::{Position, Rect};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Next,
    Quit,
}

pub struct Ctx<'a> {
    pub terminal: &'a mut DefaultTerminal,
    pub ui: &'a mut UiState,
    pub pty_sess: &'a mut Option<PtySession>,
    pub last_parser: &'a mut Option<Arc<Mutex<vt100::Parser>>>,
    pub output_rect: Rect,
    pub pty_tx: &'a mpsc::Sender<PtyEvent>,
    pub cfg: &'a Config,
    pub cwd: &'a Path,
    pub watch_handle: &'a mut Option<WatchHandle>,
    pub watch_tx: &'a mpsc::Sender<PathBuf>,
}

pub fn handle_mouse(
    ui: &mut UiState,
    pty_sess: &mut Option<PtySession>,
    last_parser: &mut Option<Arc<Mutex<vt100::Parser>>>,
    output_rect: Rect,
    pty_tx: &mpsc::Sender<PtyEvent>,
    m: MouseEvent,
) {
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
                            .map(|(t, r)| r == clicked && t.elapsed() < Duration::from_millis(400))
                            .unwrap_or(false);
                        ui.select_row(clicked);
                        if is_double {
                            ui.last_click = None;
                            spawn_selected(ui, pty_sess, last_parser, output_rect, pty_tx);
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

pub fn handle_key(ctx: &mut Ctx, key: KeyEvent) -> Flow {
    let terminal = &mut *ctx.terminal;
    let ui = &mut *ctx.ui;
    let pty_sess = &mut *ctx.pty_sess;
    let last_parser = &mut *ctx.last_parser;
    let cfg = ctx.cfg;
    let cwd = ctx.cwd;
    let watch_handle = &mut *ctx.watch_handle;
    let watch_tx = ctx.watch_tx;
    let output_rect = ctx.output_rect;
    let pty_tx = ctx.pty_tx;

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
        return Flow::Next;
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
        return Flow::Next;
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
        return Flow::Next;
    }

    // ctrl-c goes to the child when the output pane is
    // focused -- that's the entire point of running in a
    // pty. anywhere else it quits, same as q.
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        if ui.focus == Focus::Output
            && let Some(sess) = pty_sess.as_mut()
        {
            sess.write_bytes(&[3]);
            return Flow::Next;
        }
        return Flow::Quit;
    }

    match key.code {
        KeyCode::Char('q') => return Flow::Quit,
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
            spawn_selected(ui, pty_sess, last_parser, output_rect, pty_tx);
        }
        // I and e both fully leave the alternate screen
        // first. these run real foreground programs that
        // own the tty; ratatui writing over them afterwards
        // would garble both outputs.
        KeyCode::Char('I') => {
            if let Some(t) = ui.current_target().cloned() {
                let (cmd, envs) = t.exec_parts(&ui.extra_args);
                let _ = execute!(io::stdout(), DisableMouseCapture);
                ratatui::restore();
                let result = crate::pty::run_interactive(&cmd, &t.cwd, &envs);
                *terminal = ratatui::init();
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
                    let result = crate::pty::open_editor(&t.file, t.line);
                    *terminal = ratatui::init();
                    let _ = terminal.clear();
                    let _ = execute!(io::stdout(), EnableMouseCapture);
                    match result {
                        Ok(()) => {
                            ui.set_targets(crate::scan::discover(cwd, cfg));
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
                *watch_handle = None;
                ui.status_msg = "watch off.".to_string();
            } else {
                match WatchHandle::start(&crate::scan::watch_root(cwd), watch_tx.clone()) {
                    Ok(h) => {
                        *watch_handle = Some(h);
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
                ui.status_msg =
                    "sent SIGHUP. if it survives, that's between you and the kernel.".to_string();
            }
        }
        KeyCode::Char('T') => {
            ui.theme = ui.theme.next(ui.transparent);
            ui.status_msg = format!("theme: {}", ui.theme.name);
            ui.trigger_fade();
        }
        KeyCode::Char('r') => {
            ui.set_targets(crate::scan::discover(cwd, cfg));
            ui.status_msg = format!("found {} targets.", ui.all_targets.len());
        }
        _ => {}
    };
    Flow::Next
}

// one pty at a time, full stop. running a new target means the old one
// gets killed first -- running two jobs into one scrollback pane would
// be chaos nobody asked for.
pub fn spawn_selected(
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
    let (cmd, envs) = t.exec_parts(&ui.extra_args);
    let display_cmd = t.resolved_cmd(&ui.extra_args);
    match PtySession::spawn(
        &cmd,
        &t.cwd,
        output_rect.height,
        output_rect.width,
        pty_tx.clone(),
        &envs,
    ) {
        Ok(sess) => {
            ui.active_name = Some(t.name.clone());
            *last_parser = Some(Arc::clone(&sess.parser));
            *pty_sess = Some(sess);
            ui.status_msg = format!("running: {}", display_cmd);
            ui.trigger_fade();
        }
        Err(e) => {
            ui.active_name = None;
            ui.status_msg = e.to_string();
        }
    }
}
