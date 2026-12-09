mod config;
mod err;
mod scan;
mod theme;
// @@mods2@@

use crate::config::Config;
use crate::err::Result;
// @@imports@@
use crossterm::{
    event::{
        self, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
};
use ratatui::style::Style;
use ratatui::widgets::{Block, Paragraph};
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
    // @@uistate@@

    loop {
        // @@dt@@
        // @@predraw@@
        terminal.draw(|f| {
            let mut text = format!(
                "lazytarget  theme: {}  transparent: {}\n",
                theme_name, transparent
            );
            if targets.is_empty() {
                text.push_str("\nno targets found here.");
            }
            for t in &targets {
                text.push_str(&format!("\n{}  {}  ({})", t.name, t.cmd, t.provider.label()));
            }
            if let Some(e) = &cfg.load_error {
                text.push_str(&format!("\n\nconfig ignored: {}", e));
            }
            let block = Block::default()
                .style(Style::default().bg(theme.bg).fg(theme.fg));
            f.render_widget(Paragraph::new(text).block(block), f.area());
        })?;
        if event::poll(Duration::from_millis(33))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            // @@prekeys@@
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && key.code == KeyCode::Char('c')
            {
                break;
            }
            match key.code {
                KeyCode::Char('q') => break,
                KeyCode::Char('r') => {
                    targets = scan::discover(&cwd, &cfg);
                }
                KeyCode::Char('T') => {
                    theme = theme.next(transparent);
                }
                // @@key_arms@@
                _ => {}
            }
        }
    }
    ratatui::restore();
    Ok(())
}
