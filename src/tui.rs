//! Terminal event loop.

use crate::app::{App, AppEvent, InputMode};
use crate::approval::Choice;
use crate::cli::Options;
use crate::config::Config;
use crate::keybind::Action;
use crate::mode::Mode;
use crate::ui;
use crossterm::{
    event::{self, Event as CEvent, KeyCode, KeyEvent, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{io, time::Duration};
use tokio::sync::mpsc::UnboundedSender;

pub async fn run_app(config: Config, options: Options) -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut app = App::new(config, options);

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AppEvent>();

    if let Some(mut approval_rx) = app.take_approval_rx() {
        let approval_tx = tx.clone();
        tokio::spawn(async move {
            while let Some(request) = approval_rx.recv().await {
                if approval_tx.send(AppEvent::Approval(request)).is_err() {
                    break;
                }
            }
        });
    }

    // Terminal polling runs on a blocking thread; the UI loop stays async.
    let input_tx = tx.clone();
    std::thread::spawn(move || {
        let tick = Duration::from_millis(120);
        loop {
            if event::poll(tick).unwrap_or(false) {
                if let Ok(ev) = event::read() {
                    if input_tx.send(AppEvent::Input(ev)).is_err() {
                        break;
                    }
                }
            } else if input_tx.send(AppEvent::Tick).is_err() {
                break;
            }
        }
    });

    loop {
        terminal.draw(|frame| ui::render(frame, &app))?;

        let Some(event) = rx.recv().await else {
            break;
        };

        match event {
            AppEvent::Input(CEvent::Key(key)) if key.kind == KeyEventKind::Press => {
                handle_key(&mut app, key, &tx);
            }
            other => app.apply(other),
        }

        if app.should_quit {
            break;
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}

fn handle_key(app: &mut App, key: KeyEvent, tx: &UnboundedSender<AppEvent>) {
    if app.pending_approval.is_some() {
        let choice = match key.code {
            KeyCode::Char('y') => Some(Choice::Once),
            KeyCode::Char('a') => Some(Choice::Always),
            KeyCode::Char('n') | KeyCode::Esc => Some(Choice::Deny),
            _ => None,
        };
        if let Some(choice) = choice {
            app.resolve_approval(choice);
        }
        return;
    }

    let action = app.bindings.resolve(&key);

    match app.input_mode {
        InputMode::Normal => {
            if key.code == KeyCode::Enter {
                app.input_mode = InputMode::Editing;
                return;
            }
            match action {
                Some(Action::Quit) => app.should_quit = true,
                Some(Action::Edit) => app.input_mode = InputMode::Editing,
                Some(Action::ScrollUp) => app.chat_scroll = app.chat_scroll.saturating_add(3),
                Some(Action::ScrollDown) => app.chat_scroll = app.chat_scroll.saturating_sub(3),
                Some(Action::PageUp) => app.chat_scroll = app.chat_scroll.saturating_add(15),
                Some(Action::PageDown) => app.chat_scroll = app.chat_scroll.saturating_sub(15),
                Some(Action::ScrollTop) => app.chat_scroll = usize::MAX / 2,
                Some(Action::ScrollBottom) => app.chat_scroll = 0,
                Some(Action::ToolUp) => app.tool_scroll = app.tool_scroll.saturating_add(3),
                Some(Action::ToolDown) => app.tool_scroll = app.tool_scroll.saturating_sub(3),
                Some(Action::TogglePlan) => {
                    app.mode = match app.mode {
                        Mode::Plan => Mode::Build,
                        Mode::Build => Mode::Plan,
                    };
                    app.permissions.set_mode(app.mode);
                    app.push_chat("system", format!("Mode: {}", app.mode.label()));
                }
                _ => {}
            }
        }
        InputMode::Editing => match action {
            Some(Action::Send) => app.submit(tx),
            Some(Action::Cancel) => app.input_mode = InputMode::Normal,
            _ => match key.code {
                KeyCode::Backspace => {
                    app.input.pop();
                }
                KeyCode::Char(character) => app.input.push(character),
                _ => {}
            },
        },
    }
}
