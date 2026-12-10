mod config;
mod err;
mod scan;
mod theme;
mod ui;
// @@mods2@@

use crate::config::Config;
use crate::err::Result;
use crate::ui::UiState;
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
    let mut ui = UiState::new(cwd.clone(), targets, theme, transparent);
    if let Some(e) = &cfg.load_error {
        ui.status_msg = format!("config ignored: {}", e);
    }
    // @@state@@

    loop {
        // @@dt@@
        // @@predraw@@
        terminal.draw(|f| {
            ui::render(f, &mut ui);
        })?;
        if event::poll(Duration::from_millis(33))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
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
            // @@prekeys2@@
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && key.code == KeyCode::Char('c')
            {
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
                }
                KeyCode::Char('?') => ui.show_help = true,
                KeyCode::Char('/') => ui.filter_mode = true,
                KeyCode::Char('j') | KeyCode::Down => ui.move_sel(1),
                KeyCode::Char('k') | KeyCode::Up => ui.move_sel(-1),
                // @@key_arms@@
                _ => {}
            }
        }
    }
    ratatui::restore();
    Ok(())
}
