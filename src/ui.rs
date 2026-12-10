use crate::scan::{Provider, Target};
use crate::theme::Theme;
use crate::pty::PtySession;
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, ListState, Padding, Paragraph, Widget,
        Wrap,
    },
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Targets,
    Output,
}

#[derive(Debug, Clone, Default)]
pub struct LayoutRects {
    pub targets: Rect,
    pub output: Rect,
    pub output_inner: Rect,
}

pub struct UiState {
    pub root_dir: PathBuf,
    pub all_targets: Vec<Target>,
    // indices into all_targets, not clones: filtering runs on every
    // keystroke and set_targets swaps the vec wholesale.
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub list_state: ListState,
    pub focus: Focus,
    pub theme: Theme,
    pub transparent: bool,
    pub show_help: bool,
    pub extra_args: String,
    pub filter_mode: bool,
    pub filter_query: String,
    pub status_msg: String,
    pub active_name: Option<String>,
    pub rects: LayoutRects,
}

impl UiState {
    pub fn new(root_dir: PathBuf, targets: Vec<Target>, theme: Theme, transparent: bool) -> Self {
        let filtered: Vec<usize> = (0..targets.len()).collect();
        let mut list_state = ListState::default();
        if !filtered.is_empty() {
            list_state.select(Some(0));
        }
        Self {
            root_dir,
            all_targets: targets,
            filtered,
            selected: 0,
            list_state,
            focus: Focus::Targets,
            theme,
            transparent,
            show_help: false,
            extra_args: String::new(),
            filter_mode: false,
            filter_query: String::new(),
            status_msg: String::from("ready"),
            active_name: None,
            rects: LayoutRects::default(),
        }
    }

    pub fn set_targets(&mut self, targets: Vec<Target>) {
        self.all_targets = targets;
        self.apply_filter();
    }

    // plain substring match, deliberately. yes the help used to say
    // "fuzzy" and no, it never was fuzzy.
    pub fn apply_filter(&mut self) {
        let q = self.filter_query.trim().to_lowercase();
        if q.is_empty() {
            self.filtered = (0..self.all_targets.len()).collect();
        } else {
            self.filtered = self
                .all_targets
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    t.name.to_lowercase().contains(&q)
                        || t.provider.label().contains(&q)
                        || t.cmd.to_lowercase().contains(&q)
                })
                .map(|(i, _)| i)
                .collect();
        }
        self.selected = 0;
        self.list_state.select(if self.filtered.is_empty() {
            None
        } else {
            Some(0)
        });
    }

    pub fn current_target(&self) -> Option<&Target> {
        let idx = *self.filtered.get(self.selected)?;
        self.all_targets.get(idx)
    }

    // clamp, don't wrap. holding j at the bottom and teleporting to
    // the top is just rude.
    pub fn move_sel(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let len = self.filtered.len() as isize;
        let next = (self.selected as isize + delta).clamp(0, len - 1) as usize;
        self.selected = next;
        self.list_state.select(Some(next));
    }

    pub fn select_row(&mut self, row: usize) {
        if row < self.filtered.len() {
            self.selected = row;
            self.list_state.select(Some(row));
        }
    }
}

pub fn render(
    f: &mut Frame,
    ui: &mut UiState,
    pty: Option<&PtySession>,
    last_parser: Option<&Arc<Mutex<vt100::Parser>>>,
) -> Rect {
    let area = f.area();
    let root_bg = Block::default().style(Style::default().bg(ui.theme.bg).fg(ui.theme.fg));
    f.render_widget(root_bg, area);

    let margin = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(20),
            Constraint::Length(1),
        ])
        .split(area)[1];

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(1),
        ])
        .split(margin);

    render_header(f, outer[0], ui, pty);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(35),
            Constraint::Length(1),
            Constraint::Min(20),
        ])
        .split(outer[1]);

    ui.rects.targets = cols[0];
    ui.rects.output = cols[2];
    render_targets(f, cols[0], ui);
    let output_inner = render_output(f, cols[2], ui, last_parser);
    ui.rects.output_inner = output_inner;

    render_footer(f, outer[2], ui);
    output_inner
}

fn short_home(p: &Path) -> String {
    // empty HOME happens in cursed container setups and strip_prefix("")
    // would happily produce a mangled "~/..." path. guard the empty case.
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
        && let Ok(rel) = p.strip_prefix(&home)
    {
        return format!("~/{}", rel.display());
    }
    p.display().to_string()
}

