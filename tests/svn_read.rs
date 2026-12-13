//! lsvn-1001: status, info and log against a real repository.

mod common;

use common::{Fixture, svn_available};
use lazy_svn::svn::{Item, Svn};

#[test]
fn reads_status_info_and_log() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "b\n");
    f.write("new.txt", "n\n");

    let svn = Svn::new(&f.wc);
    let status = svn.status().unwrap();
    let got: Vec<(&str, Item)> = status
        .iter()
        .map(|s| (s.path.as_str(), s.item.clone()))
        .collect();
    assert_eq!(
        got,
        vec![("a.txt", Item::Modified), ("new.txt", Item::Unversioned)]
    );

    let info = svn.info().unwrap();
    assert_eq!(info.url, f.url);
    assert_eq!(info.relative_url, "^/trunk");

    let log = svn.log(&info.url, None, 100).unwrap();
    let revisions: Vec<u64> = log.iter().map(|e| e.revision).collect();
    assert_eq!(revisions, vec![2, 1]);
    assert_eq!(log[0].message, "Add a");

    let older = svn.log(&info.url, Some(2), 100).unwrap();
    assert_eq!(
        older.iter().map(|e| e.revision).collect::<Vec<_>>(),
        vec![1]
    );
    // Below the path's first revision there is nothing more, and that is no error.
    assert!(svn.log(&info.url, Some(1), 100).unwrap().is_empty());

    assert!(svn.diff("a.txt").unwrap().contains("+b"));
}

#[test]
fn the_files_panel_lists_changes_and_shows_their_diff() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "b\n");
    f.write("z.txt", "unversioned content\n");

    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    assert_eq!(app.files.len(), 2);
    assert!(app.main.iter().any(|l| l == "+b"));
    app.handle_key(ratatui::crossterm::event::KeyEvent::from(
        ratatui::crossterm::event::KeyCode::Char('j'),
    ));
    assert_eq!(app.main, vec!["unversioned content".to_string()]);
}

#[test]
fn the_log_panel_reads_the_history_in_the_background() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);

    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.log_is_loading() && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        app.log.iter().map(|e| e.revision).collect::<Vec<_>>(),
        vec![2, 1]
    );
    assert!(app.log_done);
}

#[test]
fn log_since_reads_only_newer_revisions_and_nothing_at_head() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    for (i, text) in ["a\n", "b\n", "c\n"].iter().enumerate() {
        f.write("a.txt", text);
        if i == 0 {
            f.svn(&["add", "-q", "a.txt"]);
        }
        f.svn(&["commit", "-q", "-m", "Change a"]);
    }
    let svn = Svn::new(&f.wc);
    let info = svn.info().unwrap();
    assert_eq!(info.uuid.len(), 36);
    let newer = svn.log_since(&info.url, 2).unwrap();
    assert_eq!(
        newer.iter().map(|e| e.revision).collect::<Vec<_>>(),
        vec![4, 3]
    );
    assert!(svn.log_since(&info.url, 4).unwrap().is_empty());
}

#[test]
fn log_search_finds_old_revisions_on_the_server() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    for (i, message) in ["Add the needle", "Change a", "Change a -again"]
        .iter()
        .enumerate()
    {
        f.write("a.txt", &format!("{i}\n"));
        if i == 0 {
            f.svn(&["add", "-q", "a.txt"]);
        }
        f.svn(&["commit", "-q", "-m", message]);
    }
    let svn = Svn::new(&f.wc);
    let url = svn.info().unwrap().url;
    let found = svn.log_search(&url, "needle").unwrap();
    assert_eq!(
        found.iter().map(|e| e.revision).collect::<Vec<_>>(),
        vec![2]
    );
    let again = svn.log_search(&url, "-again").unwrap();
    assert_eq!(
        again.iter().map(|e| e.revision).collect::<Vec<_>>(),
        vec![4]
    );
}

#[test]
fn switching_working_copies_reads_the_new_one_and_remembers_it() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let first = Fixture::new();
    let second = Fixture::new();
    second.write("only-here.txt", "x\n");
    let state = tempfile::tempdir().unwrap();
    let mut app = lazy_svn::app::App::new(Svn::new(&first.wc));
    app.state_dir = Some(state.path().to_path_buf());
    app.remember_working_copy();
    app.reload();
    assert!(app.files.is_empty());

    app.browse.path = "trunk/only-in-the-first".into();
    app.switch_to(second.wc.clone());
    assert_eq!(app.svn.dir(), second.wc.as_path());
    assert_eq!(app.browse.path, "");
    assert_eq!(app.files.len(), 1);
    let lines = app.command_lines();
    assert!(lines.iter().any(|l| l.starts_with("── switched to ")));
    let recent = lazy_svn::recent::Recent::new(state.path()).read();
    assert_eq!(recent.first(), Some(&second.wc.canonicalize().unwrap()));
    assert_eq!(recent.len(), 2);
}

