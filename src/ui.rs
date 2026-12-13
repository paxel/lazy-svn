//! Draws the screen: the left column of panels, the main pane and the status line.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{
    App, CheckoutField, CopyField, FileRow, Panel, Popup, RevisionPaths, inner_rows, list_offset,
};
use crate::branches::BranchTab;
use crate::svn::Item;
use crate::theme::Theme;

/// Where each part of the screen is drawn.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Areas {
    pub info: Rect,
    pub files: Rect,
    pub branches: Rect,
    pub log: Rect,
    /// The Stash panel under the Log.
    pub stash: Rect,
    pub main: Rect,
    /// The command log under the main pane; empty while it is hidden.
    pub commands: Rect,
    pub status: Rect,
}

/// The rows of the command log, borders included: seven lines of text, enough for the
/// startup lines.
const COMMANDS_HEIGHT: u16 = 9;

/// Splits the screen `area` into the panels, the main pane, the command log when
/// `show_commands`, and the status line.
pub fn layout(area: Rect, show_commands: bool) -> Areas {
    let [body, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(35), Constraint::Percentage(65)]).areas(body);
    let (main, commands) = if show_commands {
        let [main, commands] =
            Layout::vertical([Constraint::Min(3), Constraint::Length(COMMANDS_HEIGHT)])
                .areas(right);
        (main, commands)
    } else {
        (right, Rect::default())
    };
    let [info, files, branches, log, stash] = Layout::vertical([
        Constraint::Length(4),
        Constraint::Fill(2),
        Constraint::Fill(1),
        Constraint::Fill(2),
        Constraint::Length(5),
    ])
    .areas(left);
    Areas {
        info,
        files,
        branches,
        log,
        stash,
        main,
        commands,
        status,
    }
}

pub fn draw(frame: &mut Frame, app: &App) {
    let areas = layout(frame.area(), app.show_commands);
    draw_info(frame, app, areas.info);
    draw_files(frame, app, areas.files);
    draw_branches(frame, app, areas.branches);
    draw_log(frame, app, areas.log);
    draw_stash(frame, app, areas.stash);
    draw_main(frame, app, areas.main);
    if app.show_commands {
        draw_commands(frame, app, areas.commands);
    }
    draw_status(frame, app, areas.status);
    if let Some(popup) = &app.popup {
        draw_popup(frame, app, popup);
    }
}

