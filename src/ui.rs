//! Ratatui rendering.
//!
//! Layout: status header, conversation (left), tools + stats (right), input.

use crate::app::{App, InputMode};
use crate::theme::Theme;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

pub fn render(frame: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(3),
        ])
        .split(frame.area());

    render_header(frame, app, chunks[0]);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(chunks[1]);

    render_chat(frame, app, columns[0]);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(65), Constraint::Percentage(35)])
        .split(columns[1]);

    render_tools(frame, app, right[0]);
    render_stats(frame, app, right[1]);
    render_input(frame, app, chunks[2]);

    if app.pending_approval.is_some() {
        render_approval(frame, app);
    }
}

fn render_approval(frame: &mut Frame, app: &App) {
    let Some(request) = &app.pending_approval else {
        return;
    };
    let subject: String = request.subject.chars().take(140).collect();
    let text = format!(
        "Allow {} ?\n\n{}\n\n[y] once    [a] always this session    [n] deny",
        request.category, subject
    );
    let area = centered(frame.area(), 68, 9);
    let widget = Paragraph::new(text)
        .block(
            Block::default()
                .title(" permission ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.border)),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(Clear, area);
    frame.render_widget(widget, area);
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = area.width.min(width);
    let height = area.height.min(height);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let state = if app.busy { "working" } else { "idle" };
    let title = format!(" {} · {} · {} ", app.provider_name, app.model, state);
    let indication = if app.busy {
        Span::styled("● streaming…", Style::default().fg(app.theme.tool))
    } else {
        Span::styled("○ ready", Style::default().fg(app.theme.muted))
    };
    let mode_color = match app.mode {
        crate::mode::Mode::Plan => app.theme.mode_plan,
        crate::mode::Mode::Build => app.theme.mode_build,
    };

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            format!("[{}] ", app.mode.label()),
            Style::default().fg(mode_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            title,
            Style::default()
                .fg(app.theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        indication,
    ]))
    .block(Block::default().borders(Borders::ALL).title(" vibe "));

    frame.render_widget(header, area);
}

fn render_chat(frame: &mut Frame, app: &App, area: Rect) {
    let width = area.width.saturating_sub(2).max(1) as usize;
    let mut lines: Vec<Line> = Vec::new();

    for line in &app.chat {
        let (color, prefix) = style_for(&line.role, &app.theme);
        for (index, wrapped) in wrap_text(&line.text, width.saturating_sub(prefix.len()))
            .iter()
            .enumerate()
        {
            let lead = if index == 0 {
                prefix.clone()
            } else {
                " ".repeat(prefix.len())
            };
            lines.push(Line::from(vec![
                Span::styled(lead, Style::default().fg(color)),
                Span::raw(wrapped.clone()),
            ]));
        }
    }

    let height = area.height.saturating_sub(2).max(1) as usize;
    let max_start = lines.len().saturating_sub(height);
    let start = max_start.saturating_sub(app.chat_scroll);
    let end = (start + height).min(lines.len());
    let visible: Vec<Line> = lines[start..end].to_vec();

    let widget = Paragraph::new(visible)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" conversation "),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(widget, area);
}

fn render_tools(frame: &mut Frame, app: &App, area: Rect) {
    let width = area.width.saturating_sub(2).max(1) as usize;
    let mut lines: Vec<Line> = Vec::new();
    for entry in &app.tool_log {
        for wrapped in wrap_text(entry, width) {
            let color = if wrapped.starts_with('✗') {
                app.theme.error
            } else if wrapped.starts_with('✓') {
                app.theme.mode_build
            } else if wrapped.starts_with('→') {
                app.theme.tool
            } else {
                app.theme.muted
            };
            lines.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(color),
            )));
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "no tool calls yet",
            Style::default().fg(app.theme.muted),
        )));
    }

    let height = area.height.saturating_sub(2).max(1) as usize;
    let max_start = lines.len().saturating_sub(height);
    let start = max_start.saturating_sub(app.tool_scroll);
    let end = (start + height).min(lines.len());

    let widget = Paragraph::new(lines[start..end].to_vec())
        .block(Block::default().borders(Borders::ALL).title(" tools "));
    frame.render_widget(widget, area);
}

fn render_stats(frame: &mut Frame, app: &App, area: Rect) {
    let lines = vec![
        Line::from(vec![
            Span::styled("root  ", Style::default().fg(app.theme.muted)),
            Span::raw(app.project_root.display().to_string()),
        ]),
        Line::from(vec![
            Span::styled("mode  ", Style::default().fg(app.theme.muted)),
            Span::raw(app.mode.label()),
        ]),
        Line::from(vec![
            Span::styled("parallel", Style::default().fg(app.theme.muted)),
            Span::raw(if app.parallel_max == 0 {
                " off".to_string()
            } else {
                format!(" max {}", app.parallel_max)
            }),
        ]),
        Line::from(vec![
            Span::styled("turn  ", Style::default().fg(app.theme.muted)),
            Span::raw(app.turn.to_string()),
        ]),
        Line::from(vec![
            Span::styled("tools ", Style::default().fg(app.theme.muted)),
            Span::raw(format!("{} calls", app.tool_log.len())),
        ]),
        Line::from(vec![
            Span::styled("session", Style::default().fg(app.theme.muted)),
            Span::raw(format!(
                " {}",
                &app.session.id[..8.min(app.session.id.len())]
            )),
        ]),
        Line::from(vec![
            Span::styled("keys  ", Style::default().fg(app.theme.muted)),
            Span::raw("i edit · ^p mode · ↑↓ scroll · q quit"),
        ]),
    ];

    let widget = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(" status "))
        .wrap(Wrap { trim: true });
    frame.render_widget(widget, area);
}

fn render_input(frame: &mut Frame, app: &App, area: Rect) {
    let (color, title) = match app.input_mode {
        InputMode::Editing => (app.theme.tool, " message (Enter send · Esc cancel) "),
        InputMode::Normal => (app.theme.muted, " press i to type "),
    };

    let widget = Paragraph::new(app.input.as_str())
        .block(Block::default().borders(Borders::ALL).title(title))
        .style(Style::default().fg(color));
    frame.render_widget(widget, area);

    if app.input_mode == InputMode::Editing {
        let x = area.x + 1 + app.input.chars().count().min(area.width as usize - 2) as u16;
        let y = area.y + 1;
        frame.set_cursor_position((x, y));
    }
}

fn style_for(role: &str, theme: &Theme) -> (Color, String) {
    match role {
        "user" => (theme.user, "you   › ".to_string()),
        "assistant" => (theme.assistant, "agent › ".to_string()),
        "tool" => (theme.tool, "tool  › ".to_string()),
        "error" => (theme.error, "error › ".to_string()),
        _ => (theme.muted, "system› ".to_string()),
    }
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut output = Vec::new();

    for raw in text.split('\n') {
        if raw.is_empty() {
            output.push(String::new());
            continue;
        }
        let mut current = String::new();
        for character in raw.chars() {
            if current.chars().count() >= width {
                output.push(std::mem::take(&mut current));
            }
            current.push(character);
        }
        output.push(current);
    }

    if output.is_empty() {
        output.push(String::new());
    }
    output
}

#[cfg(test)]
mod tests {
    use super::wrap_text;

    #[test]
    fn wraps_long_lines() {
        let lines = wrap_text("abcdef", 3);
        assert_eq!(lines, vec!["abc", "def"]);
    }

    #[test]
    fn preserves_newlines() {
        let lines = wrap_text("a\nb", 10);
        assert_eq!(lines, vec!["a", "b"]);
    }
}
