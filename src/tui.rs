use anyhow::Result;
use chrono::{DateTime, Duration as ChronoDuration, Local, Utc};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, MouseButton, MouseEvent,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap},
    Terminal,
};
use std::io;
use std::time::Duration;

use crate::db;
use crate::keychain::{
    get_key, get_totp_secret, init_keychain, remove_totp_secret, set_totp_secret,
};
use crate::totp::{generate_qr_code, generate_secret, get_provisioning_uri, verify_code};

// Gruvbox colors
const FG: Color = Color::Rgb(235, 219, 178);
const ACCENT: Color = Color::Rgb(251, 73, 52); // Red
const HIGHLIGHT: Color = Color::Rgb(184, 187, 38); // Green
const SECONDARY: Color = Color::Rgb(131, 165, 152); // Aqua
const SUBTLE: Color = Color::Rgb(168, 153, 132); // Gray

pub async fn run() -> Result<()> {
    // Initialize keychain
    init_keychain()?;

    // Set up terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Hide cursor
    execute!(terminal.backend_mut(), crossterm::cursor::Hide)?;

    let result = App::new().run(&mut terminal).await;

    // Restore terminal
    execute!(terminal.backend_mut(), crossterm::cursor::Show)?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    disable_raw_mode()?;

    result
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MenuItem {
    Get = 0,
    Set = 1,
    List = 2,
    Delete = 3,
    Rotate = 4,
    Setup2FA = 5,
    Disable2FA = 6,
    Reset = 7,
    Exit = 8,
}

impl MenuItem {
    fn all() -> [Self; 9] {
        [
            MenuItem::Get,
            MenuItem::Set,
            MenuItem::List,
            MenuItem::Delete,
            MenuItem::Rotate,
            MenuItem::Setup2FA,
            MenuItem::Disable2FA,
            MenuItem::Reset,
            MenuItem::Exit,
        ]
    }

    fn label(&self) -> &'static str {
        match self {
            MenuItem::Get => "Get Secret",
            MenuItem::Set => "Set Secret",
            MenuItem::List => "List Secrets",
            MenuItem::Delete => "Delete Secret",
            MenuItem::Rotate => "Rotate Secret",
            MenuItem::Setup2FA => "Setup 2FA",
            MenuItem::Disable2FA => "Disable 2FA",
            MenuItem::Reset => "Reset Encryption Key",
            MenuItem::Exit => "Exit",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            MenuItem::Get => "Retrieve and display a secret",
            MenuItem::Set => "Create or update a secret",
            MenuItem::List => "Show all stored secrets",
            MenuItem::Delete => "Remove a secret",
            MenuItem::Rotate => "Replace a secret value under the same name",
            MenuItem::Setup2FA => "Enable two-factor authentication",
            MenuItem::Disable2FA => "Disable two-factor authentication",
            MenuItem::Reset => "Delete the current encryption key",
            MenuItem::Exit => "Exit env-vault",
        }
    }

    fn number(&self) -> usize {
        *self as usize
    }

    fn from_number(n: usize) -> Option<Self> {
        match n {
            0 => Some(MenuItem::Get),
            1 => Some(MenuItem::Set),
            2 => Some(MenuItem::List),
            3 => Some(MenuItem::Delete),
            4 => Some(MenuItem::Rotate),
            5 => Some(MenuItem::Setup2FA),
            6 => Some(MenuItem::Disable2FA),
            7 => Some(MenuItem::Reset),
            8 => Some(MenuItem::Exit),
            _ => None,
        }
    }

    fn next(&self) -> Self {
        let next_num = (self.number() + 1) % MenuItem::all().len();
        MenuItem::from_number(next_num).unwrap()
    }

    fn prev(&self) -> Self {
        let prev_num = if self.number() == 0 {
            MenuItem::all().len() - 1
        } else {
            self.number() - 1
        };
        MenuItem::from_number(prev_num).unwrap()
    }
}

#[derive(Debug)]
enum InputMode {
    Login2FA {
        code_state: InputState,
        attempt_count: u8,
    },
    Menu,
    ListSecrets,
    GetSecret {
        prompt_state: InputState,
    },
    SetSecret {
        name_state: InputState,
        value_state: InputState,
        value_focused: bool,
    },
    DeleteSecret {
        prompt_state: InputState,
    },
    RotateSecretName {
        prompt_state: InputState,
    },
    RotateSecret {
        name: String,
        value_state: InputState,
        return_to_list: bool,
    },
    ConfirmDelete {
        name: String,
        selected_ok: bool,
    },
    Setup2FA {
        code_state: InputState,
        secret: String,
        qr_code: String,
        confirming: bool,
    },
    Disable2FA {
        code_state: InputState,
    },
    ResetEncryptionKey,
}

#[derive(Debug, Clone)]
struct InputState {
    input: String,
}

impl InputState {
    fn new() -> Self {
        Self {
            input: String::new(),
        }
    }

    fn add_char(&mut self, ch: char) {
        self.input.push(ch);
    }

    fn remove_char(&mut self) {
        self.input.pop();
    }
}

pub struct App {
    selected_menu: MenuItem,
    mode: InputMode,
    secrets: Vec<(String, DateTime<Utc>)>,
    search_query: String,
    selected_secret: usize,
    search_focused: bool,
    message: Option<String>,
    message_type: MessageType,
    twofa_verified: bool,
    pending_update: Option<String>,
    pending_old_secret_count: usize,
    update_popup: Option<UpdateNotice>,
}

#[derive(Debug, PartialEq, Eq)]
struct UpdateNotice {
    latest_version: Option<String>,
    old_secret_count: usize,
}

#[derive(Debug, Clone, Copy)]
enum MessageType {
    Info,
    Success,
    Error,
}

impl App {
    pub fn new() -> Self {
        Self {
            selected_menu: MenuItem::List,
            mode: InputMode::ListSecrets,
            secrets: Vec::new(),
            search_query: String::new(),
            selected_secret: 0,
            search_focused: true,
            message: None,
            message_type: MessageType::Info,
            twofa_verified: false,
            pending_update: None,
            pending_old_secret_count: 0,
            update_popup: None,
        }
    }