fn render_header(f: &mut Frame, area: Rect, ui: &UiState, pty: Option<&PtySession>) {
    let status_span = if let Some(sess) = pty {
        const SPIN: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let frame_idx = (sess.started_at.elapsed().as_millis() / 80) as usize % SPIN.len();
        let name = ui.active_name.as_deref().unwrap_or("job");
        Span::styled(
            format!(
                "{} running {} {:.1}s",
                SPIN[frame_idx],
                name,
                sess.started_at.elapsed().as_secs_f32()
            ),
            Style::default()
                .fg(ui.theme.warn)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled("idle", Style::default().fg(ui.theme.muted))
    };

    let left_line = Line::from(vec![
        Span::styled(
            " lazytarget",
            Style::default()
                .fg(ui.theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}", short_home(&ui.root_dir)),
            Style::default().fg(ui.theme.muted),
        ),
    ]);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(40)])
        .split(area);

    f.render_widget(Paragraph::new(left_line), cols[0]);
    f.render_widget(
        Paragraph::new(Line::from(status_span)).alignment(ratatui::layout::Alignment::Right),
        cols[1],
    );
}
fn render_targets(f: &mut Frame, area: Rect, ui: &mut UiState) {
    let focused = ui.focus == Focus::Targets;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .padding(Padding::new(1, 1, 0, 0))
        .border_style(Style::default().fg(if focused {
            ui.theme.accent
        } else {
            ui.theme.border
        }))
        .title(Span::styled(
            " targets ",
            Style::default()
                .fg(if focused {
                    ui.theme.accent
                } else {
                    ui.theme.fg
                })
                .add_modifier(Modifier::BOLD),
        ));


    if ui.filtered.is_empty() {
        let msg = if ui.all_targets.is_empty() {
            "nothing to run here. either this repo does nothing or you're lost."
        } else {
            "no targets match that filter."
        };
        let empty = Paragraph::new(msg)
            .style(Style::default().fg(ui.theme.muted))
            .wrap(Wrap { trim: true })
            .block(block);
        f.render_widget(empty, area);
        return;
    }

    let items: Vec<ListItem> = ui
        .filtered
        .iter()
        .enumerate()
        .filter_map(|(row_idx, &idx)| ui.all_targets.get(idx).map(|t| (row_idx, t)))
        .map(|(row_idx, t)| {
            let is_sel = row_idx == ui.selected;
            let bar = if is_sel {
                Span::styled("▎ ", Style::default().fg(ui.theme.accent))
            } else {
                Span::raw("  ")
            };
            let meta = if t.cwd != ui.root_dir {
                t.cwd
                    .strip_prefix(&ui.root_dir)
                    .unwrap_or(&t.cwd)
                    .display()
                    .to_string()
            } else {
                String::new()
            };

            let badge_color = match t.provider {
                Provider::Make => ui.theme.warn,
                Provider::Just => ui.theme.badge_just,
                Provider::Pkg => ui.theme.ok,
                Provider::Cargo => ui.theme.err,
                Provider::Task => ui.theme.badge_task,
                Provider::Custom => ui.theme.accent,
            };

            // selected styling lives on the spans (see the list below),
            // so the highlight starts at the badge instead of bleeding
            // left past the bar to the border.
            let gap_style = if is_sel {
                Style::default().bg(ui.theme.surface_hi)
            } else {
                Style::default()
            };
            let name_style = if is_sel {
                Style::default()
                    .fg(ui.theme.fg)
                    .bg(ui.theme.surface_hi)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(ui.theme.fg)
            };
            let meta_style = if is_sel {
                Style::default()
                    .fg(ui.theme.muted)
                    .bg(ui.theme.surface_hi)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(ui.theme.muted)
            };

            ListItem::new(Line::from(vec![
                bar,
                Span::styled(
                    format!(" {:<5} ", t.provider.label()),
                    Style::default()
                        .bg(badge_color)
                        .fg(Color::Black)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" ", gap_style),
                Span::styled(t.name.clone(), name_style),
                if meta.is_empty() {
                    Span::raw("")
                } else {
                    Span::styled(format!("  {}", meta), meta_style)
                },
            ]))
        })
        .collect();

    // no highlight_style here on purpose: ratatui paints that across
    // the whole row, so the bg strip bleeds left past the bar to the
    // border and right across the empty pane. the selected spans
    // carry their own bg instead (see above) -- highlight starts at
    // the badge and ends at the text, where it belongs.
    let list = List::new(items).block(block);

    f.render_stateful_widget(list, area, &mut ui.list_state);
}

fn render_output(
    f: &mut Frame,
    area: Rect,
    ui: &UiState,
    last_parser: Option<&Arc<Mutex<vt100::Parser>>>,
) -> Rect {
    let focused = ui.focus == Focus::Output;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .padding(Padding::new(1, 1, 0, 0))
        .border_style(Style::default().fg(if focused {
            ui.theme.accent
        } else {
            ui.theme.border
        }))
        .title(Span::styled(
            " output ",
            Style::default()
                .fg(if focused {
                    ui.theme.accent
                } else {
                    ui.theme.fg
                })
                .add_modifier(Modifier::BOLD),
        ));

    let inner = block.inner(area);
    f.render_widget(block, area);

    // last_parser intentionally outlives the session that made it, so a
    // finished job's final screen stays frozen in this pane.
    if let Some(parser_arc) = last_parser {
        if let Ok(parser) = parser_arc.lock() {
            let screen_widget = VtScreenWidget {
                screen: parser.screen(),
                theme: &ui.theme,
            };
            f.render_widget(screen_widget, inner);
        }
    } else {
        let msg = Paragraph::new("no output yet. press enter to run.")
            .style(Style::default().fg(ui.theme.muted))
            .wrap(Wrap { trim: true });
        f.render_widget(msg, inner);
    }

    inner
}

