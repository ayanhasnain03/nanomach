use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use super::theme::{self, color, dim, format_duration, muted, time};
use crate::app::{AppState, MessageRole};

pub fn render_chat(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let only_system = state
        .messages
        .iter()
        .all(|m| matches!(m.role, MessageRole::System));

    if only_system || state.messages.is_empty() {
        render_welcome(frame, area, state);
        return;
    }

    let mut lines: Vec<Line<'_>> = Vec::with_capacity(state.messages.len() * 3);
    let live_ms = state.agent_elapsed_ms();

    for (i, message) in state.messages.iter().enumerate() {
        let is_live_agent = matches!(message.role, MessageRole::Agent)
            && state.agent_busy
            && state
                .messages
                .iter()
                .rposition(|m| m.role == MessageRole::Agent)
                == Some(i);

        match message.role {
            MessageRole::User => {
                lines.push(Line::from(vec![
                    Span::styled("  ", theme::screen()),
                    Span::styled("you", theme::user()),
                ]));
                push_body(&mut lines, &message.content, theme::text());
                lines.push(Line::from(""));
            }
            MessageRole::Agent => {
                let mut header = vec![
                    Span::styled("  ", theme::screen()),
                    Span::styled("natasha", theme::agent()),
                ];
                let timing = if is_live_agent {
                    live_ms
                } else {
                    message.elapsed_ms
                };
                if let Some(ms) = timing {
                    header.push(Span::styled("  ·  ", dim()));
                    header.push(Span::styled(format_duration(ms), time()));
                }
                lines.push(Line::from(header));
                let body = if message.content.is_empty() && state.agent_busy {
                    spinner(state.tick_count, live_ms)
                } else {
                    message.content.clone()
                };
                push_body(&mut lines, &body, theme::text());
                lines.push(Line::from(""));
            }
            MessageRole::Thinking => {
                lines.push(Line::from(vec![
                    Span::styled("  ", theme::screen()),
                    Span::styled("thinking", theme::think().add_modifier(Modifier::BOLD)),
                ]));
                push_body(&mut lines, &message.content, theme::think());
                lines.push(Line::from(""));
            }
            MessageRole::Tool => {
                let (glyph, style) = if message.content.starts_with("running ") {
                    ("·", muted())
                } else if message.content.contains("failed") {
                    (
                        "×",
                        Style::default().fg(color::ERROR).bg(color::BG),
                    )
                } else {
                    (
                        "✓",
                        Style::default().fg(color::LIVE).bg(color::BG),
                    )
                };
                let mut spans = vec![
                    Span::styled(format!("  {glyph}  "), style),
                    Span::styled(message.content.clone(), theme::tool()),
                ];
                if let Some(ms) = message.elapsed_ms {
                    spans.push(Span::styled("  ·  ", dim()));
                    spans.push(Span::styled(format_duration(ms), time()));
                }
                lines.push(Line::from(spans));
            }
            MessageRole::System => {
                lines.push(Line::from(Span::styled(
                    format!("  ·  {}", message.content),
                    muted().add_modifier(Modifier::ITALIC),
                )));
                lines.push(Line::from(""));
            }
        }
    }

    let visible = area.height as usize;
    let total = lines.len();
    let max_offset = total.saturating_sub(visible);
    let offset = (state.scroll_offset as usize).min(max_offset);
    let start = total.saturating_sub(visible + offset);
    let end = total.saturating_sub(offset);
    let mut window = lines[start..end].to_vec();

    if offset < max_offset && !window.is_empty() {
        window[0] = Line::from(Span::styled("  ↑ earlier", dim()));
    }
    if offset > 0 && !window.is_empty() {
        let last = window.len() - 1;
        window[last] = Line::from(Span::styled("  ↓ later", dim()));
    }

    let widget = Paragraph::new(window)
        .style(theme::screen())
        .wrap(Wrap { trim: false });
    frame.render_widget(widget, area);
}

fn render_welcome(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let pulse = state.tick_count % 16;
    let gem = if pulse < 8 { "·" } else { "◦" };

    let online = matches!(
        state.connection,
        crate::app::ConnectionStatus::Connected
    );

    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!("  {gem}  "),
                Style::default().fg(color::ACCENT).bg(color::BG),
            ),
            Span::styled(
                "natasha",
                Style::default()
                    .fg(color::ACCENT)
                    .bg(color::BG)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled(
            "     quiet terminal agent",
            muted(),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  Paste long prompts or code below — shift+enter for a new line,",
            theme::text(),
        )),
        Line::from(Span::styled(
            "  enter to send. Edit, shell, desktop, MCP — timings included.",
            theme::text(),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("  status   ", muted()),
            Span::styled(
                if online {
                    "online · ready"
                } else {
                    "offline · need API key"
                },
                if online {
                    Style::default().fg(color::LIVE).bg(color::BG)
                } else {
                    Style::default().fg(color::WARN).bg(color::BG)
                },
            ),
        ]),
        Line::from(vec![
            Span::styled("  model    ", muted()),
            Span::styled(state.model.clone(), theme::text()),
        ]),
        Line::from(""),
        Line::from(Span::styled("  try", muted())),
        Line::from(Span::styled(
            "    explain this repo",
            Style::default().fg(color::USER).bg(color::BG),
        )),
        Line::from(Span::styled(
            "    /tools   /mcp   /help",
            Style::default().fg(color::DIM).bg(color::BG),
        )),
    ];

    for msg in &state.messages {
        if matches!(msg.role, MessageRole::System) && !msg.content.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!("  ·  {}", msg.content),
                muted().add_modifier(Modifier::ITALIC),
            )));
        }
    }

    let widget = Paragraph::new(lines)
        .style(theme::screen())
        .wrap(Wrap { trim: false });
    frame.render_widget(widget, area);
}

fn spinner(tick: u64, elapsed_ms: Option<u64>) -> String {
    const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let frame = FRAMES[(tick as usize / 2) % FRAMES.len()];
    match elapsed_ms {
        Some(ms) => format!("{frame}  working · {}", format_duration(ms)),
        None => format!("{frame}  working…"),
    }
}

fn push_body(lines: &mut Vec<Line<'_>>, body: &str, style: Style) {
    if body.is_empty() {
        return;
    }
    for row in body.lines() {
        if row.starts_with("```") || row.starts_with("    ") {
            lines.push(Line::from(Span::styled(
                format!("  {row}"),
                Style::default().fg(color::MUTED).bg(color::BG),
            )));
        } else if row.starts_with("# ") {
            lines.push(Line::from(Span::styled(
                format!("  {}", &row[2..]),
                style.add_modifier(Modifier::BOLD),
            )));
        } else if row.starts_with("- ") || row.starts_with("* ") {
            lines.push(Line::from(vec![
                Span::styled("  · ", muted()),
                Span::styled(row[2..].to_string(), style),
            ]));
        } else {
            lines.push(Line::from(Span::styled(format!("  {row}"), style)));
        }
    }
}
