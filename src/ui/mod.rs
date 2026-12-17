use crate::scan::Target;
use crate::theme::Theme;
use ratatui::{layout::Rect, widgets::ListState};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tachyonfx::{Effect, Interpolation, fx};

mod render;

pub use render::render;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Targets,
    History,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Recipe,
    Graph,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub name: String,
    pub code: Option<i32>,
    pub elapsed: Duration,
}

// these rects are written during render and read back by the mouse
// handler on the next frame. that's the entire synchronization story
// and it works because rendering and input both happen on this one
// thread. don't add threads touching this without rethinking it.
#[derive(Debug, Clone, Default)]
pub struct LayoutRects {
    pub targets: Rect,
    pub targets_inner: Rect,
    pub inspector: Rect,
    pub history: Rect,
    pub history_inner: Rect,
    pub tab_recipe: Rect,
    pub tab_graph: Rect,
    pub output: Rect,
    pub output_inner: Rect,
}

pub struct UiState {
    pub root_dir: PathBuf,
    pub all_targets: Vec<Target>,
    // indices into all_targets, not clones of the targets. filtering
    // runs on every keystroke; copying structs around for that would
    // be wasteful, and indices let set_targets swap the vec wholesale
    // and just re-derive this list.
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub list_state: ListState,
    pub focus: Focus,
    pub inspector_tab: InspectorTab,
    pub history: Vec<HistoryEntry>,
    pub history_selected: usize,
    pub history_state: ListState,
    pub theme: Theme,
    pub transparent: bool,
    pub show_help: bool,
    pub prompt_args: Option<String>,
    pub extra_args: String,
    pub filter_mode: bool,
    pub filter_query: String,
    pub status_msg: String,
    pub watching: bool,
    pub active_name: Option<String>,
    pub fade_fx: Option<Effect>,
    pub rects: LayoutRects,
    pub last_click: Option<(Instant, usize)>,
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
            inspector_tab: InspectorTab::Recipe,
            history: Vec::new(),
            history_selected: 0,
            history_state: ListState::default(),
            theme,
            transparent,
            show_help: false,
            prompt_args: None,
            extra_args: String::new(),
            filter_mode: false,
            filter_query: String::new(),
            status_msg: String::from("ready"),
            watching: false,
            active_name: None,
            fade_fx: None,
            rects: LayoutRects::default(),
            last_click: None,
        }
    }

    pub fn set_targets(&mut self, targets: Vec<Target>) {
        self.all_targets = targets;
        self.apply_filter();
    }

    // plain substring match, deliberately. yes the help used to say
    // "fuzzy" and no, it never was fuzzy. renaming the help was easier
    // than writing a fuzzy matcher nobody asked for.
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
        // selection resets on every apply. slightly annoying if you
        // backspace one char and lose your row, but keeping an index
        // into a list that just shrank is how you get panics.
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

    // clamp, don't wrap. wrapping feels clever in file managers; here,
    // holding j at the bottom and teleporting to the top is just rude.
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

    pub fn move_history(&mut self, delta: isize) {
        if self.history.is_empty() {
            return;
        }
        let len = self.history.len() as isize;
        let next = (self.history_selected as isize + delta).clamp(0, len - 1) as usize;
        self.history_selected = next;
        self.history_state.select(Some(next));
    }

    pub fn select_history_row(&mut self, row: usize) {
        if row < self.history.len() {
            self.history_selected = row;
            self.history_state.select(Some(row));
        }
    }

    pub fn trigger_fade(&mut self) {
        self.fade_fx = Some(fx::fade_from_fg(
            self.theme.surface,
            (120, Interpolation::QuadOut),
        ));
    }
}
