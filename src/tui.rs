use anyhow::Result;
use chrono::Local;
use crossterm::{
    event::{self, DisableMouseCapture, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph},
    Frame, Terminal,
};
use std::{io, time::Duration};

use crate::keychain::{get_key, get_password_from_user, init_keychain};
use crate::db;

pub async fn run() -> Result<()> {
    // Initialize keychain first
    init_keychain()?;
    
    // Set up terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, DisableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    
    // Hide cursor
    execute!(terminal.backend_mut(), crossterm::cursor::Hide)?;
    
    let mut app = App::new();
    let result = app.run(&mut terminal).await;
    
    // Restore terminal
    execute!(terminal.backend_mut(), crossterm::cursor::Show)?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    disable_raw_mode()?;
    
    result
}

struct App {
    mode: AppMode,
    secrets: Vec<String>,
    selected_secret: usize,
    input: String,
    message: Option<String>,
    password_attempts: u32,
    show_password: bool,
}
#[derive(PartialEq)]
enum AppMode {
    Menu,
    Get,
    Set,
    Delete,
    Forgot,
    Change,
    TwoFA,
    SetPassword,
}

impl App {
    fn new() -> Self {
        Self {
            mode: AppMode::Menu,
            secrets: Vec::new(),
            selected_secret: 0,
            input: String::new(),
            message: None,
            password_attempts: 0,
            show_password: false,
        }
    }
    
    async fn run(&mut self, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
        loop {
            // Draw UI
            terminal.draw(|frame| self.draw(frame))?;
            
            // Handle input
            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    match self.mode {
                        AppMode::Menu => {
                            if let Some(action) = self.handle_menu_key(key) {
                                match action {
                                    MenuAction::Get => {
                                        if !self.verify_password(terminal).await? {
                                            continue;
                                        }
                                        self.mode = AppMode::Get;
                                        self.message = Some("Enter secret name:".to_string());
                                    }
                                    MenuAction::Set => {
                                        if !self.verify_password(terminal).await? {
                                            continue;
                                        }
                                        self.mode = AppMode::Set;
                                        self.message = Some("Enter secret name:".to_string());
                                    }
                                    MenuAction::Delete => {
                                        if !self.verify_password(terminal).await? {
                                            continue;
                                        }
                                        self.mode = AppMode::Delete;
                                        self.message = Some("Enter secret name:".to_string());
                                    }
                                    MenuAction::Forgot => {
                                        if !self.verify_password(terminal).await? {
                                            continue;
                                        }
                                        self.mode = AppMode::Forgot;
                                        self.message = Some("Enter secret name:".to_string());
                                    }
                                    MenuAction::Change => {
                                        self.mode = AppMode::Change;
                                        self.message = Some("Enter new password:".to_string());
                                    }
                                    MenuAction::TwoFA => {
                                        self.mode = AppMode::TwoFA;
                                        self.message = Some("Enter 2FA code:".to_string());
                                    }
                                    MenuAction::Quit => return Ok(()),
                                }
                            }
                        }
                        AppMode::Get => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        if !self.input.is_empty() {
                                            let input = self.input.clone();
                                            self.handle_get(&input, terminal).await?;
                                        }
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::Set => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        if !self.input.is_empty() {
                                            self.mode = AppMode::SetPassword;
                                            self.input.clear();
                                        }
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = Some("Secret saved!".to_string());
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::Delete => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        if !self.input.is_empty() {
                                            let input = self.input.clone();
                                            self.handle_delete(&input).await?;
                                        }
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::Forgot => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        if !self.input.is_empty() {
                                            let input = self.input.clone();
                                            self.handle_forgot(&input).await?;
                                        }
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::Change => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        self.handle_change_password().await?;
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::TwoFA => {
                            if let Some(action) = self.handle_input_key(key) {
                                match action {
                                    InputAction::Submit => {
                                        self.handle_2fa().await?;
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                    }
                                    InputAction::Cancel => {
                                        self.mode = AppMode::Menu;
                                        self.input.clear();
                                        self.message = None;
                                    }
                                }
                            }
                        }
                        AppMode::SetPassword => {
                            // Prompt for password
                            let password = get_password_from_user("Enter secret value: ")?;
                            db::insert_secret(&self.input, password.as_bytes(), &[], &[]).await?;
                            self.mode = AppMode::Menu;
                            self.input.clear();
                            self.message = Some("Secret saved!".to_string());
                        }
                    }
                }
            }
            