#[test]
fn every_file_lists_unchanged_files_and_shows_their_content() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("same.txt", "unchanged\n");
    f.svn(&["add", "-q", "same.txt"]);
    f.svn(&["commit", "-q", "-m", "Add same"]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    assert!(app.files.is_empty());
    app.handle_key(ratatui::crossterm::event::KeyEvent::from(
        ratatui::crossterm::event::KeyCode::Char('A'),
    ));
    let listed: Vec<(&str, Item)> = app
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.item.clone()))
        .collect();
    assert_eq!(listed, [(".", Item::Normal), ("same.txt", Item::Normal)]);
    assert_eq!(app.main, ["(directory)"]);
    app.handle_key(ratatui::crossterm::event::KeyEvent::from(
        ratatui::crossterm::event::KeyCode::Char('j'),
    ));
    assert_eq!(app.main, ["unchanged"]);
}

#[test]
fn a_revisions_changed_path_shows_its_own_diff() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "one\n");
    f.write("b.txt", "bee\n");
    f.svn(&["add", "-q", "a.txt", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a and b"]);
    f.write("a.txt", "two\n");
    f.svn(&["rm", "-q", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Change a, drop b"]);
    f.svn(&["update", "-q"]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    while app.log_is_loading() {
        app.tick();
    }
    let press = |app: &mut lazy_svn::app::App, code| {
        app.handle_key(ratatui::crossterm::event::KeyEvent::from(code))
    };
    use ratatui::crossterm::event::KeyCode;
    press(&mut app, KeyCode::Char('4'));
    press(&mut app, KeyCode::Enter);
    let paths: Vec<String> = app
        .log_paths
        .as_ref()
        .unwrap()
        .paths
        .iter()
        .map(|p| format!("{} {}", p.action, p.path))
        .collect();
    assert_eq!(paths, ["M /trunk/a.txt", "D /trunk/b.txt"]);
    assert!(app.main.contains(&"-one".to_string()));
    assert!(app.main.contains(&"+two".to_string()));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.message, None);
    assert!(app.main.contains(&"-bee".to_string()));
}

#[test]
fn a_files_history_lists_only_its_revisions() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let f = Fixture::new();
    f.write("a.txt", "1\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("b.txt", "1\n");
    f.svn(&["add", "-q", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Add b"]);
    f.write("a.txt", "2\n");
    f.svn(&["commit", "-q", "-m", "Change a"]);
    f.svn(&["update", "-q"]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    app.handle_key(KeyEvent::from(KeyCode::Char('A')));
    app.file_selected = app.files.iter().position(|f| f.path == "a.txt").unwrap();
    app.handle_key(KeyEvent::from(KeyCode::Char('L')));
    while app.log_is_loading() {
        app.tick();
    }
    let messages: Vec<&str> = app.log.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(messages, ["Change a", "Add a"]);
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    while app.log_is_loading() {
        app.tick();
    }
    assert_eq!(app.log.len(), 4);
}

#[test]
fn b_shows_who_changed_each_line() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let f = Fixture::new();
    f.write("a.txt", "first\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "first\nsecond\n");
    f.svn(&["commit", "-q", "-m", "Grow a"]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    app.handle_key(KeyEvent::from(KeyCode::Char('A')));
    app.file_selected = app.files.iter().position(|f| f.path == "a.txt").unwrap();
    app.handle_key(KeyEvent::from(KeyCode::Char('b')));
    assert_eq!(app.message, None);
    assert!(app.main_focused);
    let lines: Vec<String> = app
        .main
        .iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with("2 ") && lines[0].ends_with(" first"),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("3 ") && lines[1].ends_with(" second"),
        "{lines:?}"
    );
}

#[test]
fn a_marked_base_revision_diffs_against_the_selected_one() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let f = Fixture::new();
    f.write("a.txt", "one\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "two\n");
    f.svn(&["commit", "-q", "-m", "Two"]);
    f.write("a.txt", "three\n");
    f.svn(&["commit", "-q", "-m", "Three"]);
    f.svn(&["update", "-q"]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    while app.log_is_loading() {
        app.tick();
    }
    app.handle_key(KeyEvent::from(KeyCode::Char('4')));
    app.handle_key(KeyEvent::from(KeyCode::Char('W')));
    app.handle_key(KeyEvent::from(KeyCode::Char('j')));
    app.handle_key(KeyEvent::from(KeyCode::Char('j')));
    assert_eq!(app.message, None);
    assert!(app.main.contains(&"-three".to_string()), "{:?}", app.main);
    assert!(app.main.contains(&"+one".to_string()), "{:?}", app.main);
}

#[test]
fn the_branches_panel_lists_branches_and_tags_and_shows_their_logs() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let f = Fixture::new();
    let root = f.url.trim_end_matches("/trunk").to_string();
    for folder in ["branches", "tags"] {
        f.svn(&["mkdir", "-q", "-m", folder, &format!("{root}/{folder}")]);
    }
    f.svn(&[
        "copy",
        "-q",
        "-m",
        "Branch fix",
        &f.url,
        &format!("{root}/branches/fix"),
    ]);
    f.svn(&[
        "copy",
        "-q",
        "-m",
        "Tag 1.0",
        &f.url,
        &format!("{root}/tags/1.0"),
    ]);
    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    while app.branches_loading() {
        app.tick();
    }
    assert_eq!(app.branch_names(), ["trunk", "fix"]);
    app.handle_key(KeyEvent::from(KeyCode::Char('3')));
    app.handle_key(KeyEvent::from(KeyCode::Char(']')));
    assert_eq!(app.branch_names(), ["1.0"]);
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    while app.log_is_loading() {
        app.tick();
    }
    let messages: Vec<&str> = app.log.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(messages.first(), Some(&"Tag 1.0"));
}

#[test]
fn the_browser_walks_the_tree_and_shows_files_at_a_revision() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    std::fs::create_dir(f.wc.join("src")).unwrap();
    f.write("src/main.c", "first\n");
    f.svn(&["add", "-q", "src"]);
    f.svn(&["commit", "-q", "-m", "Add main"]);
    f.write("src/main.c", "second\n");
    f.svn(&["commit", "-q", "-m", "Change main"]);
    f.svn(&["update", "-q"]);

    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    let press = |app: &mut lazy_svn::app::App, code| app.handle_key(KeyEvent::from(code));
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('['));
    assert!(app.browsing);
    let names = |app: &lazy_svn::app::App| -> Vec<String> {
        app.browse.shown().iter().map(|e| e.name.clone()).collect()
    };
    assert_eq!(names(&app), ["trunk"]);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.browse.path, "trunk");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.browse.path, "trunk/src");
    assert_eq!(names(&app), ["main.c"]);
    assert_eq!(app.main, ["second"]);

    // The Log's oldest revision with main.c in it: r2, "Add main".
    while app.log_is_loading() {
        app.tick();
    }
    app.log_selected = app
        .log
        .iter()
        .position(|e| e.message == "Add main")
        .unwrap();
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(app.browse.revision, Some(2));
    assert_eq!(app.main, ["first"]);
    press(&mut app, KeyCode::Char('v'));
    assert_eq!(app.browse.revision, None);

    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.browse.path, "trunk");
    assert_eq!(app.selected_browse_entry().unwrap().1.name, "src");
    assert_eq!(app.main, [format!("{}/src", f.url)]);
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(app.browse.path, "");
}

#[test]
fn an_external_folder_is_marked_x_and_shows_where_it_comes_from() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let lib = f.url.replace("/trunk", "/lib");
    f.svn(&["mkdir", "-q", "-m", "Add lib", &lib]);
    f.svn(&["propset", "-q", "svn:externals", "^/lib ext", "."]);
    f.svn(&["commit", "-q", "-m", "Bring in lib"]);
    f.svn(&["update", "-q"]);

    let mut app = lazy_svn::app::App::new(Svn::new(&f.wc));
    app.reload();
    let got: Vec<(&str, char)> = app
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.item.letter()))
        .collect();
    assert_eq!(got, [("ext", 'X')]);
    app.show_selected();
    assert!(app.main.iter().any(|l| l == &format!("URL: {lib}")));
    assert_eq!(app.message, None);
}
