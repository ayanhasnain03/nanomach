use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use super::theme::{self, color, dim, format_duration, muted, time};
use crate::app::{AppState, ConnectionStatus};

/// Visible text rows for the compose textarea (excluding borders).
pub fn input_text_rows(state: &AppState) -> u16 {
    const MIN: usize = 3;
    const MAX: usize = 12;
    state.input.line_count().clamp(MIN, MAX) as u16
}

/// Total widget height including the border box.
pub fn input_widget_height(state: &AppState) -> u16 {
    input_text_rows(state).saturating_add(2)
}

pub fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let (dot, status_style) = match state.connection {
        ConnectionStatus::Connected => (
            "●",
            Style::default().fg(color::LIVE).bg(color::BG),
        ),
        ConnectionStatus::Connecting => (
            "●",
            Style::default().fg(color::ACCENT).bg(color::BG),
        ),
        ConnectionStatus::Disconnected => (
            "○",
            Style::default().fg(color::ERROR).bg(color::BG),
        ),
    };

    let status = match state.connection {
        ConnectionStatus::Connected => Span::styled(format!("{dot} ready"), status_style),
        ConnectionStatus::Connecting => {
            let ms = state.agent_elapsed_ms().unwrap_or(0);
            let soft = if state.tick_count % 8 < 4 {
                status_style
            } else {
                Style::default().fg(color::ACCENT_SOFT).bg(color::BG)
            };
            Span::styled(format!("{dot} {}", format_duration(ms)), soft)
        }
        ConnectionStatus::Disconnected => Span::styled(format!("{dot} offline"), status_style),
    };

    let left = Line::from(vec![
        Span::styled(
            "natasha",
            Style::default()
                .fg(color::ACCENT)
                .bg(color::BG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", dim()),
        Span::styled(&state.model, muted()),
        Span::styled(format!("  ·  {} tools", state.tool_names.len()), dim()),
    ]);

    let right = Line::from(status).alignment(Alignment::Right);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(72), Constraint::Percentage(28)])
        .split(area);

    frame.render_widget(Paragraph::new(left).style(theme::screen()), cols[0]);
    frame.render_widget(Paragraph::new(right).style(theme::screen()), cols[1]);
}

pub fn render_input(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = !state.show_help && !state.agent_busy && state.pending_permission.is_none();
    let lines_n = state.input.line_count();
    let block = theme::input_block(focused, lines_n);

    let body: Vec<Line<'_>> = if state.agent_busy {
        let ms = state.agent_elapsed_ms().unwrap_or(0);
        vec![Line::from(vec![
            Span::styled("  working  ·  ", muted_surface()),
            Span::styled(
                format_duration(ms),
                Style::default().fg(color::TIME).bg(color::SURFACE),
            ),
            Span::styled("  ·  esc cancel", muted_surface()),
        ])]
    } else if state.pending_permission.is_some() {
        vec![Line::from(Span::styled(
            "  waiting  ·  y allow  ·  n deny",
            Style::default().fg(color::WARN).bg(color::SURFACE),
        ))]
    } else if state.input.is_empty() && focused {
        vec![Line::from(vec![
            Span::styled("› ", accent_surface()),
            Span::styled("message, notes, or code…", muted_surface()),
            cursor_span(state, true),
        ])]
    } else {
        compose_lines(state, focused)
    };

    // Scroll so the cursor line stays visible inside the fixed-height box.
    let visible = area.height.saturating_sub(2) as usize;
    let (cur_line, _) = state.input.cursor_line_col();
    let total = body.len();
    let scroll = if total > visible {
        cur_line.saturating_add(1).saturating_sub(visible)
    } else {
        0
    };
    let end = (scroll + visible).min(total);
    let window = body[scroll..end].to_vec();

    frame.render_widget(
        Paragraph::new(window)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn compose_lines(state: &AppState, focused: bool) -> Vec<Line<'static>> {
    let lines = state.input.lines();
    let (cur_line, cur_col) = state.input.cursor_line_col();
    let text_style = Style::default().fg(color::TEXT).bg(color::SURFACE);

    lines
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let gutter = if i == 0 {
                Span::styled("› ", accent_surface())
            } else {
                Span::styled("  ", Style::default().bg(color::SURFACE))
            };

            if focused && i == cur_line {
                let chars: Vec<char> = text.chars().collect();
                let at = cur_col.min(chars.len());
                let left: String = chars[..at].iter().collect();
                let right: String = chars[at..].iter().collect();
                Line::from(vec![
                    gutter,
                    Span::styled(left, text_style),
                    cursor_span(state, true),
                    Span::styled(right, text_style),
                ])
            } else {
                Line::from(vec![gutter, Span::styled(text, text_style)])
            }
        })
        .collect()
}

fn accent_surface() -> Style {
    Style::default().fg(color::ACCENT).bg(color::SURFACE)
}

fn muted_surface() -> Style {
    Style::default().fg(color::MUTED).bg(color::SURFACE)
}

fn cursor_span(state: &AppState, focused: bool) -> Span<'static> {
    if !focused {
        return Span::raw("");
    }
    if state.tick_count % 8 < 4 {
        Span::styled("▌", accent_surface())
    } else {
        Span::styled(
            " ",
            Style::default().fg(color::MUTED).bg(color::SURFACE),
        )
    }
}

pub fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = if let Some(notice) = &state.notice {
        Line::from(Span::styled(format!("  {notice}"), muted()))
    } else if state.agent_busy {
        let ms = state.agent_elapsed_ms().unwrap_or(0);
        Line::from(vec![
            Span::styled("  ", theme::screen()),
            Span::styled(format_duration(ms), time()),
            Span::styled("  ·  esc cancel  ·  pgup/pgdn  ·  f1", muted()),
        ])
    } else if let Some(ms) = state.last_turn_ms {
        Line::from(vec![
            Span::styled("  last  ", muted()),
            Span::styled(format_duration(ms), time()),
            Span::styled(
                "  ·  enter send  ·  shift+enter newline  ·  f1",
                muted(),
            ),
        ])
    } else {
        Line::from(Span::styled(
            "  enter send  ·  shift+enter newline  ·  ↑↓ lines/history  ·  f1  ·  ctrl+q",
            muted(),
        ))
    };
    frame.render_widget(Paragraph::new(line).style(theme::screen()), area);
}
