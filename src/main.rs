use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::widgets::Paragraph;
use std::time::Duration;

fn main() {
    if let Err(e) = run() {
        eprintln!("lazytarget: {}", e);
        std::process::exit(1);
    }
}

fn run() -> std::io::Result<()> {
    let mut terminal = ratatui::init();
    loop {
        terminal.draw(|f| {
            f.render_widget(
                Paragraph::new("lazytarget\n\npress q to quit"),
                f.area(),
            );
        })?;
        if event::poll(Duration::from_millis(33))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
        {
            break;
        }
    }
    ratatui::restore();
    Ok(())
}