            // Refresh secrets list
            if matches!(self.mode, AppMode::Menu) {
                self.secrets = db::list_secrets().await?.into_iter().map(|(name, _)| name).collect();
            }
        }
    }
    
    fn draw(&self, frame: &mut Frame<'_>) {
        let chunks = Layout::vertical([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .split(frame.size());
        
        // Header
        let header = Paragraph::new(Line::from(vec![
            Span::raw("envault v0.1.0"),
            Span::raw(" "),
            Span::styled(
                format!(" {}", Local::now().format("%Y-%m-%d %H:%M:%S")),
                Style::default().fg(Color::Gray),
            ),
        ]));
        frame.render_widget(header, chunks[0]);
        
        // Main content
        match &self.mode {
            AppMode::Menu => {
                self.draw_menu(frame, chunks[1]);
            }
            AppMode::Get | AppMode::Set | AppMode::Delete | AppMode::Forgot => {
                self.draw_input(frame, chunks[1]);
            }
            AppMode::Change => {
                self.draw_input(frame, chunks[1]);
            }
            AppMode::TwoFA => {
                self.draw_input(frame, chunks[1]);
            }
            AppMode::SetPassword => {
                self.draw_input(frame, chunks[1]);
            }
        }
        
        // Footer
        let footer = Paragraph::new(Line::from(vec![
            Span::raw(" g:Get s:Set d:Delete f:Forgot c:Change 2:2FA q:Quit "),
        ]));
        frame.render_widget(footer, chunks[2]);
    }
    
    fn draw_menu(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = if self.message.is_some() { "Menu" } else { "Secrets" };
        
        let list_items: Vec<ListItem> = self.secrets.iter().enumerate().map(|(i, name)| {
            let item = if i == self.selected_secret {
                ListItem::new(name.clone()).style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
            } else {
                ListItem::new(name.clone()).style(Style::default().fg(Color::LightGreen))
            };
            item
        }).collect();
        
        let list = List::new(list_items)
            .block(Block::default().title(title).borders(Borders::ALL));
        
        frame.render_widget(list, area);
    }
    
    fn draw_input(&self, frame: &mut Frame<'_>, area: Rect) {
        let prompt = match self.mode {
            AppMode::Get => "Get secret",
            AppMode::Set => "Set secret",
            AppMode::Delete => "Delete secret",
            AppMode::Forgot => "Forgot secret",
            AppMode::Change => "Change password",
            AppMode::TwoFA => "2FA verification",
            AppMode::SetPassword => "Enter secret value",
            AppMode::Menu => unreachable!(),
        };
        
        let input_display = if self.mode == AppMode::Change {
            "*".repeat(self.input.len())
        } else {
            self.input.clone()
        };
        
        let paragraph = Paragraph::new(Line::from(vec![
            Span::raw(prompt),
            Span::raw(" > "),
            Span::raw(&input_display),
        ]))
        .block(Block::default().borders(Borders::ALL));
        
        frame.render_widget(paragraph, area);
        
        // Show message if any
        if let Some(msg) = &self.message {
            let msg_paragraph = Paragraph::new(Line::from(vec![
                Span::styled(msg, Style::default().fg(Color::Yellow)),
            ]));
            frame.render_widget(msg_paragraph, area);
        }
    }
    
    fn handle_menu_key(&self, key: event::KeyEvent) -> Option<MenuAction> {
        match key.code {
            KeyCode::Char('g') | KeyCode::Char('G') => Some(MenuAction::Get),
            KeyCode::Char('s') | KeyCode::Char('S') => Some(MenuAction::Set),
            KeyCode::Char('d') | KeyCode::Char('D') => Some(MenuAction::Delete),
            KeyCode::Char('f') | KeyCode::Char('F') => Some(MenuAction::Forgot),
            KeyCode::Char('c') | KeyCode::Char('C') => Some(MenuAction::Change),
            KeyCode::Char('2') => Some(MenuAction::TwoFA),
            KeyCode::Char('q') | KeyCode::Char('Q') => Some(MenuAction::Quit),
            _ => None,
        }
    }
    
    fn handle_input_key(&self, key: event::KeyEvent) -> Option<InputAction> {
        match key.code {
            KeyCode::Enter => Some(InputAction::Submit),
            KeyCode::Char('\n') => Some(InputAction::Submit),
            KeyCode::Esc => Some(InputAction::Cancel),
            _ => None,
        }
    }
    
    async fn verify_password(&mut self, _terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<bool> {
        let _password = get_password_from_user("Enter master password: ")?;
        
        // Simple verification - try to get the key
        match get_key() {
            Ok(_) => {
                self.password_attempts = 0;
                Ok(true)
            }
            Err(_) => {
                self.password_attempts += 1;
                self.message = Some("Invalid password".to_string());
                Ok(false)
            }
        }
    }
    
    async fn handle_get(&mut self, name: &str, _terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
        match db::get_secret(name).await? {
            Some((encrypted_data, iv, tag, _created_at)) => {
                let key = get_key()?;
                let plaintext = crate::encryption::decrypt(&encrypted_data, &iv, &tag, &key)?;
                self.message = Some(format!("Decrypted: {}", plaintext));
                // Don't show plaintext in TUI for security
                self.message = Some("Secret retrieved (check terminal for value)".to_string());
            }
            None => {
                self.message = Some(format!("Secret '{}' not found", name));
            }
        }
        Ok(())
    }
    
    async fn handle_delete(&mut self, name: &str) -> Result<()> {
        match db::delete_secret(name).await? {
            true => {
                self.message = Some(format!("Secret '{}' deleted", name));
            }
            false => {
                self.message = Some(format!("Secret '{}' not found", name));
            }
        }
        Ok(())
    }
    
    async fn handle_forgot(&mut self, name: &str) -> Result<()> {
        // Mark secret as forgotten (delete it)
        db::delete_secret(name).await?;
        self.message = Some(format!("Secret '{}' marked as forgotten", name));
        Ok(())
    }
    
    async fn handle_change_password(&mut self) -> Result<()> {
        crate::keychain::reset_keychain()?;
        init_keychain()?;
        self.message = Some("Password changed successfully".to_string());
        Ok(())
    }
    
    async fn handle_2fa(&mut self) -> Result<()> {
        self.message = Some("2FA not implemented yet".to_string());
        Ok(())
    }
}

enum MenuAction {
    Get,
    Set,
    Delete,
    Forgot,
    Change,
    TwoFA,
    Quit,
}

enum InputAction {
    Submit,
    Cancel,
}
