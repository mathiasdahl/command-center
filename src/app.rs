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
use crate::config::{
    Favorite, FavoriteKind, FavoritesFile, load_favorites, set_favorite_label,
    update_favorite_program,
};
use crate::edit::{ProgramEditDraft, ProgramEditField};
use crate::executor::{FolderOpenAs, run_favorite};
use crate::fuzzy;
use crate::path_complete;
use crate::usage::UsageStore;

const MATCH_LIMIT: usize = 12;
const LOG_LINES: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptMode {
    Launch,
    Add,
    Rename,
    EditProgram,
}

struct EditProgramState {
    id: String,
    field: ProgramEditField,
    draft: ProgramEditDraft,
}

pub struct App {
    favorites: Vec<Favorite>,
    search_haystack: Vec<String>,
    input: String,
    input_cursor: usize,
    matches: Vec<fuzzy::MatchResult>,
    selection: usize,
    log: Vec<String>,
    status: String,
    config_path: String,
    list_state: ListState,
    mode: PromptMode,
    rename_id: Option<String>,
    edit_program: Option<EditProgramState>,
    tab_cycle: usize,
    /// Tab cycles this when the highlighted favorite is a folder (launch mode).
    folder_open_as: FolderOpenAs,
    /// Favorite index last seen for folder open-as (reset mode when highlight moves).
    folder_open_for_index: Option<usize>,
    usage: UsageStore,
}

impl App {
    pub fn new() -> Result<Self> {
        let file = load_favorites()?;
        let config_path = crate::config::favorites_path()?
            .display()
            .to_string();
        let usage = UsageStore::load()?;
        Ok(Self::from_file(file, config_path, usage))
    }