fn draw_popup(frame: &mut Frame, app: &App, popup: &Popup) {
    let area = frame.area();
    let width = area.width.saturating_sub(4).min(72);
    let height = area.height.saturating_sub(2).min(12);
    let [area] = Layout::horizontal([Constraint::Length(width)])
        .flex(ratatui::layout::Flex::Center)
        .areas(area);
    let [area] = Layout::vertical([Constraint::Length(height)])
        .flex(ratatui::layout::Flex::Center)
        .areas(area);
    frame.render_widget(Clear, area);
    match popup {
        Popup::Help => draw_help(frame, app),
        Popup::Resolve { path } => {
            let lines = vec![
                Line::from(format!("Conflict in {path}")),
                Line::raw(""),
                Line::from("m  keep mine (mine-full)"),
                Line::from("t  take theirs (theirs-full)"),
                Line::from("r  mark as resolved, as edited (working)"),
                Line::from("e  edit the file"),
                Line::from("l  svn's resolver: l starts the merge tool, then r"),
                Line::raw(""),
                Line::from("Esc  cancel"),
            ];
            let block = Block::bordered()
                .title(" Resolve ")
                .border_style(Style::new().fg(app.theme.confirm_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Switch {
            entries,
            selected,
            path,
        } => {
            let typing = !path.is_empty();
            let mut lines = vec![
                Line::from(format!("Path: {path}▏")),
                Line::styled(
                    "Tab: check out a URL into a new working copy (folder, depth)",
                    Style::new().fg(app.theme.dim),
                ),
                Line::raw(""),
            ];
            // The rows left under the path lines; the entries scroll with the selection.
            let rows = inner_rows(area).saturating_sub(3);
            if entries.is_empty() {
                lines.push(Line::styled(
                    "No recent working copies.",
                    Style::new().fg(app.theme.dim),
                ));
            }
            lines.extend(
                entries
                    .iter()
                    .enumerate()
                    .skip(list_offset(*selected, rows))
                    .take(usize::from(rows))
                    .map(|(i, entry)| {
                        let text = format!("  {}", entry.display());
                        if i == *selected && !typing {
                            Line::styled(text, selection_style(app))
                        } else {
                            Line::raw(text)
                        }
                    }),
            );
            let block = Block::bordered()
                .title(" Switch working copy ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Checkout {
            url,
            target,
            field,
            export,
            depth,
        } => {
            let cursor = |on: CheckoutField| if *field == on { "▏" } else { "" };
            let depths: Vec<String> = crate::svn::Depth::ALL
                .iter()
                .map(|d| {
                    if d == depth {
                        format!("[{}]", d.name())
                    } else {
                        d.name().to_string()
                    }
                })
                .collect();
            let kind = if *export {
                "checkout  [export]: only the files"
            } else {
                "[checkout]  export: only the files"
            };
            let lines = vec![
                Line::from(format!("URL:   {url}{}", cursor(CheckoutField::Url))),
                Line::from(format!("Into:  {target}{}", cursor(CheckoutField::Target))),
                Line::from(format!("As:    {kind}{}", cursor(CheckoutField::Kind))),
                Line::from(format!(
                    "Depth: {}{}",
                    depths.join("  "),
                    cursor(CheckoutField::Depth)
                )),
            ];
            let block = Block::bordered()
                .title(" Check out or export ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Depth {
            path,
            current,
            depth,
        } => {
            let mut lines = vec![
                Line::from(format!("{path} is checked out at {}.", current.name())),
                Line::raw(""),
            ];
            lines.extend(crate::svn::Depth::ALL.iter().map(|d| {
                let text = format!("  {}", d.name());
                if d == depth {
                    Line::styled(text, selection_style(app))
                } else {
                    Line::raw(text)
                }
            }));
            let block = Block::bordered()
                .title(" Depth ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Import {
            into,
            path,
            message,
            on_message,
        } => {
            let cursor = |on: bool| if *on_message == on { "▏" } else { "" };
            let lines = vec![
                Line::from(format!("Folder:  {path}{}", cursor(false))),
                Line::from(format!("Message: {message}{}", cursor(true))),
                Line::raw(""),
                Line::from(format!("To:      {}", crate::app::import_url(into, path))),
            ];
            let block = Block::bordered()
                .title(" Import a local folder ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Properties {
            target,
            local,
            props,
            selected,
            new_name,
        } => {
            let mut lines: Vec<Line> = Vec::new();
            if props.is_empty() {
                lines.push(Line::styled(
                    "No properties.",
                    Style::new().fg(app.theme.dim),
                ));
            }
            // A few rows of names; the rest of the popup shows the selected value in full.
            let rows = inner_rows(area).saturating_sub(2).min(4);
            lines.extend(
                props
                    .iter()
                    .enumerate()
                    .skip(list_offset(*selected, rows))
                    .take(usize::from(rows))
                    .map(|(i, p)| {
                        let mut values = p.value.lines();
                        let first = values.next().unwrap_or_default();
                        let more = if values.next().is_some() { " …" } else { "" };
                        let text = format!("{} = {first}{more}", p.name);
                        if i == *selected && new_name.is_none() {
                            Line::styled(text, selection_style(app))
                        } else {
                            Line::raw(text)
                        }
                    }),
            );
            if let Some(name) = new_name {
                lines.push(Line::raw(""));
                lines.push(Line::from(format!("New property: {name}▏")));
            } else if let Some(property) = props.get(*selected) {
                lines.push(Line::raw(""));
                lines.push(Line::styled(
                    format!("{}:", property.name),
                    Style::new().fg(app.theme.dim),
                ));
                lines.extend(property.value.lines().map(|l| Line::raw(l.to_string())));
            }
            let title = if *local {
                format!(" Properties of {target} ")
            } else {
                format!(" Properties of {target}, read-only ")
            };
            let block = Block::bordered()
                .title(title)
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Ignore { folder, pattern } => {
            let lines = vec![
                Line::from(format!("Add to the svn:ignore of {folder}:")),
                Line::raw(""),
                Line::from(format!("{pattern}▏")),
            ];
            let block = Block::bordered()
                .title(" Ignore ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Lock { paths, comment } => {
            let what = match paths.as_slice() {
                [one] => one.clone(),
                many => format!("{} files", many.len()),
            };
            let lines = vec![
                Line::from(format!("Lock {what} in the repository.")),
                Line::raw(""),
                Line::from(format!("Comment: {comment}▏")),
            ];
            let block = Block::bordered()
                .title(" Lock ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Stash { name } => {
            let lines = vec![
                Line::from(
                    "The marked files' changes, or all local changes, are saved and reverted.",
                ),
                Line::raw(""),
                Line::from(format!("Name: {name}▏")),
            ];
            let block = Block::bordered()
                .title(" Stash ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(block),
                area,
            );
        }
        Popup::Patch { write, path } => {
            let (title, what) = if *write {
                (
                    " Write a patch ",
                    "The marked files' changes, or all local changes, go to:",
                )
            } else {
                (" Apply a patch ", "The patch file to apply:")
            };
            let lines = vec![
                Line::from(what),
                Line::raw(""),
                Line::from(format!("{path}▏")),
            ];
            let block = Block::bordered()
                .title(title)
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Rename { from, to } => {
            let lines = vec![
                Line::from(format!("From: {from}")),
                Line::raw(""),
                Line::from(format!("To:   {to}▏")),
            ];
            let block = Block::bordered()
                .title(" Rename or move ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Reword { revision, message } => {
            let mut text = message.clone();
            text.push('▏');
            let block = Block::bordered()
                .title(format!(" Log message of r{revision} "))
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(
                Paragraph::new(text).wrap(Wrap { trim: false }).block(block),
                area,
            );
        }
        Popup::NewCopy {
            tab,
            name,
            message,
            field,
            selected,
            from_selected,
        } => {
            let cursor = |on: CopyField| if *field == on { "▏" } else { "" };
            let source = match (selected, from_selected) {
                (Some(revision), false) => format!("[HEAD]  r{revision}"),
                (Some(revision), true) => format!("HEAD  [r{revision}]"),
                (None, _) => "HEAD".to_string(),
            };
            let from = app
                .info
                .as_ref()
                .map(|i| i.relative_url.as_str())
                .unwrap_or_default();
            let lines = vec![
                Line::from(format!("Name:     {name}{}", cursor(CopyField::Name))),
                Line::from(format!("Message:  {message}{}", cursor(CopyField::Message))),
                Line::from(format!(
                    "From:     {from} at {source}{}",
                    cursor(CopyField::Source)
                )),
            ];
            let title = match tab {
                BranchTab::Branches => " New branch: the working copy switches to it ",
                BranchTab::Tags => " New tag ",
            };
            let block = Block::bordered()
                .title(title)
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::DeleteBranch { name, message, .. } => {
            let lines = vec![
                Line::from(format!("Delete branches/{name} on the server.")),
                Line::raw(""),
                Line::from(format!("Log message: {message}▏")),
            ];
            let block = Block::bordered()
                .title(" Delete branch ")
                .border_style(Style::new().fg(app.theme.danger_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Relocate { from, to } => {
            let lines = vec![
                Line::from(format!("From: {from}")),
                Line::raw(""),
                Line::from(format!("To:   {to}▏")),
            ];
            let block = Block::bordered()
                .title(" Relocate: the repository root moved ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Confirm { question, .. } => {
            let lines = vec![
                Line::from(question.clone()),
                Line::raw(""),
                Line::from("y: yes   any other key: cancel"),
            ];
            let block = Block::bordered()
                .title(" Confirm ")
                .border_style(Style::new().fg(app.theme.confirm_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::ConfirmRevert { paths } => {
            let mut lines = vec![
                Line::from("Throw away the local changes of:"),
                Line::raw(""),
            ];
            lines.extend(paths.iter().map(|p| Line::raw(format!("  {p}"))));
            lines.push(Line::raw(""));
            lines.push(Line::from("y: revert   any other key: cancel"));
            let block = Block::bordered()
                .title(" Revert ")
                .border_style(Style::new().fg(app.theme.danger_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Changelist {
            names,
            selected,
            name,
        } => {
            let typing = !name.is_empty();
            let mut lines = vec![
                Line::from(format!("New changelist: {name}▏")),
                Line::raw(""),
            ];
            let rows = inner_rows(area).saturating_sub(2);
            if names.is_empty() {
                lines.push(Line::styled(
                    "No changelists yet: type a name.",
                    Style::new().fg(app.theme.dim),
                ));
            }
            lines.extend(
                names
                    .iter()
                    .enumerate()
                    .skip(list_offset(*selected, rows))
                    .take(usize::from(rows))
                    .map(|(i, n)| {
                        let text = format!("  {n}");
                        if i == *selected && !typing {
                            Line::styled(text, selection_style(app))
                        } else {
                            Line::raw(text)
                        }
                    }),
            );
            let block = Block::bordered()
                .title(" Changelist ")
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(Paragraph::new(lines).block(block), area);
        }
        Popup::Commit {
            message,
            changelist,
        } => {
            let scope = if let Some(name) = changelist {
                format!(" Commit changelist {name} ")
            } else if app.marks.is_empty() {
                " Commit all changes ".to_string()
            } else {
                format!(" Commit {} marked file(s) ", app.marks.len())
            };
            let mut text = message.clone();
            text.push('▏');
            let block = Block::bordered()
                .title(scope)
                .border_style(Style::new().fg(app.theme.popup_border));
            frame.render_widget(
                Paragraph::new(text).wrap(Wrap { trim: false }).block(block),
                area,
            );
        }
    }
}

fn panel_block(app: &App, panel: Panel) -> Block<'static> {
    let number: u8 = match panel {
        Panel::Info => 1,
        Panel::Files => 2,
        Panel::Branches => 3,
        Panel::Log => 4,
        Panel::Stash => 5,
        Panel::Commands => 6,
    };
    let filter = match panel {
        Panel::Files => app.files_filter.as_str(),
        Panel::Log => app.log_filter.as_str(),
        Panel::Info | Panel::Branches | Panel::Stash | Panel::Commands => "",
    };
    let typing = app.filtering && app.focus == panel;
    let search = app.log_search.as_ref().filter(|_| panel == Panel::Log);
    let mut name = match (panel, &app.all_files) {
        (Panel::Files, true) => "Files (all)".to_string(),
        _ => panel.title().to_string(),
    };
    if panel == Panel::Log {
        if let Some(target) = &app.log_target {
            name.push_str(&format!(" of {}", target.label));
        }
        if let Some(open) = &app.log_paths {
            name.push_str(&format!(" r{}", open.revision));
        }
        if let Some(base) = app.diff_base {
            name.push_str(&format!(" compared to r{base}"));
        }
    }
    let title = match (filter.is_empty(), typing) {
        _ if search.is_some() && !typing => format!(" [{number}] {name} search: {filter} "),
        (_, true) => format!(" [{number}] {name} /{filter}▏ "),
        (false, false) => format!(" [{number}] {name} /{filter} "),
        (true, false) => format!(" [{number}] {name} "),
    };
    let block = if panel == Panel::Branches && app.browsing {
        let path = format!(" /{} ", app.browse.path);
        Block::bordered()
            .title(branch_tabs(number, app))
            .title_bottom(path)
    } else if panel == Panel::Branches {
        Block::bordered().title(branch_tabs(number, app))
    } else {
        Block::bordered().title(title)
    };
    if app.focus == panel && !app.main_focused {
        block.border_style(focused_style(app))
    } else {
        block
    }
}

/// The title of the Branches panel: its three tabs, the shown one highlighted, and the
/// browser's revision when it is not HEAD.
fn branch_tabs(number: u8, app: &App) -> Line<'static> {
    let tab = |shown: bool, name: String| {
        if shown {
            Span::styled(
                name,
                Style::new()
                    .fg(app.theme.active_border)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(name)
        }
    };
    let browse = match app.browse.revision {
        Some(revision) => format!("Browse @{revision}"),
        None => "Browse".to_string(),
    };
    let on = |t: BranchTab| !app.browsing && app.branch_tab == t;
    Line::from(vec![
        Span::raw(format!(" [{number}] ")),
        tab(on(BranchTab::Branches), "Branches".into()),
        Span::raw(" - "),
        tab(on(BranchTab::Tags), "Tags".into()),
        Span::raw(" - "),
        tab(app.browsing, browse),
        Span::raw(" "),
    ])
}

fn focused_style(app: &App) -> Style {
    Style::new()
        .fg(app.theme.active_border)
        .add_modifier(Modifier::BOLD)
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

fn selection_style(app: &App) -> Style {
    Style::new()
        .bg(app.theme.selected_row)
        .add_modifier(Modifier::BOLD)
}

fn item_color(theme: &Theme, item: &Item) -> Color {
    match item {
        Item::Modified | Item::Replaced => theme.status_modified,
        Item::Added => theme.status_added,
        Item::Deleted
        | Item::Missing
        | Item::Conflicted
        | Item::TreeConflict
        | Item::Obstructed => theme.status_deleted,
        Item::External => theme.status_external,
        Item::Unversioned | Item::Other(_) => theme.status_unversioned,
        Item::Normal => Color::Reset,
    }
}

fn draw_files(frame: &mut Frame, app: &App, area: Rect) {
    let visible = app.file_rows();
    let items: Vec<ListItem> = visible
        .iter()
        .filter_map(|row| match row {
            FileRow::File(i) => app.files.get(*i).map(Ok),
            FileRow::Changelist(name) => Some(Err(name)),
        })
        .map(|row| {
            let file = match row {
                Ok(file) => file,
                Err(name) => {
                    return ListItem::new(Line::styled(
                        format!("▸ {name}"),
                        Style::new()
                            .fg(app.theme.changelist)
                            .add_modifier(Modifier::BOLD),
                    ));
                }
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", file.item.letter()),
                    Style::new().fg(item_color(&app.theme, &file.item)),
                ),
                Span::styled(
                    if app.marks.contains(&file.path) {
                        "● "
                    } else {
                        "  "
                    },
                    Style::new().fg(app.theme.mark),
                ),
                Span::raw(file.path.clone()),
                if file.lock.is_some() {
                    Span::styled(" [locked]", Style::new().fg(app.theme.locked))
                } else if file.needs_lock {
                    Span::styled(" [needs lock]", Style::new().fg(app.theme.dim))
                } else {
                    Span::raw("")
                },
            ]))
        })
        .collect();
    let selected = (!visible.is_empty()).then_some(app.file_selected);
    // The same offset the mouse counts rows from.
    let mut state = ListState::default()
        .with_offset(list_offset(app.file_selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Files))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

/// The browser's folder: folders in blue with a trailing `/`, then why it is empty.
fn draw_browse(frame: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = match &app.browse.entries {
        Err(e) => vec![ListItem::new(Line::styled(
            e.lines().next().unwrap_or_default().to_string(),
            Style::new().fg(app.theme.dim),
        ))],
        Ok(entries) => entries
            .iter()
            .map(|e| {
                if e.folder {
                    ListItem::new(Line::styled(
                        format!("{}/", e.name),
                        Style::new().fg(app.theme.folder),
                    ))
                } else {
                    ListItem::new(e.name.clone())
                }
            })
            .collect(),
    };
    let shown = app.browse.shown();
    let selected = (!shown.is_empty()).then_some(app.browse.selected);
    let mut state = ListState::default()
        .with_offset(list_offset(app.browse.selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Branches))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

/// The branches or tags of the project, or why there are none.
/// Every action and its key in effect, in columns over most of the screen.
fn draw_help(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let [area] = Layout::horizontal([Constraint::Length(area.width.saturating_sub(4))])
        .flex(ratatui::layout::Flex::Center)
        .areas(area);
    let [area] = Layout::vertical([Constraint::Length(area.height.saturating_sub(2))])
        .flex(ratatui::layout::Flex::Center)
        .areas(area);
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .title(" Keys (config.toml [keys]) ")
        .border_style(Style::new().fg(app.theme.popup_border));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let bindings = app.keymap.bindings();
    let rows = usize::from(inner.height.max(1));
    let columns = bindings.len().div_ceil(rows).max(1);
    let width = u32::try_from(columns).unwrap_or(1);
    let constraints = vec![Constraint::Ratio(1, width); columns];
    let areas = Layout::horizontal(constraints).split(inner);
    for (chunk, column) in bindings.chunks(rows).zip(areas.iter()) {
        let lines: Vec<Line> = chunk
            .iter()
            .map(|(name, key)| {
                Line::from(vec![
                    Span::styled(format!("{key:>9} "), Style::new().fg(app.theme.hints)),
                    Span::raw(*name),
                ])
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), *column);
    }
}

fn draw_stash(frame: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = if app.stashes.is_empty() {
        vec![ListItem::new(Line::styled(
            "No stash. s in Files stashes the local changes.",
            Style::new().fg(app.theme.dim),
        ))]
    } else {
        app.stashes
            .iter()
            .map(|shelf| ListItem::new(shelf.name.clone()))
            .collect()
    };
    let selected = (!app.stashes.is_empty()).then_some(app.stash_selected);
    let mut state = ListState::default()
        .with_offset(list_offset(app.stash_selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Stash))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_branches(frame: &mut Frame, app: &App, area: Rect) {
    if app.browsing {
        return draw_browse(frame, app, area);
    }
    let note = |text: String| {
        vec![ListItem::new(Line::styled(
            text,
            Style::new().fg(app.theme.dim),
        ))]
    };
    let names = app.branch_names();
    let items: Vec<ListItem> = match (&app.branch_root, app.branch_lists.of(app.branch_tab)) {
        (None, _) if app.info.is_some() => note("No trunk/branches/tags layout.".to_string()),
        (None, _) => Vec::new(),
        _ if app.branches_loading() => note("loading…".to_string()),
        (_, Err(e)) => note(e.lines().next().unwrap_or_default().to_string()),
        (_, Ok(_)) => names.iter().map(|n| ListItem::new(n.clone())).collect(),
    };
    let selected = (!names.is_empty()).then_some(app.branch_selected);
    let mut state = ListState::default()
        .with_offset(list_offset(app.branch_selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Branches))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

/// Colours one line of a unified diff.
fn diff_line(theme: &Theme, line: &str) -> Line<'static> {
    let color = if line.starts_with("+++") || line.starts_with("---") {
        Some(theme.diff_header)
    } else if line.starts_with('+') {
        Some(theme.diff_added)
    } else if line.starts_with('-') {
        Some(theme.diff_removed)
    } else if line.starts_with("@@") {
        Some(theme.diff_hunk)
    } else {
        None
    };
    match color {
        Some(color) => Line::styled(line.to_string(), Style::new().fg(color)),
        None => Line::raw(line.to_string()),
    }
}

/// The changed paths of the revision opened in the Log, with their action letter.
fn draw_paths(frame: &mut Frame, app: &App, area: Rect, open: &RevisionPaths) {
    let items: Vec<ListItem> = open
        .paths
        .iter()
        .map(|p| {
            let color = match p.action.as_str() {
                "A" => app.theme.status_added,
                "D" => app.theme.status_deleted,
                _ => app.theme.status_modified,
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("{} ", p.action), Style::new().fg(color)),
                Span::raw(p.path.clone()),
            ]))
        })
        .collect();
    let selected = (!open.paths.is_empty()).then_some(open.selected);
    let mut state = ListState::default()
        .with_offset(list_offset(open.selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Log))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_log(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(open) = &app.log_paths {
        return draw_paths(frame, app, area, open);
    }
    let visible = app.visible_log();
    // A branch's log marks what can still be merged, and what is marked to merge.
    let merging = app
        .log_target
        .as_ref()
        .is_some_and(|t| t.merge_source.is_some());
    let mut items: Vec<ListItem> = visible
        .iter()
        .filter_map(|&i| app.log.get(i))
        .map(|entry| {
            let date = entry.date.get(..10).unwrap_or(&entry.date);
            let subject = entry.message.lines().next().unwrap_or_default();
            let mark = match (merging, entry.revision) {
                (false, _) => Span::raw(""),
                (true, r) if app.log_marks.contains(&r) => {
                    Span::styled("● ", Style::new().fg(app.theme.mark))
                }
                (true, r) if app.eligible.contains(&r) => {
                    Span::styled("+ ", Style::new().fg(app.theme.eligible))
                }
                (true, _) => Span::raw("  "),
            };
            ListItem::new(Line::from(vec![
                mark,
                Span::styled(
                    format!("r{} ", entry.revision),
                    Style::new().fg(app.theme.revision),
                ),
                Span::styled(
                    format!("{} ", entry.author),
                    Style::new().fg(app.theme.author),
                ),
                Span::styled(format!("{date} "), Style::new().fg(app.theme.dim)),
                Span::raw(subject.to_string()),
            ]))
        })
        .collect();
    if app.log_is_loading() {
        items.push(ListItem::new(Line::styled(
            "loading…",
            Style::new().fg(app.theme.dim),
        )));
    }
    let selected = (!visible.is_empty()).then_some(app.log_selected);
    let mut state = ListState::default()
        .with_offset(list_offset(app.log_selected, inner_rows(area)))
        .with_selected(selected);
    let list = List::new(items)
        .block(panel_block(app, Panel::Log))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
}

/// The command log: svn commands, their errors in red, and the startup lines. Unfocused,
/// it keeps its newest line in view.
fn draw_commands(frame: &mut Frame, app: &App, area: Rect) {
    let lines = app.command_lines();
    let items: Vec<ListItem> = lines
        .iter()
        .map(|line| {
            if line.starts_with("  !") {
                ListItem::new(Line::styled(line.clone(), Style::new().fg(app.theme.error)))
            } else {
                ListItem::new(Line::raw(line.clone()))
            }
        })
        .collect();
    let focused = app.focus == Panel::Commands && !app.main_focused;
    let mut state = ListState::default()
        .with_offset(list_offset(app.command_selected, inner_rows(area)))
        .with_selected((focused && !lines.is_empty()).then_some(app.command_selected));
    let list = List::new(items)
        .block(panel_block(app, Panel::Commands))
        .highlight_style(selection_style(app));
    frame.render_stateful_widget(list, area, &mut state);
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
        (Panel::Files, _) => app.main.iter().map(|l| diff_line(&app.theme, l)).collect(),
        (Panel::Log, _) if app.log_paths.is_some() || app.diff_base.is_some() => {
            app.main.iter().map(|l| diff_line(&app.theme, l)).collect()
        }
        _ => app.main.iter().map(|l| Line::raw(l.clone())).collect(),
    };
    let block = if app.main_focused {
        Block::bordered().border_style(focused_style(app))
    } else {
        Block::bordered()
    };
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((app.main_scroll, 0))
            .block(block),
        area,
    );
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let line = match &app.message {
        Some(message) => Line::from(Span::styled(
            message.clone(),
            Style::new().fg(app.theme.error),
        )),
        None => Line::from(Span::styled(
            app.key_hints(),
            Style::new().fg(app.theme.hints),
        )),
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
            uuid: "1280617a-0d77-4d1c-9834-544e47f3f0e5".into(),
            revision: 7,
        });
        app.focus = Panel::Info;
        let screen = render(&app);
        assert!(screen.contains("[1] Working copy"));
        assert!(screen.contains("[2] Files"));
        assert!(screen.contains("[4] Log"));
        assert!(screen.contains("^/trunk"));
        assert!(screen.contains("URL:        file:///r/trunk"));
        assert!(screen.contains("C: cleanup"));
    }

    #[test]
    fn files_show_their_status_letter_and_the_diff() {
        let mut app = app();
        app.files = vec![crate::svn::FileStatus::new("src/a.txt", Item::Modified)];
        app.main = vec!["@@ -1 +1 @@".into(), "-old".into(), "+new".into()];
        let screen = render(&app);
        assert!(screen.contains("M   src/a.txt"));
        assert!(screen.contains("+new"));
    }

    #[test]
    fn marked_files_carry_a_dot_and_the_popup_counts_them() {
        let mut app = app();
        app.files = vec![crate::svn::FileStatus::new("a.txt", Item::Added)];
        app.marks.insert("a.txt".into());
        app.popup = Some(Popup::Commit {
            message: "Add a".into(),
            changelist: None,
        });
        let screen = render(&app);
        assert!(screen.contains("A ● a.txt"));
        assert!(screen.contains("Commit 1 marked file(s)"));
        assert!(screen.contains("Add a▏"));
    }

    #[test]
    fn diff_lines_are_coloured() {
        assert_eq!(
            diff_line(&Theme::default(), "+x").style.fg,
            Some(Color::Green)
        );
        assert_eq!(
            diff_line(&Theme::default(), "-x").style.fg,
            Some(Color::Red)
        );
        assert_eq!(
            diff_line(&Theme::default(), "@@ -1 +1 @@").style.fg,
            Some(Color::Cyan)
        );
        assert_eq!(
            diff_line(&Theme::default(), "+++ a.txt").style.fg,
            Some(Color::White)
        );
        assert_eq!(diff_line(&Theme::default(), " x").style.fg, None);
    }

    #[test]
    fn the_focused_main_pane_has_the_green_border() {
        let mut app = app();
        let border = |app: &App, x, y| {
            let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
            terminal.draw(|frame| draw(frame, app)).unwrap();
            terminal.backend().buffer()[(x, y)].fg
        };
        assert_eq!(border(&app, 35, 0), Color::Reset);
        assert_eq!(border(&app, 0, 5), Color::Green);
        app.main_focused = true;
        assert_eq!(border(&app, 35, 0), Color::Green);
        assert_eq!(border(&app, 0, 5), Color::Reset);
        assert!(render(&app).contains("Esc/h: back to the panel"));
    }

    #[test]
    fn the_layout_splits_left_column_and_main_pane() {
        let areas = layout(Rect::new(0, 0, 100, 30), true);
        assert_eq!(areas.info, Rect::new(0, 0, 35, 4));
        assert_eq!(areas.files, Rect::new(0, 4, 35, 8));
        assert_eq!(areas.branches, Rect::new(0, 12, 35, 4));
        assert_eq!(areas.log, Rect::new(0, 16, 35, 8));
        assert_eq!(areas.stash, Rect::new(0, 24, 35, 5));
        assert_eq!(areas.main, Rect::new(35, 0, 65, 20));
        assert_eq!(areas.commands, Rect::new(35, 20, 65, 9));
        assert_eq!(areas.status, Rect::new(0, 29, 100, 1));
        let hidden = layout(Rect::new(0, 0, 100, 30), false);
        assert_eq!(hidden.main, Rect::new(35, 0, 65, 29));
        assert_eq!(hidden.commands, Rect::default());
    }

    #[test]
    fn the_command_log_shows_commands_errors_and_the_startup_lines() {
        let mut app = app();
        app.welcome();
        let screen = render(&app);
        assert!(screen.contains("[6] Command log"));
        assert!(screen.contains(&format!("lazysvn {}", env!("CARGO_PKG_VERSION"))));
        assert!(screen.contains("Inspired by Jesse Duffield's lazygit"));
        assert!(screen.contains("State folder: none"));
        // The startup lines push svn's error out of view; a new one shows.
        app.svn.journal().push("  ! svn: E000: failed");
        app.follow_journal();
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let error_row = (21..28)
            .find(|&y| buffer[(36, y)].symbol() == " " && buffer[(38, y)].symbol() == "!")
            .unwrap();
        assert_eq!(buffer[(38, error_row)].fg, Color::Red);
        app.show_commands = false;
        assert!(!render(&app).contains("[5] Command log"));
    }

    #[test]
    fn the_filter_shows_in_the_title_and_hides_rows() {
        let mut app = app();
        app.files = ["a.txt", "b.txt"]
            .iter()
            .map(|p| crate::svn::FileStatus::new(p.to_string(), Item::Modified))
            .collect();
        app.files_filter = "b".into();
        let screen = render(&app);
        assert!(screen.contains("[2] Files /b "));
        assert!(screen.contains("b.txt"));
        assert!(!screen.contains("a.txt"));
        app.filtering = true;
        let screen = render(&app);
        assert!(screen.contains("[2] Files /b▏"));
        assert!(screen.contains("Enter: keep the filter  Esc: clear"));
    }

    #[test]
    fn a_server_search_shows_in_the_log_title() {
        let mut app = app();
        app.log_filter = "needle".into();
        app.log_search = Some("needle".into());
        assert!(render(&app).contains("[4] Log search: needle "));
        app.focus = Panel::Log;
        app.filtering = true;
        assert!(render(&app).contains("Enter: search the server"));
    }

    #[test]
    fn every_file_shows_in_the_title_without_a_letter() {
        let mut app = app();
        app.all_files = true;
        app.files = vec![crate::svn::FileStatus::new("same.txt", Item::Normal)];
        let screen = render(&app);
        assert!(screen.contains("[2] Files (all)"));
        assert!(screen.contains("│    same.txt"));
    }

    #[test]
    fn the_switch_popup_keeps_the_path_line_and_the_selection_in_view() {
        let mut app = app();
        app.popup = Some(Popup::Switch {
            entries: (0..20).map(|i| format!("/wc{i:02}").into()).collect(),
            selected: 15,
            path: String::new(),
        });
        let screen = render(&app);
        assert!(screen.contains("Switch working copy"));
        assert!(screen.contains("Path: ▏"));
        assert!(screen.contains("/wc15"));
        assert!(!screen.contains("/wc07"));
        app.popup = Some(Popup::Switch {
            entries: Vec::new(),
            selected: 0,
            path: "/x".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("No recent working copies."));
        assert!(screen.contains("Path: /x▏"));
    }

    #[test]
    fn the_stash_panel_lists_the_stashes_or_says_how_to_make_one() {
        let mut app = app();
        assert!(render(&app).contains("[5] Stash"));
        assert!(render(&app).contains("No stash."));
        app.stashes = vec![crate::stash::Shelf {
            file: "/s/1.patch".into(),
            name: "half done".into(),
        }];
        assert!(render(&app).contains("half done"));
        app.popup = Some(Popup::Stash { name: "wip".into() });
        assert!(render(&app).contains("Name: wip▏"));
    }

    #[test]
    fn a_changelist_is_a_header_over_its_files() {
        let mut app = app();
        let mut a = crate::svn::FileStatus::new("a.txt", Item::Modified);
        a.changelist = Some("feat".into());
        app.files = vec![a];
        let screen = render(&app);
        assert!(screen.contains("▸ feat"));
        assert!(screen.contains("M   a.txt"));
        app.popup = Some(Popup::Changelist {
            names: vec!["feat".into()],
            selected: 0,
            name: "new".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("New changelist: new▏"));
        assert!(screen.contains("  feat"));
        app.popup = Some(Popup::Commit {
            message: String::new(),
            changelist: Some("feat".into()),
        });
        assert!(render(&app).contains("Commit changelist feat"));
    }

    #[test]
    fn locked_files_and_files_that_need_a_lock_are_marked() {
        let mut app = app();
        let mut a = crate::svn::FileStatus::new("a.txt", Item::Normal);
        a.lock = Some(crate::svn::Lock {
            owner: "me".into(),
            comment: String::new(),
        });
        let mut b = crate::svn::FileStatus::new("b.txt", Item::Normal);
        b.needs_lock = true;
        app.files = vec![a, b];
        let screen = render(&app);
        assert!(screen.contains("a.txt [locked]"));
        assert!(screen.contains("b.txt [needs lock]"));
        app.popup = Some(Popup::Lock {
            paths: vec!["a.txt".into(), "b.txt".into()],
            comment: "mine".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Lock 2 files in the repository."));
        assert!(screen.contains("Comment: mine▏"));
    }

    #[test]
    fn the_help_lists_every_action_with_its_key() {
        let mut app = app();
        let keys = [("commit".to_string(), "ctrl-k".to_string())].into();
        app.keymap = crate::keys::Keymap::from_table(&keys).0;
        app.popup = Some(Popup::Help);
        let screen = render(&app);
        assert!(screen.contains("Ctrl-k commit"));
        assert!(screen.contains("q quit"));
        assert!(screen.contains("o checkout"));
    }

    #[test]
    fn the_theme_colours_the_focused_border_and_the_diff() {
        let mut app = app();
        app.theme.active_border = Color::Rgb(1, 2, 3);
        app.theme.diff_added = Color::Magenta;
        app.main = vec!["+new".into()];
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        // The Files panel is focused; its border starts on row 4.
        assert_eq!(buffer[(0, 4)].fg, Color::Rgb(1, 2, 3));
        assert_eq!(buffer[(36, 1)].fg, Color::Magenta);
    }

    #[test]
    fn the_depth_popup_names_the_current_depth_and_selects_the_new_one() {
        let mut app = app();
        app.popup = Some(Popup::Depth {
            path: "docs".into(),
            current: crate::svn::Depth::Infinity,
            depth: crate::svn::Depth::Files,
        });
        let screen = render(&app);
        assert!(screen.contains("docs is checked out at infinity."));
        assert!(screen.contains("  immediates"));
    }

    #[test]
    fn the_patch_popups_say_whether_they_write_or_apply() {
        let mut app = app();
        app.popup = Some(Popup::Patch {
            write: true,
            path: "/tmp/wc.patch".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Write a patch"));
        assert!(screen.contains("/tmp/wc.patch▏"));
        app.popup = Some(Popup::Patch {
            write: false,
            path: "fix.patch".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Apply a patch"));
        assert!(screen.contains("fix.patch▏"));
    }

    #[test]
    fn the_rename_and_ignore_popups_show_what_is_typed() {
        let mut app = app();
        app.popup = Some(Popup::Rename {
            from: "a.txt".into(),
            to: "b.txt".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Rename or move"));
        assert!(screen.contains("From: a.txt"));
        assert!(screen.contains("To:   b.txt▏"));
        app.popup = Some(Popup::Ignore {
            folder: "build".into(),
            pattern: "*.log".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Add to the svn:ignore of build:"));
        assert!(screen.contains("*.log▏"));
        assert!(screen.contains("Enter: add to svn:ignore"));
    }

    #[test]
    fn an_open_revision_lists_its_paths_and_colours_the_diff() {
        let mut app = app();
        app.focus = Panel::Log;
        app.log_paths = Some(RevisionPaths {
            revision: 7,
            paths: vec![
                crate::svn::ChangedPath {
                    action: "A".into(),
                    path: "/trunk/new.txt".into(),
                },
                crate::svn::ChangedPath {
                    action: "D".into(),
                    path: "/trunk/old.txt".into(),
                },
            ],
            selected: 0,
        });
        app.main = vec!["+added".into()];
        let screen = render(&app);
        assert!(screen.contains("[4] Log r7"));
        assert!(screen.contains("A /trunk/new.txt"));
        assert!(screen.contains("D /trunk/old.txt"));
        assert!(screen.contains("t: undo  Esc: back"));
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert_eq!(terminal.backend().buffer()[(36, 1)].fg, Color::Green);
    }

    #[test]
    fn a_confirmation_shows_its_question() {
        let mut app = app();
        app.popup = Some(Popup::Confirm {
            question: "Update a.txt to r3?".into(),
            action: crate::app::Pending::UpdateTo {
                revision: 3,
                path: "a.txt".into(),
            },
        });
        let screen = render(&app);
        assert!(screen.contains("Update a.txt to r3?"));
        assert!(screen.contains("y: yes"));
    }

    #[test]
    fn the_reword_popup_names_the_revision() {
        let mut app = app();
        app.popup = Some(Popup::Reword {
            revision: 9,
            message: "Fix typo".into(),
        });
        let screen = render(&app);
        assert!(screen.contains("Log message of r9"));
        assert!(screen.contains("Fix typo▏"));
    }

    #[test]
    fn the_branches_panel_lists_the_shown_tab_or_says_why_it_is_empty() {
        let mut app = app();
        app.info = Some(crate::svn::Info {
            url: "file:///r/x".into(),
            relative_url: "^/x".into(),
            root: "file:///r".into(),
            uuid: String::new(),
            revision: 1,
        });
        assert!(render(&app).contains("No trunk/branches/tags layout."));
        app.branch_root = Some("file:///r".into());
        app.branch_lists = crate::app::BranchLists {
            branches: Ok(vec!["fix-login".into()]),
            tags: Err("svn: E170000: URL 'file:///r/tags' doesn't exist".into()),
        };
        let screen = render(&app);
        assert!(screen.contains("[3] Branches - Tags - Browse"));
        assert!(screen.contains("fix-login"));
        app.branch_tab = BranchTab::Tags;
        assert!(render(&app).contains("E170000"));
    }

    #[test]
    fn the_properties_popup_shows_the_selected_value_in_full() {
        let mut app = app();
        let property = |name: &str, value: &str| crate::svn::Property {
            name: name.into(),
            value: value.into(),
        };
        app.popup = Some(Popup::Properties {
            target: "file:///r/trunk@3".into(),
            local: false,
            props: vec![
                property("svn:externals", "^/lib ext\n^/tools tools\n"),
                property("owner", "me"),
            ],
            selected: 0,
            new_name: None,
        });
        let screen = render(&app);
        assert!(screen.contains("Properties of file:///r/trunk@3, read-only"));
        assert!(screen.contains("svn:externals = ^/lib ext …"));
        assert!(screen.contains("owner = me"));
        assert!(screen.contains("^/tools tools"));
        if let Some(Popup::Properties { new_name, .. }) = &mut app.popup {
            *new_name = Some("svn:eol".into());
        }
        assert!(render(&app).contains("New property: svn:eol"));
    }

    #[test]
    fn the_import_popup_names_the_folder_it_makes() {
        let mut app = app();
        app.popup = Some(Popup::Import {
            into: "file:///r/trunk".into(),
            path: "/home/me/project/".into(),
            message: "Import".into(),
            on_message: true,
        });
        let screen = render(&app);
        assert!(screen.contains("Import a local folder"));
        assert!(screen.contains("Folder:  /home/me/project/"));
        assert!(screen.contains("Message: Import▏"));
        assert!(screen.contains("To:      file:///r/trunk/project"));
    }

    #[test]
    fn the_checkout_popup_shows_its_three_lines() {
        let mut app = app();
        app.popup = Some(Popup::Checkout {
            url: "file:///r/trunk".into(),
            target: "/home/me/trunk".into(),
            field: CheckoutField::Kind,
            export: true,
            depth: crate::svn::Depth::Files,
        });
        let screen = render(&app);
        assert!(screen.contains("Check out or export"));
        assert!(screen.contains("URL:   file:///r/trunk"));
        assert!(screen.contains("Depth: empty  [files]  immediates  infinity"));
        assert!(screen.contains("Into:  /home/me/trunk"));
        assert!(screen.contains("checkout  [export]"));
    }

    #[test]
    fn the_browser_shows_its_folder_revision_and_path() {
        let mut app = app();
        app.browsing = true;
        app.browse.path = "trunk".into();
        app.browse.revision = Some(12);
        app.browse.entries = Ok(crate::browse::entries("src/\nREADME\n"));
        let screen = render(&app);
        assert!(screen.contains("Browse @12"));
        assert!(screen.contains("src/"));
        assert!(screen.contains("README"));
        assert!(screen.contains("/trunk"));
    }

    #[test]
    fn a_branch_log_marks_what_can_be_merged_and_what_is_marked() {
        let mut app = app();
        app.log_target = Some(crate::app::LogTarget {
            arg: "file:///r/branches/fix".into(),
            wc_path: None,
            label: "branches/fix".into(),
            merge_source: Some("file:///r/branches/fix".into()),
        });
        app.log = [7, 6, 5]
            .into_iter()
            .map(|revision| crate::svn::LogEntry {
                revision,
                author: "bob".into(),
                date: "2026-12-13".into(),
                message: format!("Fix {revision}"),
                paths: Vec::new(),
            })
            .collect();
        app.eligible = [7, 6].into();
        app.log_marks = [6].into();
        let screen = render(&app);
        assert!(screen.contains("+ r7 bob"));
        assert!(screen.contains("● r6 bob"));
        assert!(screen.contains("  r5 bob"));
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
