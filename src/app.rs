use std::io;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::add::{self, CreateOptions, looks_like_add_target, normalize_pasted};
use crate::config::{Favorite, FavoritesFile, load_favorites};
use crate::executor::run_favorite;
use crate::fuzzy;
use crate::path_complete;

const MATCH_LIMIT: usize = 12;
const LOG_LINES: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptMode {
    Launch,
    Add,
}

pub struct App {
    favorites: Vec<Favorite>,
    search_haystack: Vec<String>,
    input: String,
    matches: Vec<fuzzy::MatchResult>,
    selection: usize,
    log: Vec<String>,
    status: String,
    config_path: String,
    list_state: ListState,
    mode: PromptMode,
    tab_cycle: usize,
}

impl App {
    pub fn new() -> Result<Self> {
        let file = load_favorites()?;
        let config_path = crate::config::favorites_path()?
            .display()
            .to_string();
        Ok(Self::from_file(file, config_path))
    }

    fn from_file(file: FavoritesFile, config_path: String) -> Self {
        let search_haystack = file
            .favorites
            .iter()
            .map(|f| f.search_text())
            .collect::<Vec<_>>();
        let favorites = file.favorites;
        let mut app = Self {
            favorites,
            search_haystack,
            input: String::new(),
            matches: vec![],
            selection: 0,
            log: vec![
                "Command center ready. Type to fuzzy-match favorites.".into(),
                "Ctrl+N: add favorite · drop/paste paths, shortcuts, or URLs · Tab completes paths in add mode".into(),
                "Enter: launch/add · ↑/↓: move (launch) · Esc: clear · Ctrl+R: reload · Ctrl+Q: quit".into(),
            ],
            status: String::new(),
            config_path,
            list_state: ListState::default(),
            mode: PromptMode::Launch,
            tab_cycle: 0,
        };
        app.refresh_matches();
        app
    }

    fn reload(&mut self) -> Result<()> {
        let file = load_favorites()?;
        *self = Self::from_file(file, self.config_path.clone());
        self.push_log("Reloaded favorites.toml");
        Ok(())
    }

    fn refresh_matches(&mut self) {
        if self.mode == PromptMode::Launch {
            self.matches =
                fuzzy::fuzzy_match(&self.search_haystack, &self.input, MATCH_LIMIT);
            self.selection = 0;
        }
    }

    fn set_input(&mut self, input: String) {
        self.input = input;
        self.tab_cycle = 0;
        self.refresh_matches();
    }

    fn insert_text(&mut self, text: &str) {
        let normalized = normalize_pasted(text);
        if normalized.is_empty() {
            return;
        }
        if self.mode == PromptMode::Launch && looks_like_add_target(&normalized) {
            self.mode = PromptMode::Add;
            self.set_input(normalized);
            self.status = "Add mode (drop/paste or type path, .lnk, or URL)".into();
            return;
        }
        if self.mode == PromptMode::Add {
            self.set_input(normalized);
        } else {
            self.input.push_str(&normalized);
            self.tab_cycle = 0;
            self.refresh_matches();
        }
    }

    fn enter_add_mode(&mut self) {
        self.mode = PromptMode::Add;
        self.status = "Add mode — path, .lnk shortcut, or URL · Enter to save · Esc to cancel"
            .into();
    }

    fn leave_add_mode(&mut self) {
        self.mode = PromptMode::Launch;
        self.tab_cycle = 0;
        self.input.clear();
        self.refresh_matches();
        self.status.clear();
    }

    fn submit_add(&mut self) {
        if self.input.trim().is_empty() {
            self.status = "Type or paste a path, shortcut, or URL".into();
            return;
        }
        self.status = "Adding…".into();
        match add::create_and_save(
            &self.input,
            CreateOptions {
                label: None,
                description: None,
                fetch_url_meta: true,
            },
        ) {
            Ok(favorite) => {
                let msg = format!("Added: {} [{}]", favorite.label, favorite.id);
                self.status = msg.clone();
                self.push_log(&msg);
                if let Some(desc) = &favorite.description {
                    self.push_log(desc);
                }
                let _ = self.reload();
                self.leave_add_mode();
            }
            Err(e) => {
                let msg = format!("Could not add: {e:#}");
                self.status = msg.clone();
                self.push_log(&msg);
            }
        }
    }

    fn selected_favorite_index(&self) -> Option<usize> {
        if self.favorites.is_empty() {
            return None;
        }
        self.matches.get(self.selection).map(|m| m.index)
    }

    fn launch_selected(&mut self) {
        if self.mode == PromptMode::Add {
            self.submit_add();
            return;
        }
        if self.input.starts_with(':') {
            self.run_builtin();
            return;
        }

        let Some(idx) = self.selected_favorite_index() else {
            self.status = "No matching favorite".into();
            return;
        };
        let favorite = self.favorites[idx].clone();
        match run_favorite(&favorite) {
            Ok(msg) => {
                self.status = msg.clone();
                self.push_log(&msg);
            }
            Err(e) => {
                let msg = format!("Error: {e:#}");
                self.status = msg.clone();
                self.push_log(&msg);
            }
        }
        self.input.clear();
        self.refresh_matches();
    }

