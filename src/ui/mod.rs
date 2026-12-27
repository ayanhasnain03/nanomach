mod chat;
mod dialogs;
mod status;
mod theme;

use ratatui::{
    layout::{Constraint, Direction, Layout},
    widgets::Block,
    Frame,
};

use crate::app::AppState;

pub use chat::render_chat;
pub use status::{render_footer, render_header, render_input};

pub fn render(frame: &mut Frame<'_>, state: &AppState) {
    let area = frame.area();

    frame.render_widget(Block::default().style(theme::screen()), area);

    let shell = theme::shell(&state.title);
    let inner = shell.inner(area);
    frame.render_widget(shell, area);

    let input_h = status::input_widget_height(state);
    // Keep chat usable: never let the compose box eat the whole screen.
    let input_h = input_h.min(inner.height.saturating_sub(10).max(5));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(input_h),
            Constraint::Length(1),
        ])
        .split(inner);

    render_header(frame, chunks[0], state);
    frame.render_widget(theme::section_rule(), chunks[1]);
    render_chat(frame, chunks[2], state);
    render_input(frame, chunks[3], state);
    render_footer(frame, chunks[4], state);

    if state.pending_permission.is_some() {
        dialogs::render_permission(frame, area, state);
    } else if state.show_help {
        dialogs::render_help(frame, area);
    }
}
