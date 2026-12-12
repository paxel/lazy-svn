//! lazysvn: a lazygit-style terminal UI for Subversion.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

use lazy_svn::app::{App, External, editor_command};
use lazy_svn::svn::Svn;
use lazy_svn::ui;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

fn main() -> ExitCode {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let mut app = App::new(Svn::new(dir));
    // Refuse to start outside a working copy, before the screen is taken over.
    if let Err(e) = app.svn.info() {
        eprintln!("lazysvn: {e}");
        return ExitCode::FAILURE;
    }
    app.reload();

    // ratatui::init installs a panic hook that restores the terminal first.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app);
    ratatui::restore();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lazysvn: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    while !app.quit {
        terminal.draw(|frame| ui::draw(frame, app))?;
        // Wake up now and then, so a log page read in the background shows up.
        while !event::poll(Duration::from_millis(100))? {
            if app.tick() {
                terminal.draw(|frame| ui::draw(frame, app))?;
            }
        }
        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            app.handle_key(key);
        }
        if let Some(external) = app.external.take() {
            ratatui::restore();
            let result = run_external(&external, app.svn.dir());
            *terminal = ratatui::init();
            app.reload();
            if let Err(e) = result {
                app.message = Some(e.to_string());
            }
        }
    }
    Ok(())
}

/// Runs a program on the plain terminal, while the UI is left.
fn run_external(external: &External, dir: &Path) -> io::Result<()> {
    match external {
        External::Edit { path } => {
            let editor = editor_command(std::env::var("EDITOR").ok(), std::env::var("VISUAL").ok());
            let (program, args) = editor.split_first().ok_or(io::ErrorKind::NotFound)?;
            Command::new(program).args(args).arg(path).status()?;
            Ok(())
        }
        External::Interactive { args } => {
            println!("svn needs a login: running `svn {}`", args.join(" "));
            let status = Command::new("svn").args(args).current_dir(dir).status()?;
            print!("\nsvn finished ({status}). Press Enter to return to lazysvn.");
            io::stdout().flush()?;
            io::stdin().read_line(&mut String::new())?;
            Ok(())
        }
    }
}