    fn run_builtin(&mut self) {
        let cmd = self.input.trim().to_lowercase();
        match cmd.as_str() {
            ":reload" | ":r" => {
                if let Err(e) = self.reload() {
                    self.push_log(&format!("Reload failed: {e:#}"));
                }
            }
            ":list" => {
                let lines: Vec<String> = self
                    .favorites
                    .iter()
                    .map(|f| format!("{} — {}", f.label, f.subtitle()))
                    .collect();
                for line in lines {
                    self.push_log(&line);
                }
            }
            ":help" | ":h" => {
                self.push_log("Builtins: :reload :list :help :config :add");
                self.push_log(&format!("Config: {}", self.config_path));
                self.push_log("Ctrl+N or :add — add via paste, drop, or path Tab-complete");
            }
            ":add" | ":a" => {
                self.enter_add_mode();
                self.input.clear();
                self.refresh_matches();
                return;
            }
            ":config" => {
                self.push_log(&format!("{}", self.config_path));
            }
            _ => self.push_log(&format!("Unknown builtin {cmd} (try :help)")),
        }
        self.input.clear();
        self.refresh_matches();
    }

    fn push_log(&mut self, line: &str) {
        self.log.push(line.to_string());
        if self.log.len() > LOG_LINES {
            let drain = self.log.len() - LOG_LINES;
            self.log.drain(0..drain);
        }
    }

