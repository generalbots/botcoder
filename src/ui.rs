use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, List, ListItem},
    Frame,
};

use crate::app::App;

pub fn render(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(3), // Header/Status
                Constraint::Min(1),    // Main Content
                Constraint::Length(3), // Input Box
            ]
            .as_ref(),
        )
        .split(f.area());

    let provider_name = app.config.active_provider.clone();
    let header_text = format!(" Provider: {} | Model: {} | TPM: {}/{} ", provider_name, app.active_model, app.tpm_usage, app.max_tpm);
    let header = Paragraph::new(header_text)
        .block(Block::default().title(" Status ").borders(Borders::ALL))
        .style(Style::default().fg(Color::Cyan));
    f.render_widget(header, chunks[0]);

    // Split Main Content into Chat and Context
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(
            [
                Constraint::Percentage(75), // Chat
                Constraint::Percentage(25), // Context
            ]
            .as_ref(),
        )
        .split(chunks[1]);

    // 2. Chat Pane
    let messages: Vec<ListItem> = app
        .messages
        .iter()
        .map(|m| {
            let content = vec![Line::from(Span::raw(m))];
            ListItem::new(content)
        })
        .collect();
    let messages_list = List::new(messages)
        .block(Block::default().borders(Borders::ALL).title(" Conversation "));
    f.render_widget(messages_list, main_chunks[0]);

    // 3. Context Pane
    let context_items: Vec<ListItem> = app
        .context_files
        .iter()
        .map(|file| ListItem::new(Line::from(Span::raw(file))))
        .collect();
    let context_list = List::new(context_items)
        .block(Block::default().borders(Borders::ALL).title(" Workspace "));
    f.render_widget(context_list, main_chunks[1]);

    // 4. Input Box
    let input_block = Block::default().title(" Command / Instruction (Press 'i' to edit, 'ESC' to stop, 'Enter' to send) ").borders(Borders::ALL);
    let input_text = Paragraph::new(app.input.as_str())
        .block(input_block)
        .style(match app.input_mode {
            crate::app::InputMode::Editing => Style::default().fg(Color::Yellow),
            crate::app::InputMode::Normal => Style::default(),
        });
    f.render_widget(input_text, chunks[2]);

    // Make the cursor visible
    if let crate::app::InputMode::Editing = app.input_mode {
        f.set_cursor_position((
            chunks[2].x + app.input.len() as u16 + 1,
            chunks[2].y + 1,
        ));
    }
}
