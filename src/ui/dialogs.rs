use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
    Frame,
};

use super::theme::{self, color, muted};
use crate::app::{AppState, Command};

pub fn render_help(frame: &mut Frame<'_>, area: Rect) {
    let popup = centered_rect(72, 82, area);
    frame.render_widget(Clear, popup);

    let block = theme::help_block("help").title_bottom(Span::styled(
        " esc ",
        muted(),
    ));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let mut lines: Vec<Line<'_>> = vec![
        Line::from(Span::styled(
            "Natasha — calm terminal computer agent.",
            Style::default()
                .fg(color::TEXT)
                .bg(color::SURFACE)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Code, shell, desktop, browser, git, MCP. Timings show after each turn.",
            Style::default().fg(color::MUTED).bg(color::SURFACE),
        )),
        Line::from(""),
    ];

    for row in Command::help_text() {
        if row.is_empty() {
            lines.push(Line::from(""));
        } else if row.starts_with("  ") {
            lines.push(Line::from(Span::styled(
                *row,
                Style::default().fg(color::TEXT).bg(color::SURFACE),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                (*row).to_uppercase(),
                Style::default()
                    .fg(color::ACCENT)
                    .bg(color::SURFACE)
                    .add_modifier(Modifier::BOLD),
            )));
        }
    }

    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .wrap(Wrap { trim: false }),
        inner,
    );
}

pub fn render_permission(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let Some(pending) = state.pending_permission.as_ref() else {
        return;
    };

    let popup = centered_rect(64, 36, area);
    frame.render_widget(Clear, popup);

    let block = theme::help_block("permission").title_bottom(Span::styled(
        " y allow · n deny ",
        muted(),
    ));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let lines = vec![
        Line::from(Span::styled(
            "allow this tool?",
            Style::default()
                .fg(color::ACCENT)
                .bg(color::SURFACE)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            pending.tool.as_str(),
            Style::default()
                .fg(color::TEXT)
                .bg(color::SURFACE)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            pending.detail.as_str(),
            Style::default().fg(color::MUTED).bg(color::SURFACE),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "y / Enter    allow",
            Style::default().fg(color::LIVE).bg(color::SURFACE),
        )),
        Line::from(Span::styled(
            "n / Esc      deny",
            Style::default().fg(color::ERROR).bg(color::SURFACE),
        )),
    ];

    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .wrap(Wrap { trim: false }),
        inner,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}