fn render_footer(f: &mut Frame, area: Rect, ui: &UiState) {
    if ui.filter_mode {
        let line = Line::from(vec![
            Span::styled(
                "/ ",
                Style::default()
                    .fg(ui.theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(ui.filter_query.clone(), Style::default().fg(ui.theme.fg)),
        ]);
        f.render_widget(Paragraph::new(line), area);
        return;
    }

    let keycap = |k: &'static str| {
        Span::styled(
            k,
            Style::default()
                .fg(ui.theme.fg)
                .add_modifier(Modifier::BOLD),
        )
    };
    let lbl =
        |s: &'static str| Span::styled(format!(" {}  ", s), Style::default().fg(ui.theme.muted));

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(20), Constraint::Length(20)])
        .split(area);

    let left = Line::from(vec![
        keycap("enter"),
        lbl("run"),
        keycap("x"),
        lbl("kill"),
        keycap("j/k"),
        lbl("move"),
        keycap("/"),
        lbl("filter"),
        keycap("tab"),
        lbl("pane"),
        keycap("T"),
        lbl("theme"),
        keycap("?"),
        lbl("help"),
    ]);

    f.render_widget(Paragraph::new(left), cols[0]);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            ui.theme.name,
            Style::default().fg(ui.theme.muted),
        )))
        .alignment(ratatui::layout::Alignment::Right),
        cols[1],
    );
}


fn render_help_modal(f: &mut Frame, area: Rect, ui: &UiState) {
    let popup = centered_rect(64, 72, area);
    f.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .padding(Padding::new(1, 1, 0, 0))
        .border_style(Style::default().fg(ui.theme.accent))
        .style(Style::default().bg(ui.theme.bg))
        .title(Span::styled(
            " help (? to close) ",
            Style::default()
                .fg(ui.theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    let rows = [
        ("j/k, up/down", "move selection or scroll output"),
        ("/", "filter targets"),
        ("enter", "run target in embedded pty"),
        ("x", "send SIGHUP to running target"),
        ("tab", "cycle focus (targets / output)"),
        ("T", "cycle theme"),
        ("r", "rescan targets"),
        ("q", "quit"),
    ];
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, desc)| {
            Line::from(vec![
                Span::styled(
                    format!(" {:<14} ", k),
                    Style::default()
                        .fg(ui.theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(*desc, Style::default().fg(ui.theme.fg)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines).block(block), popup);
}


fn centered_rect(pct_x: u16, pct_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - pct_y) / 2),
            Constraint::Percentage(pct_y),
            Constraint::Percentage((100 - pct_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - pct_x) / 2),
            Constraint::Percentage(pct_x),
            Constraint::Percentage((100 - pct_x) / 2),
        ])
        .split(vert[1])[1]
}

struct VtScreenWidget<'a> {
    screen: &'a vt100::Screen,
    theme: &'a Theme,
}

// we draw cell-by-cell instead of handing ratatui a Paragraph because
// vt100 cells carry their own fg/bg/attrs per cell. writing every cell
// in the area (including blanks) also stops leftovers from the previous
// frame peeking through, which otherwise happens in the worst way.
impl<'a> Widget for VtScreenWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let (rows, cols) = self.screen.size();
        let max_y = area.height.min(rows.get());
        let max_x = area.width.min(cols.get());

        for y in 0..max_y {
            for x in 0..max_x {
                let Some(cell) = self.screen.cell(y, x) else {
                    continue;
                };
                let mut style = Style::default()
                    .fg(vt_color(cell.fgcolor(), self.theme))
                    .bg(vt_color(cell.bgcolor(), self.theme));
                if cell.bold() {
                    style = style.add_modifier(Modifier::BOLD);
                }
                if cell.italic() {
                    style = style.add_modifier(Modifier::ITALIC);
                }
                if cell.underline() {
                    style = style.add_modifier(Modifier::UNDERLINED);
                }
                if cell.inverse() {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                let sym = cell.contents();
                let dst = &mut buf[(area.x + x, area.y + y)];
                dst.set_symbol(if sym.is_empty() { " " } else { sym });
                dst.set_style(style);
            }
        }
    }
}

// normal and bright ansi colors collapse onto the same theme slot on
// purpose. the default terminal palette looks muddy next to a themed
// ui and tools like cargo lean on green/yellow/red being obvious. past
// 15 we leave indexed colors alone; apps that asked for palette slot
// 200 meant it, probably.
fn vt_color(c: vt100::Color, theme: &Theme) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(0) => theme.surface,
        vt100::Color::Idx(1 | 9) => theme.err,
        vt100::Color::Idx(2 | 10) => theme.ok,
        vt100::Color::Idx(3 | 11) => theme.warn,
        vt100::Color::Idx(4 | 12) => theme.accent,
        vt100::Color::Idx(5 | 13) => theme.badge_just,
        vt100::Color::Idx(6 | 14) => theme.badge_task,
        vt100::Color::Idx(7 | 15) => theme.fg,
        vt100::Color::Idx(8) => theme.muted,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}