    pub fn run(&mut self) -> Result<()> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableBracketedPaste)?;
        let mut terminal = ratatui::init();
        let result = self.loop_inner(&mut terminal);
        ratatui::restore();
        let _ = execute!(stdout, DisableBracketedPaste);
        disable_raw_mode()?;
        execute!(stdout, LeaveAlternateScreen)?;
        result
    }

    fn loop_inner(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        loop {
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Paste(text) => self.insert_text(&text),
                    Event::Key(key) => {
                        if key.kind != KeyEventKind::Press {
                            continue;
                        }
                        match key.code {
                            KeyCode::Char('q') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                break
                            }
                            KeyCode::Char('c')
                                if key.modifiers.contains(KeyModifiers::CONTROL) =>
                            {
                                break
                            }
                            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                let _ = self.reload();
                            }
                            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                self.enter_add_mode();
                                self.refresh_matches();
                            }
                            KeyCode::Esc => {
                                if self.mode == PromptMode::Add {
                                    self.leave_add_mode();
                                } else {
                                    self.input.clear();
                                    self.refresh_matches();
                                    self.status.clear();
                                }
                            }
                            KeyCode::Enter => self.launch_selected(),
                            KeyCode::Backspace => {
                                self.input.pop();
                                self.tab_cycle = 0;
                                self.refresh_matches();
                            }
                            KeyCode::Tab if self.mode == PromptMode::Add => {
                                if let Some(completed) =
                                    path_complete::tab_complete(&self.input, self.tab_cycle)
                                {
                                    self.set_input(completed);
                                    self.tab_cycle += 1;
                                }
                            }
                            KeyCode::Up | KeyCode::Tab
                                if self.mode == PromptMode::Launch
                                    && key.modifiers.is_empty() =>
                            {
                                if !self.matches.is_empty() && self.selection > 0 {
                                    self.selection -= 1;
                                }
                            }
                            KeyCode::Down
                            | KeyCode::Tab
                                if self.mode == PromptMode::Launch
                                    && (key.modifiers.contains(KeyModifiers::SHIFT)
                                        || matches!(key.code, KeyCode::Down)) =>
                            {
                                if !self.matches.is_empty()
                                    && self.selection + 1 < self.matches.len()
                                {
                                    self.selection += 1;
                                }
                            }
                            KeyCode::Char(c) => {
                                self.input.push(c);
                                self.tab_cycle = 0;
                                self.refresh_matches();
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(6),
                Constraint::Length(3),
            ])
            .split(area);

        let header = Paragraph::new(Line::from(vec![
            Span::styled(" command-center ", Style::default().bold()),
            Span::raw(format!(
                " · {} favorites · {}",
                self.favorites.len(),
                self.config_path
            )),
        ]))
        .block(Block::default().borders(Borders::ALL).title("Dashboard"));
        frame.render_widget(header, chunks[0]);

        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(chunks[1]);

        Self::draw_log(frame, main_chunks[0], &self.log);
        self.draw_suggestions(frame, main_chunks[1]);
        Self::draw_prompt(
            frame,
            chunks[2],
            &self.input,
            &self.status,
            self.mode,
        );
    }

    fn draw_log(frame: &mut Frame, area: Rect, log: &[String]) {
        let lines: Vec<Line> = log.iter().map(|l| Line::from(l.as_str())).collect();
        let log = Paragraph::new(lines)
            .block(Block::default().borders(Borders::ALL).title("Log"))
            .wrap(Wrap { trim: false });
        frame.render_widget(log, area);
    }

    fn draw_suggestions(&mut self, frame: &mut Frame, area: Rect) {
        if self.mode == PromptMode::Add {
            self.draw_add_preview(frame, area);
            return;
        }

        let items: Vec<ListItem> = if self.input.is_empty() {
            self.favorites
                .iter()
                .take(MATCH_LIMIT)
                .map(|f| list_item_for(f, None))
                .collect()
        } else {
            self.matches
                .iter()
                .filter_map(|m| {
                    self.favorites
                        .get(m.index)
                        .map(|f| (f, Some(&m.indices)))
                })
                .map(|(f, idx)| list_item_for(f, idx))
                .collect()
        };

        let title = if self.input.is_empty() {
            "Favorites (type to filter)"
        } else {
            "Matches"
        };
        let sel = self.selection.min(items.len().saturating_sub(1));
        self.list_state.select(if items.is_empty() { None } else { Some(sel) });

        let list = List::new(items)
            .block(Block::default().borders(Borders::ALL).title(title))
            .highlight_style(Style::default().bg(Color::Rgb(40, 40, 60)).bold())
            .highlight_symbol("▸ ");
        frame.render_stateful_widget(list, area, &mut self.list_state);
    }

    fn draw_add_preview(&self, frame: &mut Frame, area: Rect) {
        let mut lines = vec![
            Line::from("Drop or paste a Windows shortcut (.lnk), folder, program, or URL."),
            Line::from("Tab completes paths · Enter saves · Esc cancels"),
        ];
        if !self.input.trim().is_empty() {
            match add::preview(&self.input) {
                Ok(p) => {
                    lines.push(Line::from(""));
                    lines.push(Line::from(vec![
                        Span::styled("Kind: ", Style::default().fg(Color::DarkGray)),
                        Span::raw(p.kind_label),
                    ]));
                    lines.push(Line::from(vec![
                        Span::styled("Label: ", Style::default().fg(Color::DarkGray)),
                        Span::raw(p.label),
                    ]));
                    lines.push(Line::from(vec![
                        Span::styled("Target: ", Style::default().fg(Color::DarkGray)),
                        Span::raw(p.target),
                    ]));
                    if let Some(desc) = p.description {
                        lines.push(Line::from(vec![
                            Span::styled("Description: ", Style::default().fg(Color::DarkGray)),
                            Span::raw(desc),
                        ]));
                    }
                }
                Err(e) => {
                    lines.push(Line::from(""));
                    lines.push(Line::from(Span::styled(
                        format!("{e:#}"),
                        Style::default().fg(Color::Yellow),
                    )));
                }
            }
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .title("Add favorite");
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_prompt(
        frame: &mut Frame,
        area: Rect,
        input: &str,
        status: &str,
        mode: PromptMode,
    ) {
        let prefix = if mode == PromptMode::Add {
            Span::styled("+ › ", Style::default().fg(Color::Green).bold())
        } else {
            Span::styled("› ", Style::default().fg(Color::Cyan).bold())
        };
        let prompt_line = Line::from(vec![
            prefix,
            Span::raw(input),
            Span::styled(
                "█",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::SLOW_BLINK),
            ),
        ]);
        let status_suffix = if status.is_empty() {
            String::new()
        } else {
            format!(" │ {status}")
        };
        let title = if mode == PromptMode::Add {
            format!("Add{status_suffix}")
        } else {
            format!("Prompt{status_suffix}")
        };
        let block = Block::default().borders(Borders::ALL).title(title);
        frame.render_widget(Paragraph::new(prompt_line).block(block), area);
    }
}

fn list_item_for(favorite: &Favorite, match_indices: Option<&Vec<u32>>) -> ListItem<'static> {
    let label_line = if let Some(indices) = match_indices {
        highlight_indices(&favorite.label, indices)
    } else {
        Line::from(favorite.label.clone())
    };

    let mut lines = vec![label_line];
    if let Some(desc) = &favorite.description {
        lines.push(Line::from(Span::styled(
            desc.clone(),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.push(Line::from(Span::styled(
        favorite.subtitle(),
        Style::default().fg(Color::DarkGray),
    )));
    ListItem::new(lines)
}

fn highlight_indices(text: &str, indices: &[u32]) -> Line<'static> {
    let chars: Vec<char> = text.chars().collect();
    let mut idx_set: std::collections::HashSet<u32> = indices.iter().copied().collect();
    let mut spans = Vec::new();
    for (i, ch) in chars.iter().enumerate() {
        let style = if idx_set.remove(&(i as u32)) {
            Style::default().bold().fg(Color::Yellow)
        } else {
            Style::default()
        };
        spans.push(Span::styled(ch.to_string(), style));
    }
    Line::from(spans)
}