    pub async fn run(
        &mut self,
        terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    ) -> Result<()> {
        let mut update_check = Some(tokio::spawn(crate::update_check::available_version()));
        self.refresh_secrets().await;
        self.pending_old_secret_count = self.secrets_older_than_ninety_days(&Utc::now());

        // A missing TOTP entry means 2FA is not configured; Keychain errors abort startup.
        if get_totp_secret()?.is_some() {
            self.mode = InputMode::Login2FA {
                code_state: InputState::new(),
                attempt_count: 0,
            };
        }

        loop {
            if update_check
                .as_ref()
                .is_some_and(tokio::task::JoinHandle::is_finished)
            {
                let check = update_check.take().expect("finished update check exists");
                match check.await {
                    Ok(Ok(Some(version))) => {
                        self.pending_update = Some(version.to_string());
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => {
                        tracing::warn!("Failed to check for env-vault updates: {error:#}");
                    }
                    Err(error) => {
                        tracing::warn!("Update check task failed: {error}");
                    }
                }
            }

            self.show_pending_notices_after_login(update_check.is_none());

            terminal.draw(|frame| self.draw(frame))?;

            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(key) => {
                        if self.handle_input(key).await? {
                            return Ok(());
                        }
                    }

                    Event::Mouse(mouse) if self.handle_mouse(mouse, terminal.size()?).await? => {
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
    }

    async fn refresh_secrets(&mut self) {
        match db::list_secrets().await {
            Ok(secrets) => {
                self.secrets = secrets;
                let filtered_len = self.filtered_secrets().len();
                if filtered_len == 0 {
                    self.selected_secret = 0;
                } else {
                    self.selected_secret = self.selected_secret.min(filtered_len - 1);
                }
            }
            Err(error) => {
                tracing::error!("Failed to list: {}", error);
                self.secrets.clear();
                self.selected_secret = 0;
                self.set_message(format!("Error: {}", error), MessageType::Error);
            }
        }
    }

    fn filtered_secrets(&self) -> Vec<&(String, DateTime<Utc>)> {
        let query = self.search_query.to_lowercase();
        self.secrets
            .iter()
            .filter(|(name, _)| name.to_lowercase().contains(&query))
            .collect()
    }

    fn secrets_older_than_ninety_days(&self, now: &DateTime<Utc>) -> usize {
        self.secrets
            .iter()
            .filter(|(_, created_at)| is_older_than_ninety_days(created_at, now))
            .count()
    }

    fn selected_secret_name(&self) -> Option<String> {
        self.filtered_secrets()
            .get(self.selected_secret)
            .map(|(name, _)| name.clone())
    }

    fn list_layout(size: Rect) -> Vec<Rect> {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(3),
                Constraint::Min(4),
                Constraint::Length(2),
                Constraint::Length(3),
                Constraint::Length(2),
            ])
            .split(size)
            .to_vec()
    }

    async fn handle_mouse(&mut self, mouse: MouseEvent, size: Rect) -> Result<bool> {
        if self.update_popup.is_some() {
            if mouse.kind == event::MouseEventKind::Down(MouseButton::Left) {
                self.update_popup = None;
            }
            return Ok(false);
        }

        if mouse.kind != event::MouseEventKind::Down(MouseButton::Left) {
            return Ok(false);
        }

        let mut confirm_selection = None;
        match &self.mode {
            InputMode::ListSecrets => {
                let chunks = Self::list_layout(size);
                if chunks[1].contains(ratatui::layout::Position::new(mouse.column, mouse.row)) {
                    self.search_focused = true;
                } else if chunks[2]
                    .contains(ratatui::layout::Position::new(mouse.column, mouse.row))
                {
                    self.search_focused = false;
                    let visible_rows = chunks[2].height.saturating_sub(3).max(1) as usize;
                    let offset = self
                        .selected_secret
                        .saturating_sub(visible_rows.saturating_sub(1));
                    let row = offset + mouse.row.saturating_sub(chunks[2].y + 2) as usize;
                    if row < self.filtered_secrets().len() {
                        self.selected_secret = row;
                    }
                } else if chunks[3]
                    .contains(ratatui::layout::Position::new(mouse.column, mouse.row))
                {
                    self.search_focused = false;
                    let column = (usize::from(mouse.column - chunks[3].x) * 4
                        / usize::from(chunks[3].width.max(1)))
                    .min(3);
                    let row = mouse.row - chunks[3].y;
                    let number = usize::from(row) * 4 + column;
                    if let Some(item) = MenuItem::from_number(number) {
                        return self.activate_menu_item(item).await;
                    }
                }
            }
            InputMode::Menu => {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(10),
                        Constraint::Length(4),
                        Constraint::Length(2),
                    ])
                    .split(size);
                if chunks[1].contains(ratatui::layout::Position::new(mouse.column, mouse.row)) {
                    let row = mouse.row.saturating_sub(chunks[1].y + 1) as usize;
                    if let Some(item) = MenuItem::all().get(row).copied() {
                        self.selected_menu = item;
                        return self.activate_menu_item(item).await;
                    }
                }
            }
            InputMode::ConfirmDelete { .. } => {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(10),
                        Constraint::Length(4),
                        Constraint::Length(2),
                    ])
                    .split(size);
                if chunks[1].contains(ratatui::layout::Position::new(mouse.column, mouse.row)) {
                    confirm_selection = Some(mouse.column < chunks[1].x + chunks[1].width / 2);
                }
            }
            _ => {}
        }

        if let Some(selected_ok) = confirm_selection {
            if let InputMode::ConfirmDelete {
                selected_ok: current,
                ..
            } = &mut self.mode
            {
                *current = selected_ok;
            }
        }

        Ok(false)
    }

    async fn handle_input(&mut self, key: event::KeyEvent) -> Result<bool> {
        use crossterm::event::KeyModifiers;

        if self.update_popup.is_some() {
            self.update_popup = None;
            return Ok(false);
        }

        match &mut self.mode {
            InputMode::Login2FA {
                code_state,
                attempt_count,
            } => match key.code {
                KeyCode::Char(ch) if ch.is_ascii_digit() && code_state.input.len() < 6 => {
                    code_state.add_char(ch);
                }
                KeyCode::Backspace => {
                    code_state.remove_char();
                }
                KeyCode::Enter => {
                    if code_state.input.len() == 6 {
                        let stored_secret = get_totp_secret()?;
                        match verify_login_code(stored_secret.as_deref(), &code_state.input) {
                            Ok(true) => {
                                self.twofa_verified = true;
                                self.mode = InputMode::Menu;
                                self.message = Some("2FA verified successfully!".to_string());
                                self.message_type = MessageType::Success;
                            }
                            Ok(false) => {
                                *attempt_count += 1;
                                if *attempt_count >= 3 {
                                    self.message =
                                        Some("Too many failed attempts. Exiting.".to_string());
                                    self.message_type = MessageType::Error;
                                    return Ok(true);
                                }
                                self.message = Some("Invalid code. Try again.".to_string());
                                self.message_type = MessageType::Error;
                                code_state.input.clear();
                            }
                            Err(e) => {
                                self.message = Some(format!("Error: {}", e));
                                self.message_type = MessageType::Error;
                                code_state.input.clear();
                            }
                        }
                    } else {
                        self.message = Some("Code must be 6 digits".to_string());
                        self.message_type = MessageType::Error;
                    }
                }
                KeyCode::Esc => {
                    return Ok(true);
                }
                _ => {}
            },
            InputMode::Menu => match key.code {
                KeyCode::Up => self.selected_menu = self.selected_menu.prev(),
                KeyCode::Down => self.selected_menu = self.selected_menu.next(),
                KeyCode::Enter | KeyCode::Char(' ') => {
                    if self.activate_menu_item(self.selected_menu).await? {
                        return Ok(true);
                    }
                }
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(true);
                }
                _ => {}
            },
            InputMode::ListSecrets => match key.code {
                KeyCode::Tab => self.search_focused = false,
                KeyCode::BackTab => self.search_focused = true,
                KeyCode::Up => {
                    self.search_focused = false;
                    self.selected_secret = self.selected_secret.saturating_sub(1);
                }
                KeyCode::Down => {
                    self.search_focused = false;
                    let count = self.filtered_secrets().len();
                    if count > 0 {
                        self.selected_secret = (self.selected_secret + 1).min(count - 1);
                    }
                }
                KeyCode::Enter => {
                    if let Some(name) = self.selected_secret_name() {
                        self.search_focused = false;
                        self.handle_get(&name).await?;
                    } else {
                        self.set_message("No matching secrets".to_string(), MessageType::Info);
                    }
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.search_focused = false;
                }
                KeyCode::Backspace if self.search_focused => {
                    self.search_query.pop();
                    self.selected_secret = 0;
                    self.message = None;
                }
                KeyCode::Char(ch)
                    if self.search_focused && !key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    self.search_query.push(ch);
                    self.selected_secret = 0;
                    self.message = None;
                }
                KeyCode::Char(ch) if !self.search_focused && ch.is_ascii_digit() => {
                    if let Some(item) = ch
                        .to_digit(10)
                        .and_then(|n| MenuItem::from_number(n as usize))
                    {
                        if self.activate_menu_item(item).await? {
                            return Ok(true);
                        }
                    }
                }
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(true);
                }
                _ => {}
            },
            InputMode::GetSecret { prompt_state } => match key.code {
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    prompt_state.add_char(ch);
                }
                KeyCode::Backspace => {
                    prompt_state.remove_char();
                }
                KeyCode::Enter => {
                    let name = prompt_state.input.clone();
                    self.handle_get(&name).await?;
                    self.mode = InputMode::Menu;
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::SetSecret {
                name_state,
                value_state,
                value_focused,
            } => match key.code {
                KeyCode::Tab => {
                    *value_focused = !*value_focused;
                }
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if *value_focused {
                        value_state.add_char(ch);
                    } else {
                        name_state.add_char(ch);
                    }
                }
                KeyCode::Backspace => {
                    if *value_focused {
                        value_state.remove_char();
                    } else {
                        name_state.remove_char();
                    }
                }
                KeyCode::Enter => {
                    if name_state.input.is_empty() {
                        let msg = "Secret name cannot be empty".to_string();
                        self.mode = InputMode::Menu;
                        self.set_message(msg, MessageType::Error);
                    } else if value_state.input.is_empty() {
                        let msg = "Secret value cannot be empty".to_string();
                        self.mode = InputMode::Menu;
                        self.set_message(msg, MessageType::Error);
                    } else {
                        let name = name_state.input.clone();
                        let value = value_state.input.clone();
                        self.mode = InputMode::Menu;
                        self.handle_set(&name, &value).await?;
                    }
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::DeleteSecret { prompt_state } => match key.code {
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    prompt_state.add_char(ch);
                }
                KeyCode::Backspace => {
                    prompt_state.remove_char();
                }
                KeyCode::Enter => {
                    let name = prompt_state.input.clone();
                    self.handle_delete(&name).await?;
                    self.mode = InputMode::Menu;
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::RotateSecretName { prompt_state } => match key.code {
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    prompt_state.add_char(ch);
                }
                KeyCode::Backspace => {
                    prompt_state.remove_char();
                }
                KeyCode::Enter => {
                    let name = prompt_state.input.clone();
                    if name.is_empty() {
                        self.set_message(
                            "Secret name cannot be empty".to_string(),
                            MessageType::Error,
                        );
                    } else {
                        self.mode = InputMode::RotateSecret {
                            name,
                            value_state: InputState::new(),
                            return_to_list: false,
                        };
                        self.message = None;
                    }
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::RotateSecret {
                name,
                value_state,
                return_to_list,
            } => match key.code {
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    value_state.add_char(ch);
                    self.message = None;
                }
                KeyCode::Backspace => {
                    value_state.remove_char();
                    self.message = None;
                }
                KeyCode::Enter if value_state.input.is_empty() => {
                    self.set_message(
                        "Replacement value cannot be empty".to_string(),
                        MessageType::Error,
                    );
                }
                KeyCode::Enter => {
                    let name = name.clone();
                    let value = value_state.input.clone();
                    let return_to_list = *return_to_list;
                    self.mode = if return_to_list {
                        InputMode::ListSecrets
                    } else {
                        InputMode::Menu
                    };
                    self.handle_rotate(&name, &value).await?;
                }
                KeyCode::Esc => {
                    self.mode = if *return_to_list {
                        InputMode::ListSecrets
                    } else {
                        InputMode::Menu
                    };
                    self.message = None;
                }
                _ => {}
            },
            InputMode::ConfirmDelete { name, selected_ok } => match key.code {
                KeyCode::Left | KeyCode::Right | KeyCode::Tab => *selected_ok = !*selected_ok,
                KeyCode::Enter if *selected_ok => {
                    let name = name.clone();
                    self.mode = InputMode::ListSecrets;
                    self.handle_delete(&name).await?;
                    self.refresh_secrets().await;
                    self.search_focused = true;
                }
                KeyCode::Enter | KeyCode::Esc => {
                    self.mode = InputMode::ListSecrets;
                    self.search_focused = true;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::ResetEncryptionKey => match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    crate::keychain::reset_keychain()?;
                    init_keychain()?;
                    self.message = Some(
                        "Encryption key reset; existing secrets can no longer be decrypted."
                            .to_string(),
                    );
                    self.message_type = MessageType::Success;
                    self.mode = InputMode::Menu;
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::Setup2FA {
                code_state,
                secret,
                qr_code: _,
                confirming,
            } => match key.code {
                KeyCode::Char(ch)
                    if *confirming && ch.is_ascii_digit() && code_state.input.len() < 6 =>
                {
                    code_state.add_char(ch);
                }
                KeyCode::Backspace if *confirming => {
                    code_state.remove_char();
                }
                KeyCode::Enter => {
                    if !*confirming {
                        *confirming = true;
                        self.message = None;
                    } else if code_state.input.len() == 6 {
                        match verify_code(secret, &code_state.input) {
                            Ok(true) => {
                                if let Err(e) = set_totp_secret(secret) {
                                    self.message = Some(format!("Failed to save 2FA: {}", e));
                                    self.message_type = MessageType::Error;
                                } else {
                                    self.message = Some("2FA enabled successfully!".to_string());
                                    self.message_type = MessageType::Success;
                                }
                                self.mode = InputMode::Menu;
                            }
                            Ok(false) => {
                                self.message = Some("Invalid code. Try again.".to_string());
                                self.message_type = MessageType::Error;
                                code_state.input.clear();
                            }
                            Err(e) => {
                                self.message = Some(format!("Error: {}", e));
                                self.message_type = MessageType::Error;
                                code_state.input.clear();
                            }
                        }
                    } else {
                        self.message = Some("Code must be 6 digits".to_string());
                        self.message_type = MessageType::Error;
                    }
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
            InputMode::Disable2FA { code_state } => match key.code {
                KeyCode::Char(ch) if ch.is_ascii_digit() && code_state.input.len() < 6 => {
                    code_state.add_char(ch);
                }
                KeyCode::Backspace => {
                    code_state.remove_char();
                }
                KeyCode::Enter => {
                    if code_state.input.len() == 6 {
                        match get_totp_secret()? {
                            Some(secret) => match verify_code(&secret, &code_state.input) {
                                Ok(true) => {
                                    if let Err(e) = remove_totp_secret() {
                                        self.message =
                                            Some(format!("Failed to disable 2FA: {}", e));
                                        self.message_type = MessageType::Error;
                                    } else {
                                        self.message =
                                            Some("2FA disabled successfully!".to_string());
                                        self.message_type = MessageType::Success;
                                    }
                                    self.mode = InputMode::Menu;
                                }
                                Ok(false) => {
                                    self.message =
                                        Some("Invalid code. Cannot disable 2FA.".to_string());
                                    self.message_type = MessageType::Error;
                                    code_state.input.clear();
                                }
                                Err(e) => {
                                    self.message = Some(format!("Error: {}", e));
                                    self.message_type = MessageType::Error;
                                    code_state.input.clear();
                                }
                            },
                            None => {
                                self.message = Some("2FA is not configured".to_string());
                                self.message_type = MessageType::Error;
                                self.mode = InputMode::Menu;
                            }
                        }
                    } else {
                        self.message = Some("Code must be 6 digits".to_string());
                        self.message_type = MessageType::Error;
                    }
                }
                KeyCode::Esc => {
                    self.mode = InputMode::Menu;
                    self.message = None;
                }
                _ => {}
            },
        }

        Ok(false)
    }

    async fn activate_menu_item(&mut self, item: MenuItem) -> Result<bool> {
        match item {
            MenuItem::Get => {
                self.mode = InputMode::GetSecret {
                    prompt_state: InputState::new(),
                };
            }
            MenuItem::Set => {
                self.mode = InputMode::SetSecret {
                    name_state: InputState::new(),
                    value_state: InputState::new(),
                    value_focused: false,
                };
            }
            MenuItem::List => {
                self.refresh_secrets().await;
                self.mode = InputMode::ListSecrets;
                self.search_focused = true;
            }
            MenuItem::Delete if matches!(&self.mode, InputMode::ListSecrets) => {
                if let Some(name) = self.selected_secret_name() {
                    self.mode = InputMode::ConfirmDelete {
                        name,
                        selected_ok: false,
                    };
                } else {
                    self.set_message("Select a secret to delete".to_string(), MessageType::Info);
                }
            }
            MenuItem::Delete => {
                self.mode = InputMode::DeleteSecret {
                    prompt_state: InputState::new(),
                };
            }
            MenuItem::Rotate if matches!(&self.mode, InputMode::ListSecrets) => {
                if let Some(name) = self.selected_secret_name() {
                    self.mode = InputMode::RotateSecret {
                        name,
                        value_state: InputState::new(),
                        return_to_list: true,
                    };
                    self.message = None;
                } else {
                    self.set_message("Select a secret to rotate".to_string(), MessageType::Info);
                }
            }
            MenuItem::Rotate => {
                self.mode = InputMode::RotateSecretName {
                    prompt_state: InputState::new(),
                };
            }
            MenuItem::Setup2FA => {
                let secret = generate_secret();
                let uri = get_provisioning_uri(&secret, "env-vault", "env-vault");
                let qr_code =
                    generate_qr_code(&uri).unwrap_or_else(|_| "Failed to generate QR".to_string());
                self.mode = InputMode::Setup2FA {
                    code_state: InputState::new(),
                    secret,
                    qr_code,
                    confirming: false,
                };
            }
            MenuItem::Disable2FA => {
                self.mode = InputMode::Disable2FA {
                    code_state: InputState::new(),
                };
            }
            MenuItem::Reset => {
                self.mode = InputMode::ResetEncryptionKey;
            }
            MenuItem::Exit => return Ok(true),
        }

        Ok(false)
    }

    async fn handle_get(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            self.set_message(
                "Secret name cannot be empty".to_string(),
                MessageType::Error,
            );
            return Ok(());
        }

        match db::get_secret(name).await {
            Ok(Some((encrypted_data, iv, tag, _))) => match get_key() {
                Ok(key) => match crate::encryption::decrypt(&encrypted_data, &iv, &tag, &key) {
                    Ok(plaintext) => {
                        self.set_message(format!("Secret: {}", plaintext), MessageType::Success);
                    }
                    Err(e) => {
                        tracing::error!("Failed to decrypt: {}", e);
                        self.set_message(format!("Failed: {}", e), MessageType::Error);
                    }
                },
                Err(e) => {
                    tracing::error!("Failed to get key: {}", e);
                    self.set_message(format!("Failed: {}", e), MessageType::Error);
                }
            },
            Ok(None) => {
                self.set_message(format!("Secret '{}' not found", name), MessageType::Error);
            }
            Err(e) => {
                tracing::error!("DB error: {}", e);
                self.set_message(format!("Error: {}", e), MessageType::Error);
            }
        }
        Ok(())
    }

    async fn handle_set(&mut self, name: &str, value: &str) -> Result<()> {
        if name.is_empty() {
            self.set_message(
                "Secret name cannot be empty".to_string(),
                MessageType::Error,
            );
            return Ok(());
        }

        match get_key() {
            Ok(key) => match crate::encryption::encrypt(value.as_bytes(), &key) {
                Ok((encrypted_data, iv, tag)) => {
                    match db::insert_secret(name, &encrypted_data, &iv, &tag).await {
                        Ok(_) => {
                            self.set_message(
                                format!("Secret '{}' saved", name),
                                MessageType::Success,
                            );
                        }
                        Err(e) => {
                            tracing::error!("Failed to save: {}", e);
                            self.set_message(format!("Failed: {}", e), MessageType::Error);
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("Failed to encrypt: {}", e);
                    self.set_message(format!("Failed: {}", e), MessageType::Error);
                }
            },
            Err(e) => {
                tracing::error!("Failed to get key: {}", e);
                self.set_message(format!("Failed: {}", e), MessageType::Error);
            }
        }
        Ok(())
    }

    async fn handle_rotate(&mut self, name: &str, value: &str) -> Result<()> {
        match get_key() {
            Ok(key) => match crate::encryption::encrypt(value.as_bytes(), &key) {
                Ok((encrypted_data, iv, tag)) => {
                    match db::rotate_secret(name, &encrypted_data, &iv, &tag).await {
                        Ok(true) => {
                            self.set_message(
                                format!("Secret '{}' rotated", name),
                                MessageType::Success,
                            );
                            self.refresh_secrets().await;
                        }
                        Ok(false) => {
                            self.set_message(
                                format!("Secret '{}' not found", name),
                                MessageType::Error,
                            );
                        }
                        Err(error) => {
                            tracing::error!("Failed to rotate secret: {}", error);
                            self.set_message(format!("Failed: {}", error), MessageType::Error);
                        }
                    }
                }
                Err(error) => {
                    tracing::error!("Failed to encrypt replacement secret: {}", error);
                    self.set_message(format!("Failed: {}", error), MessageType::Error);
                }
            },
            Err(error) => {
                tracing::error!("Failed to get key: {}", error);
                self.set_message(format!("Failed: {}", error), MessageType::Error);
            }
        }
        Ok(())
    }

    async fn handle_delete(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            self.set_message(
                "Secret name cannot be empty".to_string(),
                MessageType::Error,
            );
            return Ok(());
        }

        match db::delete_secret(name).await {
            Ok(true) => {
                self.set_message(format!("Secret '{}' deleted", name), MessageType::Success);
            }
            Ok(false) => {
                self.set_message(format!("Secret '{}' not found", name), MessageType::Error);
            }
            Err(e) => {
                tracing::error!("Failed to delete: {}", e);
                self.set_message(format!("Failed: {}", e), MessageType::Error);
            }
        }
        Ok(())
    }

    fn set_message(&mut self, msg: String, msg_type: MessageType) {
        self.message = Some(msg);
        self.message_type = msg_type;
    }

    fn show_pending_notices_after_login(&mut self, update_check_complete: bool) {
        if !update_check_complete
            || self.update_popup.is_some()
            || matches!(&self.mode, InputMode::Login2FA { .. })
        {
            return;
        }

        let latest_version = self.pending_update.take();
        let old_secret_count = std::mem::take(&mut self.pending_old_secret_count);
        if latest_version.is_some() || old_secret_count > 0 {
            self.update_popup = Some(UpdateNotice {
                latest_version,
                old_secret_count,
            });
        }
    }

    fn draw(&self, frame: &mut ratatui::Frame) {
        let size = frame.size();
        if let InputMode::Setup2FA {
            qr_code,
            confirming: false,
            ..
        } = &self.mode
        {
            self.draw_setup_2fa_qr(frame, size, qr_code);
            self.draw_update_popup(frame, size);
            return;
        }

        if matches!(&self.mode, InputMode::ListSecrets) {
            let chunks = Self::list_layout(size);
            self.draw_header(frame, chunks[0]);
            self.draw_secret_list(frame, chunks[1], chunks[2]);
            self.draw_menu_actions(frame, chunks[3]);
            if let Some(msg) = &self.message {
                self.draw_message(frame, chunks[4], msg);
            }
            self.draw_footer(frame, chunks[5]);
            self.draw_update_popup(frame, size);
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(10),
                Constraint::Length(4),
                Constraint::Length(2),
            ])
            .split(size);

        self.draw_header(frame, chunks[0]);

        match &self.mode {
            InputMode::ListSecrets => {}
            InputMode::Menu => self.draw_menu(frame, chunks[1]),
            InputMode::GetSecret { prompt_state } => {
                self.draw_get_input(frame, chunks[1], prompt_state)
            }
            InputMode::SetSecret {
                name_state,
                value_state,
                value_focused,
            } => self.draw_set_input(frame, chunks[1], name_state, value_state, *value_focused),
            InputMode::DeleteSecret { prompt_state } => {
                self.draw_delete_input(frame, chunks[1], prompt_state)
            }
            InputMode::RotateSecretName { prompt_state } => {
                self.draw_rotate_name_input(frame, chunks[1], prompt_state)
            }
            InputMode::RotateSecret {
                name, value_state, ..
            } => self.draw_rotate_input(frame, chunks[1], name, value_state),
            InputMode::ConfirmDelete { name, selected_ok } => {
                self.draw_delete_confirm(frame, chunks[1], name, *selected_ok)
            }
            InputMode::ResetEncryptionKey => self.draw_reset_confirm(frame, chunks[1]),
            InputMode::Login2FA { code_state, .. } => {
                self.draw_code_input(frame, chunks[1], "Login - Enter 2FA Code", code_state)
            }
            InputMode::Setup2FA {
                code_state,
                secret,
                qr_code,
                confirming,
            } => {
                if *confirming {
                    self.draw_setup_2fa(frame, chunks[1], code_state, secret);
                } else {
                    self.draw_setup_2fa_qr(frame, size, qr_code);
                }
            }
            InputMode::Disable2FA { code_state } => {
                self.draw_code_input(frame, chunks[1], "Disable 2FA - Enter Code", code_state)
            }
        }

        if let Some(msg) = &self.message {
            self.draw_message(frame, chunks[2], msg);
        }

        self.draw_footer(frame, chunks[3]);
        self.draw_update_popup(frame, size);
    }

    fn draw_update_popup(&self, frame: &mut ratatui::Frame, area: Rect) {
        let Some(notice) = &self.update_popup else {
            return;
        };

        let popup = centered_rect(70, 42, area);
        frame.render_widget(Clear, popup);
        let mut text = Vec::new();
        if let Some(latest) = &notice.latest_version {
            text.push(Line::from(format!(
                "A newer version is available: v{latest}"
            )));
            text.push(Line::from(format!(
                "Current version: v{}",
                env!("CARGO_PKG_VERSION")
            )));
            text.push(Line::from("Update with: cargo install env-vault --force"));
        }
        if notice.old_secret_count > 0 {
            text.push(Line::from(format!(
                "Secrets older than 90 days: {}",
                notice.old_secret_count
            )));
        }
        text.push(Line::from("Press any key or click to dismiss."));
        let message = Paragraph::new(text)
            .block(
                Block::default()
                    .title("env-vault notices")
                    .borders(Borders::ALL)
                    .style(Style::default().fg(FG)),
            )
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true });
        frame.render_widget(message, popup);
    }

    fn draw_secret_list(&self, frame: &mut ratatui::Frame, search_area: Rect, list_area: Rect) {
        let search_border = if self.search_focused { HIGHLIGHT } else { FG };
        let search = Paragraph::new(Line::from(vec![
            Span::styled("Search: ", Style::default().fg(SUBTLE)),
            Span::styled(&self.search_query, Style::default().fg(HIGHLIGHT)),
            Span::styled(
                if self.search_focused { "_" } else { "" },
                Style::default().fg(SECONDARY),
            ),
        ]))
        .block(
            Block::default()
                .title("Find a secret")
                .borders(Borders::ALL)
                .style(Style::default().fg(search_border)),
        );
        frame.render_widget(search, search_area);

        let filtered = self.filtered_secrets();
        let now = Utc::now();
        let rows: Vec<Row> = filtered
            .iter()
            .enumerate()
            .map(|(index, (name, created_at))| {
                let selected = index == self.selected_secret;
                let style = if is_older_than_ninety_days(created_at, &now) {
                    let style = Style::default().fg(ACCENT);
                    if selected {
                        style.add_modifier(Modifier::BOLD)
                    } else {
                        style
                    }
                } else if selected {
                    Style::default().fg(HIGHLIGHT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(FG)
                };
                Row::new(vec![
                    Cell::from(name.as_str()),
                    Cell::from(created_at.format("%Y-%m-%d").to_string()),
                ])
                .style(style)
            })
            .collect();
        let title = if filtered.is_empty() {
            "Secrets (no matches)".to_string()
        } else {
            format!("Secrets ({}/{})", filtered.len(), self.secrets.len())
        };
        let header = Row::new(vec![Cell::from("Name"), Cell::from("Date created")])
            .style(Style::default().fg(FG).add_modifier(Modifier::BOLD));
        let table = Table::new(rows, [Constraint::Min(1), Constraint::Length(12)])
            .header(header)
            .block(
                Block::default()
                    .title(title)
                    .borders(Borders::ALL)
                    .style(Style::default().fg(FG)),
            )
            .highlight_symbol("▶ ");
        let mut state = TableState::default();
        state.select((!filtered.is_empty()).then_some(self.selected_secret));
        frame.render_stateful_widget(table, list_area, &mut state);
    }

    fn draw_menu_actions(&self, frame: &mut ratatui::Frame, area: Rect) {
        let cell_width = (area.width as usize / 4).max(1);
        let lines: Vec<Line> = MenuItem::all()
            .chunks(4)
            .map(|items| {
                Line::from(
                    items
                        .iter()
                        .map(|item| {
                            let label = format!("[{}] {}", item.number(), item.label());
                            let text: String = label.chars().take(cell_width).collect();
                            Span::styled(
                                format!("{text:<cell_width$}"),
                                Style::default().fg(SECONDARY),
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), area);
    }

    fn draw_delete_confirm(
        &self,
        frame: &mut ratatui::Frame,
        area: Rect,
        name: &str,
        selected_ok: bool,
    ) {
        let ok_style = if selected_ok {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(FG)
        };
        let cancel_style = if selected_ok {
            Style::default().fg(FG)
        } else {
            Style::default().fg(HIGHLIGHT).add_modifier(Modifier::BOLD)
        };
        let confirmation = Paragraph::new(vec![
            Line::from(format!("Delete secret '{name}'?")),
            Line::from(vec![
                Span::styled("[ OK ]", ok_style),
                Span::raw("    "),
                Span::styled("[ Cancel ]", cancel_style),
            ]),
        ])
        .block(
            Block::default()
                .title("Confirm Delete")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .alignment(Alignment::Center);
        frame.render_widget(confirmation, area);
    }

    fn draw_header(&self, frame: &mut ratatui::Frame, area: Rect) {
        let title = "🔐 env-vault";
        let time = Local::now().format("%H:%M:%S").to_string();

        let header = Paragraph::new(Line::from(vec![
            Span::styled(
                title,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(&time, Style::default().fg(SUBTLE)),
        ]))
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .style(Style::default().fg(FG)),
        );

        frame.render_widget(header, area);
    }

    fn draw_menu(&self, frame: &mut ratatui::Frame, area: Rect) {
        let items: Vec<Line> = MenuItem::all()
            .iter()
            .map(|item| {
                let is_selected = *item == self.selected_menu;
                let number = item.number();
                let label = item.label();
                let description = item.description();

                let number_style = if is_selected {
                    Style::default().fg(HIGHLIGHT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(SUBTLE)
                };

                let label_style = if is_selected {
                    Style::default().fg(HIGHLIGHT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(FG)
                };

                let desc_style = if is_selected {
                    Style::default().fg(SECONDARY)
                } else {
                    Style::default().fg(SUBTLE)
                };

                let prefix = if is_selected { "▶ " } else { "  " };

                Line::from(vec![
                    Span::raw(prefix),
                    Span::styled(format!("[{}]", number), number_style),
                    Span::raw(" "),
                    Span::styled(label, label_style),
                    Span::raw(" "),
                    Span::styled(format!("({})", description), desc_style),
                ])
            })
            .collect();

        let menu = Paragraph::new(items)
            .block(
                Block::default()
                    .title("Main Menu")
                    .borders(Borders::ALL)
                    .style(Style::default().fg(FG)),
            )
            .wrap(Wrap { trim: true });

        frame.render_widget(menu, area);
    }

    fn draw_get_input(&self, frame: &mut ratatui::Frame, area: Rect, state: &InputState) {
        let input_text = Paragraph::new(Line::from(vec![
            Span::raw("Secret Name: "),
            Span::styled(&state.input, Style::default().fg(HIGHLIGHT)),
            Span::styled("_", Style::default().fg(SECONDARY)),
        ]))
        .block(
            Block::default()
                .title("Get Secret")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .wrap(Wrap { trim: true });

        frame.render_widget(input_text, area);
    }

    fn draw_rotate_name_input(&self, frame: &mut ratatui::Frame, area: Rect, state: &InputState) {
        let input_text = Paragraph::new(Line::from(vec![
            Span::raw("Secret Name: "),
            Span::styled(&state.input, Style::default().fg(HIGHLIGHT)),
            Span::styled("_", Style::default().fg(SECONDARY)),
        ]))
        .block(
            Block::default()
                .title("Rotate Secret")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .wrap(Wrap { trim: true });

        frame.render_widget(input_text, area);
    }

    fn draw_rotate_input(
        &self,
        frame: &mut ratatui::Frame,
        area: Rect,
        name: &str,
        value_state: &InputState,
    ) {
        let input_text = Paragraph::new(vec![
            Line::from(vec![
                Span::raw("Name: "),
                Span::styled(name, Style::default().fg(SECONDARY)),
            ]),
            Line::from(vec![
                Span::raw("Replacement value: "),
                Span::styled(&value_state.input, Style::default().fg(HIGHLIGHT)),
                Span::styled("_", Style::default().fg(SECONDARY)),
            ]),
        ])
        .block(
            Block::default()
                .title("Rotate Secret")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .wrap(Wrap { trim: true });

        frame.render_widget(input_text, area);
    }

    fn draw_set_input(
        &self,
        frame: &mut ratatui::Frame,
        area: Rect,
        name_state: &InputState,
        value_state: &InputState,
        value_focused: bool,
    ) {
        let name_style = if value_focused {
            Style::default().fg(SECONDARY)
        } else {
            Style::default().fg(HIGHLIGHT)
        };

        let value_style = if value_focused {
            Style::default().fg(HIGHLIGHT)
        } else {
            Style::default().fg(SUBTLE)
        };

        let lines = vec![
            Line::from(vec![
                Span::raw("Name: "),
                Span::styled(&name_state.input, name_style),
            ]),
            Line::from(vec![
                Span::raw("Value: "),
                Span::styled(&value_state.input, value_style),
            ]),
        ];

        let input_text = Paragraph::new(lines)
            .block(
                Block::default()
                    .title("Set Secret")
                    .borders(Borders::ALL)
                    .style(Style::default().fg(FG)),
            )
            .wrap(Wrap { trim: true });

        frame.render_widget(input_text, area);
    }

    fn draw_delete_input(&self, frame: &mut ratatui::Frame, area: Rect, state: &InputState) {
        let input_text = Paragraph::new(Line::from(vec![
            Span::raw("Secret Name: "),
            Span::styled(&state.input, Style::default().fg(ACCENT)),
            Span::styled("_", Style::default().fg(SECONDARY)),
        ]))
        .block(
            Block::default()
                .title("Delete Secret")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .wrap(Wrap { trim: true });

        frame.render_widget(input_text, area);
    }

    fn draw_code_input(
        &self,
        frame: &mut ratatui::Frame,
        area: Rect,
        title: &str,
        state: &InputState,
    ) {
        let input_text = Paragraph::new(vec![
            Line::from("Enter the 6-digit code from your authenticator app."),
            Line::from(vec![
                Span::raw("Code: "),
                Span::styled(&state.input, Style::default().fg(HIGHLIGHT)),
                Span::styled("_", Style::default().fg(SECONDARY)),
            ]),
        ])
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .alignment(Alignment::Center);

        frame.render_widget(input_text, area);
    }

    fn draw_setup_2fa(
        &self,
        frame: &mut ratatui::Frame,
        area: Rect,
        code_state: &InputState,
        secret: &str,
    ) {
        let mut lines = vec![
            Line::from("Enter the 6-digit code from your authenticator app."),
            Line::from(vec![
                Span::raw("Secret: "),
                Span::styled(secret, Style::default().fg(SECONDARY)),
            ]),
        ];
        lines.push(Line::from(vec![
            Span::raw("Code: "),
            Span::styled(&code_state.input, Style::default().fg(HIGHLIGHT)),
            Span::styled("_", Style::default().fg(SECONDARY)),
        ]));

        let input_text = Paragraph::new(lines).block(
            Block::default()
                .title("Setup 2FA - Verify")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        );

        frame.render_widget(input_text, area);
    }

    fn draw_setup_2fa_qr(&self, frame: &mut ratatui::Frame, area: Rect, qr_code: &str) {
        let lines: Vec<_> = qr_code.lines().map(Line::from).collect();
        let qr_width = lines.first().map_or(0, |line| line.width());
        let fits = area.width as usize >= qr_width + 2 && area.height as usize >= lines.len() + 2;
        let (content, title) = if fits {
            (lines, "Scan QR, then press ENTER")
        } else {
            (
                vec![
                    Line::from("Terminal is too small to display the QR code without distortion."),
                    Line::from("Resize the terminal and retry, or press ESC to cancel."),
                ],
                "Setup 2FA",
            )
        };

        let display = Paragraph::new(content)
            .block(
                Block::default()
                    .title(title)
                    .borders(Borders::ALL)
                    .style(Style::default().fg(FG)),
            )
            .alignment(Alignment::Center);

        frame.render_widget(display, area);
    }

    fn draw_reset_confirm(&self, frame: &mut ratatui::Frame, area: Rect) {
        let confirmation = Paragraph::new(Line::from(vec![
            Span::raw("Reset encryption key? Existing secrets will become unreadable. "),
            Span::styled(
                "(y/n)",
                Style::default().fg(SECONDARY).add_modifier(Modifier::BOLD),
            ),
        ]))
        .block(
            Block::default()
                .title("Reset Encryption Key")
                .borders(Borders::ALL)
                .style(Style::default().fg(FG)),
        )
        .alignment(Alignment::Center);

        frame.render_widget(confirmation, area);
    }

    fn draw_message(&self, frame: &mut ratatui::Frame, area: Rect, msg: &str) {
        let color = match self.message_type {
            MessageType::Success => HIGHLIGHT,
            MessageType::Error => ACCENT,
            MessageType::Info => SECONDARY,
        };

        let message = Paragraph::new(msg)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .style(Style::default().fg(color)),
            )
            .style(Style::default().fg(color))
            .wrap(Wrap { trim: true });

        frame.render_widget(message, area);
    }

    fn draw_footer(&self, frame: &mut ratatui::Frame, area: Rect) {
        let hints = match &self.mode {
            InputMode::Menu => "↑↓ Navigate  |  ENTER Select  |  CTRL+C Exit",
            InputMode::ListSecrets => {
                "Type to search  |  ↑↓ Select  |  ENTER View  |  TAB + number for menu  |  CTRL+C Exit"
            }
            InputMode::GetSecret { .. }
            | InputMode::DeleteSecret { .. }
            | InputMode::RotateSecretName { .. } => {
                "Type name  |  ENTER  |  ESC Cancel"
            }
            InputMode::RotateSecret { .. } => "Type replacement value  |  ENTER Rotate  |  ESC Cancel",
            InputMode::ConfirmDelete { .. } => "←→/TAB Select  |  ENTER Confirm  |  ESC Cancel",
            InputMode::SetSecret { .. } => "Type  |  TAB  |  ENTER Save  |  ESC",
            InputMode::ResetEncryptionKey => "y/n  |  ENTER  |  ESC",
            InputMode::Login2FA { .. }
            | InputMode::Setup2FA { .. }
            | InputMode::Disable2FA { .. } => "Type 6-digit code  |  ENTER  |  ESC",
        };

        let footer = Paragraph::new(Line::from(Span::styled(hints, Style::default().fg(SUBTLE))))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .style(Style::default().fg(FG)),
            )
            .alignment(Alignment::Center);

        frame.render_widget(footer, area);
    }
}

fn verify_login_code(secret: Option<&str>, code: &str) -> Result<bool> {
    let secret = secret.ok_or_else(|| {
        anyhow::anyhow!("2FA is no longer configured; refusing to bypass verification")
    })?;
    verify_code(secret, code)
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical_margin = (100 - percent_y) / 2;
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(vertical_margin),
            Constraint::Percentage(percent_y),
            Constraint::Percentage(100 - percent_y - vertical_margin),
        ])
        .split(area);

    let horizontal_margin = (100 - percent_x) / 2;
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(horizontal_margin),
            Constraint::Percentage(percent_x),
            Constraint::Percentage(100 - percent_x - horizontal_margin),
        ])
        .split(vertical[1])[1]
}

fn is_older_than_ninety_days(created_at: &DateTime<Utc>, now: &DateTime<Utc>) -> bool {
    now.signed_duration_since(*created_at) > ChronoDuration::days(90)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_in_searchable_secret_list() {
        let app = App::new();

        assert!(matches!(&app.mode, InputMode::ListSecrets));
        assert!(app.search_focused);
    }

    #[test]
    fn login_rejects_missing_totp_secret_instead_of_bypassing_verification() {
        assert!(verify_login_code(None, "123456").is_err());
    }

    #[test]
    fn selected_row_uses_menu_colors_without_a_highlight_bar() {
        fn render_selected_style(created_at: DateTime<Utc>) -> (Color, Color) {
            let mut app = App::new();
            app.secrets = vec![("zebra".to_string(), created_at)];
            let backend = ratatui::backend::TestBackend::new(40, 11);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| {
                    app.draw_secret_list(frame, Rect::new(0, 0, 40, 3), Rect::new(0, 3, 40, 8))
                })
                .unwrap();
            let cell = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .find(|cell| cell.symbol() == "z")
                .unwrap();
            (cell.fg, cell.bg)
        }

        let now = Utc::now();
        assert_eq!(render_selected_style(now), (HIGHLIGHT, Color::Reset));
        assert_eq!(
            render_selected_style(now - ChronoDuration::days(91)),
            (ACCENT, Color::Reset)
        );
    }

    #[test]
    fn secret_search_is_case_insensitive_and_selection_uses_filtered_names() {
        let mut app = App::new();
        let created_at = Utc::now();
        app.secrets = vec![
            ("GitHub".to_string(), created_at),
            ("AWS".to_string(), created_at),
        ];
        app.search_query = "git".to_string();

        assert_eq!(
            app.filtered_secrets()
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            vec!["GitHub"]
        );
        assert_eq!(app.selected_secret_name().as_deref(), Some("GitHub"));

        app.search_query = "missing".to_string();
        assert!(app.filtered_secrets().is_empty());
        assert_eq!(app.selected_secret_name(), None);
    }

    #[test]
    fn secrets_are_stale_only_when_older_than_ninety_days() {
        let now = Utc::now();
        let ninety_days_ago = now - ChronoDuration::days(90);
        let older = ninety_days_ago - ChronoDuration::nanoseconds(1);

        assert!(!is_older_than_ninety_days(&ninety_days_ago, &now));
        assert!(is_older_than_ninety_days(&older, &now));
    }

    #[test]
    fn counts_only_secrets_older_than_ninety_days() {
        let mut app = App::new();
        let now = Utc::now();
        let ninety_days_ago = now - ChronoDuration::days(90);
        app.secrets = vec![
            (
                "old".to_string(),
                ninety_days_ago - ChronoDuration::seconds(1),
            ),
            ("recent".to_string(), ninety_days_ago),
            ("new".to_string(), now),
        ];

        assert_eq!(app.secrets_older_than_ninety_days(&now), 1);
    }

    #[tokio::test]
    async fn update_popup_waits_for_login_and_dismisses_on_key() {
        let mut app = App::new();
        app.mode = InputMode::Login2FA {
            code_state: InputState::new(),
            attempt_count: 0,
        };
        app.pending_update = Some("0.1.2".to_string());
        app.pending_old_secret_count = 2;

        app.show_pending_notices_after_login(true);
        assert!(app.update_popup.is_none());

        app.mode = InputMode::Menu;
        app.show_pending_notices_after_login(false);
        assert!(app.update_popup.is_none());

        app.show_pending_notices_after_login(true);
        assert_eq!(
            app.update_popup,
            Some(UpdateNotice {
                latest_version: Some("0.1.2".to_string()),
                old_secret_count: 2,
            })
        );

        let should_exit = app
            .handle_input(crossterm::event::KeyEvent::new(
                KeyCode::Enter,
                crossterm::event::KeyModifiers::NONE,
            ))
            .await
            .unwrap();
        assert!(!should_exit);
        assert!(app.update_popup.is_none());
    }

    #[test]
    fn age_warning_popup_shows_without_an_update() {
        let mut app = App::new();
        app.pending_old_secret_count = 3;

        app.show_pending_notices_after_login(true);

        assert_eq!(
            app.update_popup,
            Some(UpdateNotice {
                latest_version: None,
                old_secret_count: 3,
            })
        );
    }
}