    fn from_file(file: FavoritesFile, config_path: String, usage: UsageStore) -> Self {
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
            input_cursor: 0,
            matches: vec![],
            selection: 0,
            log: vec![
                "Command center ready. Type to fuzzy-match favorites.".into(),
                "Ctrl+N: add · F2: rename · F3: edit program · drop/paste in add mode".into(),
                "Enter: launch/add · ↑/↓: move · Tab: folder open-as · Esc: clear · Ctrl+R: reload · Ctrl+Q: quit".into(),
            ],
            status: String::new(),
            config_path,
            list_state: ListState::default(),
            mode: PromptMode::Launch,
            rename_id: None,
            edit_program: None,
            tab_cycle: 0,
            folder_open_as: FolderOpenAs::default(),
            folder_open_for_index: None,
            usage,
        };
        app.refresh_matches();
        app
    }

    fn reload(&mut self) -> Result<()> {
        let file = load_favorites()?;
        let usage = UsageStore::load()?;
        *self = Self::from_file(file, self.config_path.clone(), usage);
        self.push_log("Reloaded favorites.toml");
        Ok(())
    }

    fn refresh_matches(&mut self) {
        if self.mode != PromptMode::Launch {
            return;
        }
        if self.input.is_empty() {
            let order = self.usage.sort_indices_by_frecency(&self.favorites);
            self.matches = fuzzy::matches_from_indices(&order, MATCH_LIMIT);
        } else {
            let mut matches =
                fuzzy::fuzzy_match(&self.search_haystack, &self.input, MATCH_LIMIT * 4);
            fuzzy::sort_by_frecency(&mut matches, |index| {
                self.favorites
                    .get(index)
                    .map(|f| self.usage.frecency_score(&f.id))
                    .unwrap_or(0.0)
            });
            matches.truncate(MATCH_LIMIT);
            self.matches = matches;
        }
        self.selection = 0;
        self.sync_folder_open_context();
    }

    fn selected_favorite_kind(&self) -> Option<&FavoriteKind> {
        self.selected_favorite_index()
            .and_then(|idx| self.favorites.get(idx))
            .map(|f| &f.kind)
    }

    fn is_folder_selected(&self) -> bool {
        matches!(
            self.selected_favorite_kind(),
            Some(FavoriteKind::Folder { .. })
        )
    }

    fn sync_folder_open_context(&mut self) {
        let idx = self.selected_favorite_index();
        if !matches!(
            idx.and_then(|i| self.favorites.get(i).map(|f| &f.kind)),
            Some(FavoriteKind::Folder { .. })
        ) {
            self.folder_open_for_index = None;
            return;
        }
        if self.folder_open_for_index != idx {
            self.folder_open_for_index = idx;
            self.folder_open_as = FolderOpenAs::default();
        }
    }

    fn cycle_folder_open_as(&mut self, delta: i32) {
        if !self.is_folder_selected() {
            return;
        }
        self.sync_folder_open_context();
        self.folder_open_as = if delta < 0 {
            self.folder_open_as.prev()
        } else {
            self.folder_open_as.next()
        };
        self.status = format!(
            "Open folder via {} (Tab / Shift+Tab · Enter)",
            self.folder_open_as.label()
        );
    }

    fn move_selection(&mut self, delta: i32) {
        if self.matches.is_empty() {
            return;
        }
        if delta < 0 {
            if self.selection > 0 {
                self.selection -= 1;
            }
        } else if self.selection + 1 < self.matches.len() {
            self.selection += 1;
        }
        self.sync_folder_open_context();
        if self.is_folder_selected() {
            self.status = format!(
                "Open folder via {} (Tab / Shift+Tab · Enter)",
                self.folder_open_as.label()
            );
        }
    }

    fn set_input(&mut self, input: String) {
        self.input = input;
        self.input_cursor = self.input.chars().count();
        self.tab_cycle = 0;
        self.refresh_matches();
    }

    fn clear_input(&mut self) {
        self.input.clear();
        self.input_cursor = 0;
    }

    fn move_input_cursor(&mut self, delta: isize) {
        let len = self.input.chars().count();
        let next = self.input_cursor as isize + delta;
        self.input_cursor = next.clamp(0, len as isize) as usize;
    }

    fn insert_char_at_cursor(&mut self, c: char) {
        let byte = char_cursor_byte(&self.input, self.input_cursor);
        self.input.insert(byte, c);
        self.input_cursor += 1;
    }

    fn insert_str_at_cursor(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let byte = char_cursor_byte(&self.input, self.input_cursor);
        self.input.insert_str(byte, text);
        self.input_cursor += text.chars().count();
    }

    fn backspace_at_cursor(&mut self) {
        if self.input_cursor == 0 {
            return;
        }
        let start = char_cursor_byte(&self.input, self.input_cursor - 1);
        let end = char_cursor_byte(&self.input, self.input_cursor);
        self.input.replace_range(start..end, "");
        self.input_cursor -= 1;
    }

    fn delete_at_cursor(&mut self) {
        let len = self.input.chars().count();
        if self.input_cursor >= len {
            return;
        }
        let start = char_cursor_byte(&self.input, self.input_cursor);
        let end = char_cursor_byte(&self.input, self.input_cursor + 1);
        self.input.replace_range(start..end, "");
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
        if self.mode == PromptMode::Add
            || self.mode == PromptMode::Rename
            || self.mode == PromptMode::EditProgram
        {
            self.insert_str_at_cursor(&normalized);
            self.tab_cycle = 0;
            self.refresh_matches();
        } else {
            self.insert_str_at_cursor(&normalized);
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
        self.clear_input();
        self.refresh_matches();
        self.status.clear();
    }

    fn enter_rename_mode(&mut self) {
        let Some(idx) = self.selected_favorite_index() else {
            self.status = "Select a favorite to rename".into();
            return;
        };
        let id = self.favorites[idx].id.clone();
        let label = self.favorites[idx].label.clone();
        self.rename_id = Some(id.clone());
        self.mode = PromptMode::Rename;
        self.tab_cycle = 0;
        self.set_input(label);
        self.status = format!(
            "Rename id [{id}] (unchanged) · Enter saves · Esc cancels",
        );
    }

    fn leave_rename_mode(&mut self) {
        self.mode = PromptMode::Launch;
        self.rename_id = None;
        self.tab_cycle = 0;
        self.clear_input();
        self.refresh_matches();
        self.status.clear();
    }

    fn enter_edit_program_mode(&mut self) {
        let Some(idx) = self.selected_favorite_index() else {
            self.status = "Select a program favorite to edit".into();
            return;
        };
        let favorite = self.favorites[idx].clone();
        let Some(draft) = ProgramEditDraft::from_favorite(&favorite) else {
            self.status = "Only program favorites can be edited (F3)".into();
            return;
        };
        let id = favorite.id.clone();
        self.edit_program = Some(EditProgramState {
            id: id.clone(),
            field: ProgramEditField::Label,
            draft,
        });
        self.mode = PromptMode::EditProgram;
        self.tab_cycle = 0;
        self.edit_load_input_from_draft();
        self.status = format!(
            "Edit program [{id}] · Tab/Shift+Tab fields · Ctrl+Tab completes path · Enter saves"
        );
    }

    fn leave_edit_program_mode(&mut self) {
        self.mode = PromptMode::Launch;
        self.edit_program = None;
        self.tab_cycle = 0;
        self.clear_input();
        self.refresh_matches();
        self.status.clear();
    }

    fn edit_sync_input_to_draft(&mut self) {
        if let Some(edit) = &mut self.edit_program {
            edit.draft
                .set_field(edit.field, self.input.clone());
        }
    }

    fn edit_load_input_from_draft(&mut self) {
        if let Some(edit) = &self.edit_program {
            self.set_input(edit.draft.field_value(edit.field).to_string());
        }
    }

    fn edit_advance_field(&mut self, delta: isize) {
        self.edit_sync_input_to_draft();
        if let Some(edit) = &mut self.edit_program {
            edit.field = edit.field.next(delta);
        }
        self.tab_cycle = 0;
        self.edit_load_input_from_draft();
    }

    fn edit_path_complete(&mut self) {
        if !self
            .edit_program
            .as_ref()
            .is_some_and(|e| e.field.uses_path_completion())
        {
            return;
        }
        if let Some(completed) = path_complete::tab_complete(&self.input, self.tab_cycle) {
            self.set_input(completed);
            self.tab_cycle += 1;
        }
    }

    fn submit_edit_program(&mut self) {
        let Some(mut edit) = self.edit_program.take() else {
            self.leave_edit_program_mode();
            return;
        };
        edit.draft.set_field(edit.field, self.input.clone());
        let id = edit.id;
        let field = edit.field;
        let draft = edit.draft;
        match draft.validate() {
            Ok(validated) => match update_favorite_program(
                &id,
                &validated.label,
                validated.path,
                validated.args,
                validated.cwd,
            ) {
                Ok(()) => {
                    let msg = format!("Updated program [{id}]: {}", validated.label);
                    self.status = msg.clone();
                    self.push_log(&msg);
                    let _ = self.reload();
                    self.leave_edit_program_mode();
                }
                Err(e) => {
                    self.edit_program = Some(EditProgramState { id, field, draft });
                    self.mode = PromptMode::EditProgram;
                    self.edit_load_input_from_draft();
                    let msg = format!("Could not save: {e:#}");
                    self.status = msg.clone();
                    self.push_log(&msg);
                }
            },
            Err(e) => {
                self.edit_program = Some(EditProgramState { id, field, draft });
                self.mode = PromptMode::EditProgram;
                self.edit_load_input_from_draft();
                let msg = format!("Could not save: {e:#}");
                self.status = msg.clone();
                self.push_log(&msg);
            }
        }
    }

    fn submit_rename(&mut self) {
        let Some(id) = self.rename_id.clone() else {
            self.leave_rename_mode();
            return;
        };
        let label = self.input.trim();
        if label.is_empty() {
            self.status = "Label cannot be empty".into();
            return;
        }
        match set_favorite_label(&id, label) {
            Ok(()) => {
                let msg = format!("Renamed [{id}] → {label}");
                self.status = msg.clone();
                self.push_log(&msg);
                let _ = self.reload();
                self.leave_rename_mode();
            }
            Err(e) => {
                let msg = format!("Could not rename: {e:#}");
                self.status = msg.clone();
                self.push_log(&msg);
            }
        }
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
        if self.mode == PromptMode::Rename {
            self.submit_rename();
            return;
        }
        if self.mode == PromptMode::EditProgram {
            self.submit_edit_program();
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
        let folder_open = if matches!(favorite.kind, FavoriteKind::Folder { .. }) {
            self.folder_open_as
        } else {
            FolderOpenAs::default()
        };
        match run_favorite(&favorite, folder_open) {
            Ok(msg) => {
                if let Err(e) = self.usage.record_launch(&favorite.id) {
                    self.push_log(&format!("Usage stats not saved: {e:#}"));
                }
                self.status = msg.clone();
                self.push_log(&msg);
            }
            Err(e) => {
                let msg = format!("Error: {e:#}");
                self.status = msg.clone();
                self.push_log(&msg);
            }
        }
        self.clear_input();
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
                self.push_log("Builtins: :reload :list :help :config :add :rename :edit");
                self.push_log(&format!("Config: {}", self.config_path));
                self.push_log("Ctrl+N or :add — add · F2 or :rename — label · F3 or :edit — program");
            }
            ":add" | ":a" => {
                self.enter_add_mode();
                self.clear_input();
                self.refresh_matches();
                return;
            }
            ":rename" | ":rn" => {
                self.enter_rename_mode();
                return;
            }
            ":edit" | ":e" => {
                self.enter_edit_program_mode();
                return;
            }
            ":config" => {
                self.push_log(&format!("{}", self.config_path));
            }
            _ => self.push_log(&format!("Unknown builtin {cmd} (try :help)")),
        }
        self.clear_input();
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
                            KeyCode::F(2) if self.mode == PromptMode::Launch => {
                                self.enter_rename_mode();
                            }
                            KeyCode::F(3) if self.mode == PromptMode::Launch => {
                                self.enter_edit_program_mode();
                            }
                            KeyCode::Esc => {
                                if self.mode == PromptMode::Add {
                                    self.leave_add_mode();
                                } else if self.mode == PromptMode::Rename {
                                    self.leave_rename_mode();
                                } else if self.mode == PromptMode::EditProgram {
                                    self.leave_edit_program_mode();
                                } else {
                                    self.clear_input();
                                    self.refresh_matches();
                                    self.status.clear();
                                }
                            }
                            KeyCode::Enter => self.launch_selected(),
                            KeyCode::Backspace => {
                                self.backspace_at_cursor();
                                self.tab_cycle = 0;
                                self.refresh_matches();
                            }
                            KeyCode::Delete => {
                                self.delete_at_cursor();
                                self.tab_cycle = 0;
                                self.refresh_matches();
                            }
                            KeyCode::Left => {
                                self.move_input_cursor(-1);
                            }
                            KeyCode::Right => {
                                self.move_input_cursor(1);
                            }
                            KeyCode::Home => {
                                self.input_cursor = 0;
                            }
                            KeyCode::End => {
                                self.input_cursor = self.input.chars().count();
                            }
                            KeyCode::BackTab if self.mode == PromptMode::EditProgram => {
                                self.edit_advance_field(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::EditProgram
                                    && key.modifiers.contains(KeyModifiers::SHIFT) =>
                            {
                                self.edit_advance_field(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::EditProgram
                                    && key.modifiers.contains(KeyModifiers::CONTROL) =>
                            {
                                self.edit_path_complete();
                            }
                            KeyCode::Tab if self.mode == PromptMode::EditProgram => {
                                self.edit_advance_field(1);
                            }
                            KeyCode::Tab if self.mode == PromptMode::Add => {
                                if let Some(completed) =
                                    path_complete::tab_complete(&self.input, self.tab_cycle)
                                {
                                    self.set_input(completed);
                                    self.tab_cycle += 1;
                                }
                            }
                            KeyCode::Up if self.mode == PromptMode::Launch => {
                                self.move_selection(-1);
                            }
                            KeyCode::Down if self.mode == PromptMode::Launch => {
                                self.move_selection(1);
                            }
                            KeyCode::BackTab
                                if self.mode == PromptMode::Launch
                                    && self.is_folder_selected() =>
                            {
                                self.cycle_folder_open_as(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::Launch
                                    && key.modifiers.contains(KeyModifiers::SHIFT)
                                    && self.is_folder_selected() =>
                            {
                                self.cycle_folder_open_as(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::Launch
                                    && key.modifiers.is_empty()
                                    && self.is_folder_selected() =>
                            {
                                self.cycle_folder_open_as(1);
                            }
                            KeyCode::BackTab if self.mode == PromptMode::Launch => {
                                self.move_selection(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::Launch
                                    && key.modifiers.contains(KeyModifiers::SHIFT) =>
                            {
                                self.move_selection(-1);
                            }
                            KeyCode::Tab
                                if self.mode == PromptMode::Launch && key.modifiers.is_empty() =>
                            {
                                self.move_selection(1);
                            }
                            KeyCode::Char(c) => {
                                self.insert_char_at_cursor(c);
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
            .constraints([Constraint::Percentage(39), Constraint::Percentage(61)])
            .split(chunks[1]);

        Self::draw_log(frame, main_chunks[0], &self.log);
        self.draw_suggestions(frame, main_chunks[1]);
        Self::draw_prompt(
            frame,
            chunks[2],
            &self.input,
            self.input_cursor,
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
        if self.mode == PromptMode::Rename {
            self.draw_rename_preview(frame, area);
            return;
        }
        if self.mode == PromptMode::EditProgram {
            self.draw_edit_program_preview(frame, area);
            return;
        }

        let title = if self.input.is_empty() {
            "Favorites (frecency — type to filter)"
        } else {
            "Matches"
        };
        let sel = self
            .selection
            .min(self.matches.len().saturating_sub(1));

        let items: Vec<ListItem> = self
            .matches
            .iter()
            .enumerate()
            .filter_map(|(row, m)| {
                self.favorites.get(m.index).map(|f| {
                    let highlights = if self.input.is_empty() {
                        None
                    } else {
                        Some(&m.indices)
                    };
                    let folder_open = (row == sel)
                        .then(|| match &f.kind {
                            FavoriteKind::Folder { .. } => Some(self.folder_open_as),
                            _ => None,
                        })
                        .flatten();
                    list_item_for(f, highlights, folder_open)
                })
            })
            .collect();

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

    fn draw_edit_program_preview(&self, frame: &mut Frame, area: Rect) {
        let mut lines = vec![
            Line::from("Change label, executable, args, or working directory (same as a .lnk target)."),
            Line::from("Tab / Shift+Tab: fields · Ctrl+Tab: path completion on path/cwd · Enter saves"),
        ];
        if let Some(edit) = &self.edit_program {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled("Id: ", Style::default().fg(Color::DarkGray)),
                Span::raw(edit.id.as_str()),
            ]));
            let active = edit.field;
            for field in [
                ProgramEditField::Label,
                ProgramEditField::Path,
                ProgramEditField::Args,
                ProgramEditField::Cwd,
            ] {
                let value = if field == active {
                    self.input.as_str()
                } else {
                    edit.draft.field_value(field)
                };
                let marker = if field == active { "▸ " } else { "  " };
                let name_style = if field == active {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                lines.push(Line::from(vec![
                    Span::raw(marker),
                    Span::styled(format!("{}: ", field.label()), name_style),
                    Span::raw(if value.is_empty() && field == ProgramEditField::Cwd {
                        "(none)".to_string()
                    } else {
                        value.to_string()
                    }),
                ]));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                active.hint(),
                Style::default().fg(Color::DarkGray),
            )));
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .title("Edit program");
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_rename_preview(&self, frame: &mut Frame, area: Rect) {
        let mut lines = vec![
            Line::from("Edit the display label below. The favorite id stays the same."),
            Line::from("←/→ move cursor · Enter saves · Esc cancels"),
        ];
        if let Some(id) = &self.rename_id {
            if let Some(fav) = self.favorites.iter().find(|f| f.id == *id) {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::styled("Id: ", Style::default().fg(Color::DarkGray)),
                    Span::raw(id.as_str()),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Target: ", Style::default().fg(Color::DarkGray)),
                    Span::raw(fav.subtitle()),
                ]));
            }
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .title("Rename favorite");
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }

    fn draw_prompt(
        frame: &mut Frame,
        area: Rect,
        input: &str,
        input_cursor: usize,
        status: &str,
        mode: PromptMode,
    ) {
        let prefix = match mode {
            PromptMode::Add => Span::styled("+ › ", Style::default().fg(Color::Green).bold()),
            PromptMode::Rename => Span::styled("~ › ", Style::default().fg(Color::Yellow).bold()),
            PromptMode::EditProgram => {
                Span::styled("= › ", Style::default().fg(Color::Magenta).bold())
            }
            PromptMode::Launch => Span::styled("› ", Style::default().fg(Color::Cyan).bold()),
        };
        let cursor = input_cursor.min(input.chars().count());
        let byte = char_cursor_byte(input, cursor);
        let (before, after) = input.split_at(byte);
        let cursor_style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::SLOW_BLINK);
        let prompt_line = Line::from(vec![
            prefix,
            Span::raw(before),
            Span::styled("█", cursor_style),
            Span::raw(after),
        ]);
        let status_suffix = if status.is_empty() {
            String::new()
        } else {
            format!(" │ {status}")
        };
        let title = match mode {
            PromptMode::Add => format!("Add{status_suffix}"),
            PromptMode::Rename => format!("Rename{status_suffix}"),
            PromptMode::EditProgram => format!("Edit program{status_suffix}"),
            PromptMode::Launch => format!("Prompt{status_suffix}"),
        };
        let block = Block::default().borders(Borders::ALL).title(title);
        frame.render_widget(Paragraph::new(prompt_line).block(block), area);
    }
}

fn list_item_for(
    favorite: &Favorite,
    match_indices: Option<&Vec<u32>>,
    folder_open: Option<FolderOpenAs>,
) -> ListItem<'static> {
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
    let mut subtitle = favorite.subtitle();
    if let Some(mode) = folder_open {
        subtitle.push_str(&format!(" · via {}", mode.label()));
    }
    lines.push(Line::from(Span::styled(
        subtitle,
        Style::default().fg(Color::DarkGray),
    )));
    ListItem::new(lines)
}

fn char_cursor_byte(s: &str, char_cursor: usize) -> usize {
    if char_cursor == 0 {
        0
    } else {
        s.char_indices()
            .nth(char_cursor)
            .map(|(byte, _)| byte)
            .unwrap_or(s.len())
    }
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