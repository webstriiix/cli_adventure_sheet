//! The line that says why the server cannot be used, on every screen.

use adventure_sheet_core::client::trouble::Trouble;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::app::{App, Click, wake::KEY};

pub fn render(app: &App, frame: &mut Frame) {
    let Some(wake) = app.wake() else { return };
    let (state, key) = match (wake.waiting, wake.trouble) {
        (true, _) => ("Waiting for the server to start.", "open the page again"),
        (false, Trouble::Asleep) => ("The server is asleep.", "wake it up in the browser"),
        (false, Trouble::Down(_)) => ("The server is not running.", "open it in the browser"),
    };
    let line = Line::from(vec![
        Span::raw(format!(" {state} ")),
        Span::styled(
            KEY.to_string(),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(" {key} ")),
    ])
    .style(Style::default().fg(Color::Black).bg(Color::Yellow));

    let area = frame.area();
    let width = (line.width() as u16).min(area.width);
    let place = Rect::new(area.right() - width, area.y, width, 1.min(area.height));
    app.mouse.add(place, Click::Key(KEY));
    frame.render_widget(line, place);
}
