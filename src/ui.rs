//! Draws the screen: the left column of panels, the main pane and the status line.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::app::{App, Panel};

pub fn draw(frame: &mut Frame, app: &App) {
    let [body, status] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(frame.area());
    let [left, main] =
        Layout::horizontal([Constraint::Percentage(35), Constraint::Percentage(65)]).areas(body);
    let [info, files, log] = Layout::vertical([
        Constraint::Length(4),
        Constraint::Percentage(50),
        Constraint::Percentage(50),
    ])
    .areas(left);

    draw_info(frame, app, info);
    draw_files(frame, app, files);
    draw_log(frame, app, log);
    draw_main(frame, app, main);
    draw_status(frame, app, status);
}

fn panel_block(app: &App, panel: Panel) -> Block<'static> {
    let number = match panel {
        Panel::Info => 1,
        Panel::Files => 2,
        Panel::Log => 3,
    };
    let block = Block::bordered().title(format!(" [{number}] {} ", panel.title()));
    if app.focus == panel {
        block.border_style(Style::new().fg(Color::Green).add_modifier(Modifier::BOLD))
    } else {
        block
    }
}

fn draw_info(frame: &mut Frame, app: &App, area: Rect) {
    let lines = match &app.info {
        Some(info) => vec![
            Line::from(info.relative_url.clone()),
            Line::from(format!("r{}", info.revision)),
        ],
        None => vec![Line::from("not read yet")],
    };
    frame.render_widget(
        Paragraph::new(lines).block(panel_block(app, Panel::Info)),
        area,
    );
}

fn draw_files(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(
        Paragraph::new("").block(panel_block(app, Panel::Files)),
        area,
    );
}

fn draw_log(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Paragraph::new("").block(panel_block(app, Panel::Log)), area);
}

fn draw_main(frame: &mut Frame, app: &App, area: Rect) {
    let lines: Vec<Line> = match (app.focus, &app.info) {
        (Panel::Info, Some(info)) => vec![
            Line::from(format!("URL:        {}", info.url)),
            Line::from(format!("Path:       {}", info.relative_url)),
            Line::from(format!("Repository: {}", info.root)),
            Line::from(format!("Revision:   {}", info.revision)),
            Line::from(format!("Directory:  {}", app.svn.dir().display())),
        ],
        _ => Vec::new(),
    };
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(Block::bordered()),
        area,
    );
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let line = match &app.message {
        Some(message) => Line::from(Span::styled(message.clone(), Style::new().fg(Color::Red))),
        None => Line::from(Span::styled(app.key_help(), Style::new().fg(Color::Cyan))),
    };
    frame.render_widget(Paragraph::new(line), area);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::tests::app;
    use crate::svn::Info;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// The screen as text, one string per row.
    pub(crate) fn render(app: &App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        let width = buffer.area.width as usize;
        buffer
            .content
            .chunks(width)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn shows_the_three_panels_and_the_working_copy() {
        let mut app = app();
        app.info = Some(Info {
            url: "file:///r/trunk".into(),
            relative_url: "^/trunk".into(),
            root: "file:///r".into(),
            revision: 7,
        });
        app.focus = Panel::Info;
        let screen = render(&app);
        assert!(screen.contains("[1] Working copy"));
        assert!(screen.contains("[2] Files"));
        assert!(screen.contains("[3] Log"));
        assert!(screen.contains("^/trunk"));
        assert!(screen.contains("URL:        file:///r/trunk"));
        assert!(screen.contains("q: quit"));
    }

    #[test]
    fn errors_replace_the_key_help() {
        let mut app = app();
        app.message = Some("svn: E155007: not a working copy".into());
        let screen = render(&app);
        assert!(screen.contains("E155007"));
        assert!(!screen.contains("q: quit"));
    }
}
