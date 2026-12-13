//! lazysvn: a lazygit-style terminal UI for Subversion.

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use lazy_svn::app::{App, editor_command};
use lazy_svn::cache::cache_dir;
use lazy_svn::config::config_dir;
use lazy_svn::external;
use lazy_svn::recent::state_dir;
use lazy_svn::svn::{Svn, SvnError};
use lazy_svn::ui;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind,
};
use ratatui::crossterm::execute;

/// A lazygit-style terminal UI for Subversion.
#[derive(Parser)]
#[command(
    name = "lazysvn",
    version,
    about,
    after_help = "Inspired by Jesse Duffield's lazygit: https://github.com/jesseduffield/lazygit"
)]
struct Cli {
    /// The Subversion working copy.
    #[arg(default_value = ".")]
    path: PathBuf,

    /// The svn binary to run.
    #[arg(long, value_name = "PATH", default_value = "svn")]
    svn: PathBuf,

    /// Neither read nor write the log stored on disk.
    #[arg(long)]
    no_cache: bool,

    /// Leave the mouse to the terminal, for selecting and copying text.
    #[arg(long)]
    no_mouse: bool,
}

impl Cli {
    /// Where the log is stored, unless `--no-cache` is given.
    fn cache_dir(&self) -> Option<PathBuf> {
        if self.no_cache {
            return None;
        }
        cache_dir(std::env::consts::OS, |name| std::env::var(name).ok())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let cache_dir = cli.cache_dir();
    let use_mouse = !cli.no_mouse;
    let mut app = App::new(Svn::new(cli.path).with_program(cli.svn));
    app.cache_dir = cache_dir;
    app.state_dir = state_dir(std::env::consts::OS, |name| std::env::var(name).ok());
    app.config_dir = config_dir(std::env::consts::OS, |name| std::env::var(name).ok());
    app.load_config();
    match app.svn.info() {
        Ok(_) => {
            app.remember_working_copy();
            app.reload();
            // After the first reload, so the startup lines are the newest in the command log.
            app.welcome();
        }
        // svn ran and refused: outside a working copy, start with the switch popup to
        // pick or check one out.
        Err(e @ SvnError::Failed { .. }) => {
            app.welcome();
            app.start_outside(&e.to_string());
        }
        // svn did not run at all, or the folder is missing.
        Err(e) => {
            eprintln!("lazysvn: {e}");
            return ExitCode::FAILURE;
        }
    }

    // ratatui::init installs a panic hook that restores the terminal first.
    let mut terminal = ratatui::init();
    let result = mouse(use_mouse).and_then(|()| run(&mut terminal, &mut app, use_mouse));
    let _ = mouse(false);
    ratatui::restore();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lazysvn: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(terminal: &mut DefaultTerminal, app: &mut App, use_mouse: bool) -> io::Result<()> {
    while !app.quit {
        app.follow_journal();
        let area = terminal.draw(|frame| ui::draw(frame, app))?.area;
        app.areas = ui::layout(area, app.show_commands);
        // Wake up now and then, so a log page read in the background shows up.
        while !event::poll(Duration::from_millis(100))? {
            if app.tick() {
                terminal.draw(|frame| ui::draw(frame, app))?;
            }
        }
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => app.handle_key(key),
            Event::Mouse(m) => app.handle_mouse(m),
            _ => {}
        }
        if let Some(external) = app.external.take() {
            mouse(false)?;
            ratatui::restore();
            let editor = editor_command(std::env::var("EDITOR").ok(), std::env::var("VISUAL").ok());
            let result = external::run(&external, &app.svn, &editor, &mut io::stdin().lock());
            *terminal = ratatui::init();
            mouse(use_mouse)?;
            app.after_external();
            if let Err(e) = result {
                app.message = Some(e.to_string());
            }
        }
    }
    Ok(())
}

/// Lets the terminal report mouse clicks and the wheel, or stops it.
fn mouse(capture: bool) -> io::Result<()> {
    if capture {
        execute!(io::stdout(), EnableMouseCapture)
    } else {
        execute!(io::stdout(), DisableMouseCapture)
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
    fn no_cache_turns_the_stored_log_off() {
        let cli = Cli::try_parse_from(["lazysvn", "--no-cache"]).unwrap();
        assert_eq!(cli.cache_dir(), None);
        let cli = Cli::try_parse_from(["lazysvn"]).unwrap();
        assert!(!cli.no_cache);
        assert_eq!(
            cli.cache_dir(),
            cache_dir(std::env::consts::OS, |name| std::env::var(name).ok())
        );
    }

    #[test]
    fn the_mouse_is_on_unless_no_mouse_is_given() {
        assert!(!Cli::try_parse_from(["lazysvn"]).unwrap().no_mouse);
        assert!(
            Cli::try_parse_from(["lazysvn", "--no-mouse"])
                .unwrap()
                .no_mouse
        );
    }

    #[test]
    fn the_help_credits_lazygit() {
        let help = Cli::command().render_help().to_string();
        assert!(help.contains("Inspired by Jesse Duffield's lazygit"));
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
