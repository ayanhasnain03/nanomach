use ratatui::{
    style::{Modifier, Style},
    widgets::{Block, Borders, Padding},
};

/// Soft dusk palette — cool charcoal with a calm sage accent.
pub mod color {
    use ratatui::style::Color;

    pub const BG: Color = Color::Rgb(11, 14, 17);
    pub const SURFACE: Color = Color::Rgb(17, 21, 25);
    pub const BORDER: Color = Color::Rgb(34, 42, 48);
    pub const BORDER_FOCUS: Color = Color::Rgb(126, 168, 158);
    pub const TEXT: Color = Color::Rgb(214, 222, 226);
    pub const MUTED: Color = Color::Rgb(112, 128, 134);
    pub const DIM: Color = Color::Rgb(68, 80, 86);
    pub const ACCENT: Color = Color::Rgb(142, 180, 168);
    pub const ACCENT_SOFT: Color = Color::Rgb(118, 152, 144);
    pub const USER: Color = Color::Rgb(156, 176, 188);
    pub const AGENT: Color = Color::Rgb(142, 180, 168);
    pub const THINK: Color = Color::Rgb(96, 112, 118);
    pub const TOOL: Color = Color::Rgb(128, 154, 144);
    pub const LIVE: Color = Color::Rgb(122, 184, 156);
    pub const WARN: Color = Color::Rgb(206, 172, 118);
    pub const ERROR: Color = Color::Rgb(206, 128, 128);
    pub const TIME: Color = Color::Rgb(104, 136, 144);
}

/// Human-readable duration for AI / tool timings.
pub fn format_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 10_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else if ms < 60_000 {
        format!("{}s", (ms + 500) / 1000)
    } else {
        let secs = ms / 1000;
        format!("{}m{:02}s", secs / 60, secs % 60)
    }
}

pub fn text() -> Style {
    Style::default().fg(color::TEXT).bg(color::BG)
}

pub fn muted() -> Style {
    Style::default().fg(color::MUTED).bg(color::BG)
}

pub fn dim() -> Style {
    Style::default().fg(color::DIM).bg(color::BG)
}

pub fn accent() -> Style {
    Style::default().fg(color::ACCENT).bg(color::BG)
}

pub fn time() -> Style {
    Style::default().fg(color::TIME).bg(color::BG)
}

pub fn user() -> Style {
    Style::default()
        .fg(color::USER)
        .bg(color::BG)
        .add_modifier(Modifier::BOLD)
}

pub fn agent() -> Style {
    Style::default()
        .fg(color::AGENT)
        .bg(color::BG)
        .add_modifier(Modifier::BOLD)
}

pub fn think() -> Style {
    Style::default()
        .fg(color::THINK)
        .bg(color::BG)
        .add_modifier(Modifier::ITALIC)
}

pub fn tool() -> Style {
    Style::default().fg(color::TOOL).bg(color::BG)
}

pub fn screen() -> Style {
    Style::default().bg(color::BG).fg(color::TEXT)
}

pub fn shell(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(color::BORDER).bg(color::BG))
        .style(screen())
        .title(ratatui::text::Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(color::ACCENT_SOFT)
                .bg(color::BG)
                .add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::new(1, 1, 0, 0))
}

pub fn input_block(focused: bool, line_count: usize) -> Block<'static> {
    let border = if focused {
        color::BORDER_FOCUS
    } else {
        color::BORDER
    };
    let title = if !focused {
        " … ".to_string()
    } else if line_count > 1 {
        format!(" compose · {line_count} lines ")
    } else {
        " compose ".to_string()
    };
    let hint = if focused {
        " enter send · shift+enter ↵ "
    } else {
        ""
    };
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border).bg(color::BG))
        .style(Style::default().bg(color::SURFACE).fg(color::TEXT))
        .title(ratatui::text::Span::styled(
            title,
            Style::default()
                .fg(if focused {
                    color::ACCENT_SOFT
                } else {
                    color::MUTED
                })
                .bg(color::SURFACE),
        ))
        .padding(Padding::horizontal(1));
    if !hint.is_empty() {
        block = block.title_bottom(ratatui::text::Span::styled(
            hint,
            Style::default().fg(color::DIM).bg(color::SURFACE),
        ));
    }
    block
}

pub fn section_rule() -> Block<'static> {
    Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(color::BORDER).bg(color::BG))
        .style(screen())
}

pub fn help_block(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(color::BORDER_FOCUS).bg(color::SURFACE))
        .style(Style::default().bg(color::SURFACE).fg(color::TEXT))
        .title(ratatui::text::Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(color::ACCENT)
                .bg(color::SURFACE)
                .add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::uniform(1))
}
