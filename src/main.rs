//! lazysvn: a lazygit-style terminal UI for Subversion.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;

use clap::Parser;
use lazy_svn::app::{App, External, editor_command};
use lazy_svn::svn::Svn;
use lazy_svn::ui;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

/// A lazygit-style terminal UI for Subversion.
#[derive(Parser)]
#[command(name = "lazysvn", version, about)]
struct Cli {
    /// The Subversion working copy.
    #[arg(default_value = ".")]
    path: PathBuf,

    /// The svn binary to run.
    #[arg(long, value_name = "PATH", default_value = "svn")]
    svn: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut app = App::new(Svn::new(cli.path).with_program(cli.svn));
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
            let result = run_external(&external, &app.svn);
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
fn run_external(external: &External, svn: &Svn) -> io::Result<()> {
    match external {
        External::Edit { path } => {
            let editor = editor_command(std::env::var("EDITOR").ok(), std::env::var("VISUAL").ok());
            let (program, args) = editor.split_first().ok_or(io::ErrorKind::NotFound)?;
            Command::new(program).args(args).arg(path).status()?;
            Ok(())
        }
        External::Interactive { args } => {
            println!(
                "svn needs a login: running `{} {}`",
                svn.program().display(),
                args.join(" ")
            );
            let status = Command::new(svn.program())
                .args(args)
                .current_dir(svn.dir())
                .status()?;
            print!("\nsvn finished ({status}). Press Enter to return to lazysvn.");
            io::stdout().flush()?;
            io::stdin().read_line(&mut String::new())?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn the_working_copy_defaults_to_the_current_directory() {
        assert_eq!(
            Cli::try_parse_from(["lazysvn"]).unwrap().path,
            PathBuf::from(".")
        );
        assert_eq!(
            Cli::try_parse_from(["lazysvn", "wc"]).unwrap().path,
            PathBuf::from("wc")
        );
    }

    #[test]
    fn svn_comes_from_path_unless_given() {
        assert_eq!(
            Cli::try_parse_from(["lazysvn"]).unwrap().svn,
            PathBuf::from("svn")
        );
        let cli = Cli::try_parse_from(["lazysvn", "--svn", "/opt/svn/bin/svn", "wc"]).unwrap();
        assert_eq!(cli.svn, PathBuf::from("/opt/svn/bin/svn"));
        assert_eq!(cli.path, PathBuf::from("wc"));
    }

    #[test]
    fn help_version_and_unknown_flags_do_not_start_the_ui() {
        use clap::error::ErrorKind;
        let kind = |args: &[&str]| Cli::try_parse_from(args).err().map(|e| e.kind());
        assert_eq!(kind(&["lazysvn", "--help"]), Some(ErrorKind::DisplayHelp));
        assert_eq!(kind(&["lazysvn", "-V"]), Some(ErrorKind::DisplayVersion));
        assert_eq!(
            kind(&["lazysvn", "--nope"]),
            Some(ErrorKind::UnknownArgument)
        );
    }
}
