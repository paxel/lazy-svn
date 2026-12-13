//! Programs that need the terminal for themselves: the editor and svn asking for a login.

use std::io::{self, BufRead, Write};
use std::process::Command;

use crate::app::External;
use crate::svn::Svn;

/// Runs `external` on the plain terminal, while the UI is left. `editor` is the editor
/// command split into program and arguments; `input` is where the user presses Enter.
pub fn run(
    external: &External,
    svn: &Svn,
    editor: &[String],
    input: &mut impl BufRead,
) -> io::Result<()> {
    match external {
        External::Edit { path } => {
            let (program, args) = editor.split_first().ok_or(io::ErrorKind::NotFound)?;
            Command::new(program).args(args).arg(path).status()?;
            Ok(())
        }
        External::Interactive { args } => {
            println!("lazysvn steps aside: running `{}`", svn.command_line(args));
            let status = svn.interactive(args).status()?;
            print!("\nsvn finished ({status}). Press Enter to return to lazysvn.");
            io::stdout().flush()?;
            input.read_line(&mut String::new())?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn the_editor_runs_on_the_file() {
        let edit = External::Edit {
            path: PathBuf::from("a.txt"),
        };
        let svn = Svn::new(".");
        assert!(run(&edit, &svn, &words(&["true"]), &mut io::empty()).is_ok());
        let missing = run(
            &edit,
            &svn,
            &words(&["/nonexistent/editor"]),
            &mut io::empty(),
        );
        assert!(missing.is_err());
        assert!(run(&edit, &svn, &[], &mut io::empty()).is_err());
    }

    #[test]
    fn the_interactive_rerun_waits_for_enter() {
        let rerun = External::Interactive {
            args: words(&["info"]),
        };
        let svn = Svn::new(".").with_program("true");
        let mut enter = io::Cursor::new(b"\n".to_vec());
        assert!(run(&rerun, &svn, &[], &mut enter).is_ok());
        assert_eq!(enter.position(), 1);
        let missing = Svn::new(".").with_program("/nonexistent/svn");
        assert!(run(&rerun, &missing, &[], &mut io::empty()).is_err());
    }
}
