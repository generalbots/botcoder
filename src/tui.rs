use crossterm::{
    event::{self, Event as CEvent, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{io, time::Duration};
use tokio::sync::mpsc;

use crate::app::{App, InputMode};
use crate::ui;

pub enum AppEvent {
    Input(CEvent),
    Tick,
    LLMResponse(String),
    SystemMessage(String),
}

pub async fn run_app() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();

    let (tx, mut rx) = mpsc::unbounded_channel();
    let tick_rate = Duration::from_millis(250);

    // Terminal event thread
    let tx_clone = tx.clone();
    tokio::spawn(async move {
        loop {
            if event::poll(tick_rate).unwrap() {
                if let Ok(event) = event::read() {
                    tx_clone.send(AppEvent::Input(event)).unwrap();
                }
            }
            tx_clone.send(AppEvent::Tick).unwrap();
        }
    });

    loop {
        terminal.draw(|f| ui::render(f, &app))?;

        if let Some(event) = rx.recv().await {
            match event {
                AppEvent::Input(CEvent::Key(key)) => {
                    match app.input_mode {
                        InputMode::Normal => match key.code {
                            KeyCode::Char('i') => {
                                app.input_mode = InputMode::Editing;
                            }
                            KeyCode::Char('q') | KeyCode::Esc => {
                                app.should_quit = true;
                            }
                            _ => {}
                        },
                        InputMode::Editing => match key.code {
                            KeyCode::Enter => {
                                if !app.input.is_empty() {
                                    let msg = app.input.clone();
                                    app.input.clear();
                                    app.handle_command(&msg, tx.clone());
                                }
                            }
                            KeyCode::Char(c) => {
                                app.input.push(c);
                            }
                            KeyCode::Backspace => {
                                app.input.pop();
                            }
                            KeyCode::Esc => {
                                app.input_mode = InputMode::Normal;
                            }
                            _ => {}
                        }
                    }
                }
                AppEvent::LLMResponse(resp) => {
                    app.messages.push(format!("Assistant: {}", resp));
                }
                AppEvent::Tick => {}
                _ => {}
            }
        }

        if app.should_quit {
            break;
        }
    }

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
    )?;
    terminal.show_cursor()?;

    Ok(())
}
