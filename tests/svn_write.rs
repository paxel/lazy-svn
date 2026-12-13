//! Changes to the working copy, made through the UI state against a real repository.

mod common;

use common::{Fixture, svn_available};
use lazy_svn::app::App;
use lazy_svn::svn::Svn;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::from(code));
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn select(app: &mut App, path: &str) {
    app.file_selected = app.files.iter().position(|f| f.path == path).unwrap();
}

#[test]
fn commits_only_the_marked_files_and_adds_unversioned_ones() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.write("b.txt", "b\n");
    f.svn(&["add", "-q", "a.txt", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a and b"]);
    f.write("a.txt", "a2\n");
    f.write("b.txt", "b2\n");
    f.write("new.txt", "n\n");

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    select(&mut app, "a.txt");
    press(&mut app, KeyCode::Char(' '));
    select(&mut app, "new.txt");
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('c'));
    type_text(&mut app, "Change a, add new");
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.message, None);
    assert_eq!(app.popup, None);
    assert!(app.marks.is_empty());
    let left: Vec<&str> = app.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(left, vec!["b.txt"]);
}

#[test]
fn commits_every_change_when_nothing_is_marked() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('c'));
    type_text(&mut app, "Add a");
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.message, None);
    assert!(app.files.is_empty());
}

#[test]
fn adds_deletes_reverts_and_updates() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("keep.txt", "k\n");
    f.write("gone.txt", "g\n");
    f.svn(&["add", "-q", "keep.txt", "gone.txt"]);
    f.svn(&["commit", "-q", "-m", "Add files"]);
    f.write("keep.txt", "changed\n");
    f.write("new.txt", "n\n");

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();

    select(&mut app, "new.txt");
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.message, None);
    select(&mut app, "keep.txt");
    press(&mut app, KeyCode::Char('x'));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        std::fs::read_to_string(f.wc.join("keep.txt")).unwrap(),
        "k\n"
    );

    // gone.txt is unchanged, so it is not listed; mark it by path.
    app.marks.insert("gone.txt".into());
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.message, None);

    let got: Vec<(String, char)> = app
        .files
        .iter()
        .map(|f| (f.path.clone(), f.item.letter()))
        .collect();
    assert_eq!(got, vec![("gone.txt".into(), 'D'), ("new.txt".into(), 'A')]);

    let other = f.second_checkout_after_commit("other.txt");
    assert!(other.exists());
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(app.message, None);
    assert!(f.wc.join("other.txt").exists());
}

#[test]
fn resolves_a_conflict_by_taking_theirs() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "base\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let theirs = f.second_checkout_after_commit("unrelated.txt");
    let other = theirs.parent().unwrap().to_path_buf();
    std::fs::write(other.join("a.txt"), "theirs\n").unwrap();
    common::run(&other, "svn", &["commit", "-q", "-m", "Theirs"]);
    f.write("a.txt", "mine\n");

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(app.message, None);
    select(&mut app, "a.txt");
    assert_eq!(app.files[app.file_selected].item.letter(), 'C');

    press(&mut app, KeyCode::Char('R'));
    press(&mut app, KeyCode::Char('t'));
    assert_eq!(app.message, None);
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "theirs\n"
    );
    assert!(app.files.iter().all(|f| f.item.letter() != 'C'));
}

#[test]
fn m_renames_a_versioned_file_with_svn_move() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("old.txt", "o\n");
    f.svn(&["add", "-q", "old.txt"]);
    f.svn(&["commit", "-q", "-m", "Add old"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "old.txt");
    press(&mut app, KeyCode::Char('m'));
    for _ in 0.."old.txt".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "new.txt");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert!(f.wc.join("new.txt").exists());
    assert!(!f.wc.join("old.txt").exists());
    let added = app.files.iter().find(|f| f.path == "new.txt").unwrap();
    assert_eq!(added.item, lazy_svn::svn::Item::Added);
}

#[test]
fn i_adds_a_pattern_to_the_folders_svn_ignore() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.log", "x\n");
    f.write("b.log", "x\n");
    f.write("keep.txt", "x\n");
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    select(&mut app, "a.log");
    press(&mut app, KeyCode::Char('i'));
    for _ in 0.."a.log".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "*.log");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    let paths: Vec<&str> = app.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"keep.txt"));
    assert!(!paths.contains(&"a.log"));
    assert!(!paths.contains(&"b.log"));
    // A second pattern keeps the first one.
    select(&mut app, "keep.txt");
    press(&mut app, KeyCode::Char('i'));
    press(&mut app, KeyCode::Enter);
    let output = std::process::Command::new("svn")
        .args(["propget", "svn:ignore", "."])
        .current_dir(&f.wc)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "*.log\nkeep.txt"
    );
}

#[test]
fn shift_c_cleans_up_a_working_copy() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('C'));
    assert_eq!(app.message, None);
    assert!(app.command_lines().iter().any(|l| l == "svn cleanup"));
}

#[test]
fn shift_u_updates_a_file_to_an_older_revision() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "old\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "new\n");
    f.svn(&["commit", "-q", "-m", "Change a"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "a.txt");
    press(&mut app, KeyCode::Char('L'));
    while app.log_is_loading() {
        app.tick();
    }
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('U'));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "old\n"
    );
}

#[test]
fn t_takes_back_a_revision_as_local_changes() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "keep\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "mistake\n");
    f.svn(&["commit", "-q", "-m", "Oops"]);
    f.svn(&["update", "-q"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    while app.log_is_loading() {
        app.tick();
    }
    press(&mut app, KeyCode::Char('4'));
    press(&mut app, KeyCode::Char('t'));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "keep\n"
    );
    assert!(app.files.iter().any(|f| f.path == "a.txt"));
}

#[test]
fn w_changes_a_log_message_only_where_the_server_allows_it() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Tpyo"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    while app.log_is_loading() {
        app.tick();
    }
    let reword = |app: &mut App| {
        press(app, KeyCode::Char('4'));
        press(app, KeyCode::Char('w'));
        for _ in 0.."Tpyo".len() {
            press(app, KeyCode::Backspace);
        }
        type_text(app, "Typo");
        press(app, KeyCode::Enter);
    };
    reword(&mut app);
    assert!(
        app.message
            .as_deref()
            .unwrap()
            .contains("pre-revprop-change hook")
    );
    assert_eq!(app.log[0].message, "Tpyo");

    f.allow_revprop_changes();
    reword(&mut app);
    assert_eq!(app.message, None);
    assert_eq!(app.log[0].message, "Typo");
    let output = std::process::Command::new("svn")
        .args([
            "log",
            "-r",
            "HEAD",
            "-q",
            "--xml",
            "--with-revprop",
            "svn:log",
        ])
        .arg(&f.url)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stdout).contains("Typo"));
}

/// A fixture with `branches` and `tags` beside `trunk`, and a branch `fix` of trunk.
fn with_branch(f: &Fixture) -> String {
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
    root
}

fn read_branches(app: &mut App) {
    while app.branches_loading() {
        app.tick();
    }
}

#[test]
fn space_switches_to_a_branch_and_takes_the_local_changes_along() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let root = with_branch(&f);
    f.write("a.txt", "local\n");
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        app.info.as_ref().unwrap().url,
        format!("{root}/branches/fix")
    );
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "local\n"
    );

    read_branches(&mut app);
    assert_eq!(app.branch_names(), ["trunk", "fix"]);
    app.branch_selected = 0;
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(app.info.as_ref().unwrap().url, format!("{root}/trunk"));
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "local\n"
    );
}

#[test]
fn n_creates_a_branch_and_switches_but_a_tag_stays_put() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let root = with_branch(&f);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "next");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Branch next");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(
        app.info.as_ref().unwrap().url,
        format!("{root}/branches/next")
    );
    read_branches(&mut app);
    assert_eq!(app.branch_names(), ["trunk", "fix", "next"]);

    press(&mut app, KeyCode::Char(']'));
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "2.0");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Tag 2.0");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(
        app.info.as_ref().unwrap().url,
        format!("{root}/branches/next")
    );
    read_branches(&mut app);
    app.branch_tab = lazy_svn::branches::BranchTab::Tags;
    assert_eq!(app.branch_names(), ["2.0"]);
}

#[test]
fn d_deletes_a_branch_on_the_server() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    with_branch(&f);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('d'));
    type_text(&mut app, "Remove fix");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    read_branches(&mut app);
    assert_eq!(app.branch_names(), ["trunk"]);
}

#[test]
fn shift_r_relocates_a_working_copy_whose_repository_moved() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let old_root = f.url.trim_end_matches("/trunk").to_string();
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    let new_root = f.move_repository();
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Char('R'));
    for _ in 0..old_root.len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, &new_root);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(app.info.as_ref().unwrap().root, new_root);
}

#[test]
fn a_tag_from_an_older_revision_works_on_a_branch_too() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "old\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let root = with_branch(&f);
    f.svn(&["switch", "-q", &format!("{root}/branches/fix")]);
    f.write("a.txt", "new\n");
    f.svn(&["commit", "-q", "-m", "Change a on fix"]);
    f.svn(&["update", "-q"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    while app.log_is_loading() {
        app.tick();
    }
    // The Log of the branch goes back to trunk's "Add a", from before the branch.
    press(&mut app, KeyCode::Char('4'));
    app.log_selected = app.log.iter().position(|e| e.message == "Add a").unwrap();
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char(']'));
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "old");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Tag old");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    let output = std::process::Command::new("svn")
        .args(["cat", &format!("{root}/tags/old/a.txt")])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "old\n");
}

#[test]
fn a_checkout_below_trunk_branches_and_switches_the_whole_line() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    std::fs::create_dir(f.wc.join("src")).unwrap();
    f.write("src/a.txt", "a\n");
    f.write("top.txt", "t\n");
    f.svn(&["add", "-q", "src", "top.txt"]);
    f.svn(&["commit", "-q", "-m", "Add src and top"]);
    let root = with_branch(&f);
    let sub = f.wc.parent().unwrap().join("sub-wc");
    common::run(
        f.wc.parent().unwrap(),
        "svn",
        &[
            "checkout",
            "-q",
            &format!("{}/src", f.url),
            sub.to_str().unwrap(),
        ],
    );
    let mut app = App::new(Svn::new(&sub));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "whole");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Branch whole");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(
        app.info.as_ref().unwrap().url,
        format!("{root}/branches/whole/src")
    );
    let output = std::process::Command::new("svn")
        .args(["cat", &format!("{root}/branches/whole/top.txt")])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "t\n");

    read_branches(&mut app);
    app.branch_selected = app.branch_names().iter().position(|n| n == "fix").unwrap();
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        app.info.as_ref().unwrap().url,
        format!("{root}/branches/fix/src")
    );
}

/// Commits `content` to `name` on the branch `fix` from a checkout of its own.
fn commit_on_fix(f: &Fixture, root: &str, name: &str, content: &str, message: &str) {
    let fix = f.wc.parent().unwrap().join("fix-wc");
    if !fix.exists() {
        common::run(
            f.wc.parent().unwrap(),
            "svn",
            &[
                "checkout",
                "-q",
                &format!("{root}/branches/fix"),
                fix.to_str().unwrap(),
            ],
        );
    }
    let new = !fix.join(name).exists();
    std::fs::write(fix.join(name), content).unwrap();
    if new {
        common::run(&fix, "svn", &["add", "-q", name]);
    }
    common::run(&fix, "svn", &["commit", "-q", "-m", message]);
}

#[test]
fn shift_m_merges_the_chosen_revisions_of_a_branch() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let root = with_branch(&f);
    commit_on_fix(&f, &root, "one.txt", "1\n", "One");
    commit_on_fix(&f, &root, "two.txt", "2\n", "Two");
    f.svn(&["update", "-q"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    while app.log_is_loading() {
        app.tick();
    }
    assert_eq!(app.message, None);
    assert_eq!(app.eligible.len(), 2);
    let two = app.log.iter().position(|e| e.message == "Two").unwrap();
    app.log_selected = two;
    press(&mut app, KeyCode::Char('M'));
    assert_eq!(app.message, None);
    assert!(f.wc.join("two.txt").exists());
    assert!(!f.wc.join("one.txt").exists());
}

#[test]
fn a_merge_into_mixed_revisions_offers_an_update_first() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let root = with_branch(&f);
    commit_on_fix(&f, &root, "one.txt", "1\n", "One");
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Mixed now"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    while app.log_is_loading() {
        app.tick();
    }
    press(&mut app, KeyCode::Char('M'));
    assert!(matches!(
        app.popup,
        Some(lazy_svn::app::Popup::Confirm { .. })
    ));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    let revisions: std::collections::BTreeSet<u64> =
        app.svn.revisions().unwrap().into_iter().collect();
    assert_eq!(revisions.len(), 1);
}

#[test]
fn shift_m_on_a_branch_merges_all_of_it_after_naming_the_count() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let root = with_branch(&f);
    commit_on_fix(&f, &root, "one.txt", "1\n", "One");
    commit_on_fix(&f, &root, "two.txt", "2\n", "Two");
    f.svn(&["update", "-q"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    read_branches(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('M'));
    let Some(lazy_svn::app::Popup::Confirm { question, .. }) = &app.popup else {
        panic!("no confirmation: {:?}", app.message);
    };
    assert_eq!(
        question,
        "Merge branches/fix into the working copy? 2 revisions come in."
    );
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert!(f.wc.join("one.txt").exists() && f.wc.join("two.txt").exists());
}

#[test]
fn a_tree_conflict_shows_its_description() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let root = with_branch(&f);
    commit_on_fix(&f, &root, "a.txt", "edited on fix\n", "Edit a");
    f.svn(&["delete", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Delete a"]);
    f.svn(&["update", "-q"]);
    let _ = std::process::Command::new("svn")
        .args([
            "merge",
            "--non-interactive",
            "--",
            &format!("{root}/branches/fix"),
            ".",
        ])
        .current_dir(&f.wc)
        .output()
        .unwrap();
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    select(&mut app, "a.txt");
    assert_eq!(
        app.files[app.file_selected].item,
        lazy_svn::svn::Item::TreeConflict
    );
    app.show_selected();
    assert!(
        app.main
            .first()
            .is_some_and(|l| l.starts_with("Tree conflict:")),
        "{:?}",
        app.main
    );
    press(&mut app, KeyCode::Char('R'));
    assert!(matches!(
        app.external,
        Some(lazy_svn::app::External::Interactive { .. })
    ));
}

#[test]
fn o_in_the_browser_checks_out_a_folder_and_switches_to_it() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let state = tempfile::tempdir().unwrap();
    let mut app = App::new(Svn::new(&f.wc));
    app.state_dir = Some(state.path().to_path_buf());
    app.reload();
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('['));
    press(&mut app, KeyCode::Char('o'));
    match &app.popup {
        Some(lazy_svn::app::Popup::Checkout { url, target, .. }) => {
            assert_eq!(url, &f.url);
            assert!(target.ends_with("trunk"));
        }
        other => panic!("no checkout popup: {other:?}"),
    }
    // A relative target is taken from the folder the working copy is in.
    for _ in 0.."trunk".len() {
        press(&mut app, KeyCode::Backspace);
    }
    let base = f.wc.canonicalize().unwrap().parent().unwrap().to_path_buf();
    let typed = app.popup.clone();
    if let Some(lazy_svn::app::Popup::Checkout { target, .. }) = typed {
        assert_eq!(std::path::Path::new(&target), base.as_path());
    }
    app.popup = Some(lazy_svn::app::Popup::Checkout {
        url: f.url.clone(),
        target: "second".into(),
        field: lazy_svn::app::CheckoutField::Target,
        export: false,
        depth: lazy_svn::svn::Depth::Infinity,
    });
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.message, None);
    assert_eq!(app.svn.dir(), base.join("second").as_path());
    assert!(base.join("second/.svn").is_dir());
    assert_eq!(app.focus, lazy_svn::app::Panel::Files);
    let recent = lazy_svn::recent::Recent::new(state.path()).read();
    assert_eq!(recent.first(), Some(&base.join("second")));
}

#[test]
fn the_checkout_popup_exports_and_the_switch_popup_opens_it() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Tab);
    assert!(matches!(
        app.popup,
        Some(lazy_svn::app::Popup::Checkout {
            field: lazy_svn::app::CheckoutField::Url,
            ..
        })
    ));
    type_text(&mut app, &f.url);
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "exported");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Enter);

    let base = f.wc.canonicalize().unwrap().parent().unwrap().to_path_buf();
    let exported = base.join("exported");
    assert_eq!(
        app.message,
        Some(format!("Exported to {}.", exported.display()))
    );
    assert_eq!(
        std::fs::read_to_string(exported.join("a.txt")).unwrap(),
        "a\n"
    );
    assert!(!exported.join(".svn").exists());
    assert_eq!(app.svn.dir(), f.wc.as_path());
}

#[test]
fn shift_i_in_the_browser_imports_a_local_folder() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let local = tempfile::tempdir().unwrap();
    let project = local.path().join("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("README"), "hello\n").unwrap();

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('['));
    press(&mut app, KeyCode::Char('I'));
    match &app.popup {
        Some(lazy_svn::app::Popup::Import { into, .. }) => assert_eq!(into, &f.url),
        other => panic!("no import popup: {other:?}"),
    }
    app.popup = Some(lazy_svn::app::Popup::Import {
        into: f.url.clone(),
        path: project.display().to_string(),
        message: String::new(),
        on_message: false,
    });
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, Some("Type a log message first.".into()));
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "Import project");
    press(&mut app, KeyCode::Enter);

    assert_eq!(app.message, None);
    assert_eq!(app.popup, None);
    let listing = Svn::new(&f.wc).list(&format!("{}/project", f.url)).unwrap();
    assert_eq!(listing, "README\n");
    // The browser shows the new folder.
    press(&mut app, KeyCode::Enter);
    let names: Vec<&str> = app.browse.shown().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["project"]);
}

/// Answers the editor the properties popup opened with `value`, as if typed there.
fn edit_value(app: &mut App, value: &str) {
    match app.external.take() {
        Some(lazy_svn::app::External::Edit { path }) => std::fs::write(&path, value).unwrap(),
        other => panic!("no editor: {other:?}"),
    }
    app.after_external();
}

fn property_names(app: &App) -> Vec<String> {
    match &app.popup {
        Some(lazy_svn::app::Popup::Properties { props, .. }) => {
            props.iter().map(|p| p.name.clone()).collect()
        }
        other => panic!("no properties popup: {other:?}"),
    }
}

#[test]
fn p_adds_edits_and_deletes_properties_of_a_file() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "a.txt");
    press(&mut app, KeyCode::Char('p'));
    assert!(property_names(&app).is_empty());
    press(&mut app, KeyCode::Char('a'));
    type_text(&mut app, "owner");
    press(&mut app, KeyCode::Enter);
    edit_value(&mut app, "me\n");
    assert_eq!(app.message, None);
    assert_eq!(property_names(&app), ["owner"]);
    let svn = Svn::new(&f.wc);
    let value = |svn: &Svn| svn.properties("a.txt").unwrap();
    assert_eq!(value(&svn)[0].value, "me");
    // The change waits for the next commit.
    let a = app.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!(a.item, lazy_svn::svn::Item::Modified);

    press(&mut app, KeyCode::Char('e'));
    edit_value(&mut app, "you\n");
    assert_eq!(value(&svn)[0].value, "you");

    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.message, None);
    assert!(property_names(&app).is_empty());
    assert!(value(&svn).is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.popup, None);
}

#[test]
fn the_browser_shows_properties_read_only() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.svn(&["propset", "-q", "svn:ignore", "*.o", "."]);
    f.svn(&["commit", "-q", "-m", "Ignore objects"]);

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('['));
    press(&mut app, KeyCode::Char('p'));
    assert_eq!(property_names(&app), ["svn:ignore"]);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(
        app.message,
        Some("Properties on the server are read-only here.".into())
    );
    assert_eq!(app.external, None);
    assert_eq!(property_names(&app), ["svn:ignore"]);
}

#[test]
fn a_checkout_finished_after_a_login_is_switched_to() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("late");
    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    // As if svn had asked for the login on the terminal and checked out there.
    app.checkout_target = Some(target.clone());
    common::run(
        elsewhere.path(),
        "svn",
        &["checkout", "-q", &f.url, target.to_str().unwrap()],
    );
    app.after_external();
    assert_eq!(app.svn.dir(), target.as_path());
    assert_eq!(app.checkout_target, None);
}

#[test]
fn shift_p_writes_a_patch_and_shift_f_applies_it_after_a_dry_run() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.write("b.txt", "b\n");
    f.svn(&["add", "-q", "a.txt", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a and b"]);
    f.write("a.txt", "a2\n");
    f.write("b.txt", "b2\n");
    let patch = f.wc.parent().unwrap().join("a.patch");

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    select(&mut app, "a.txt");
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Char('P'));
    let Some(lazy_svn::app::Popup::Patch { path, .. }) = &mut app.popup else {
        panic!("no patch popup");
    };
    *path = patch.display().to_string();
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.message,
        Some(format!("Patch written to {}.", patch.display()))
    );
    let written = std::fs::read_to_string(&patch).unwrap();
    assert!(written.contains("+a2"));
    assert!(!written.contains("b2"));

    f.svn(&["revert", "-q", "a.txt"]);
    app.reload();
    press(&mut app, KeyCode::Char('F'));
    let Some(lazy_svn::app::Popup::Patch { path, .. }) = &mut app.popup else {
        panic!("no patch popup");
    };
    *path = patch.display().to_string();
    press(&mut app, KeyCode::Enter);
    assert!(
        app.main.iter().any(|l| l.contains("a.txt")),
        "{:?}",
        app.main
    );
    assert_eq!(std::fs::read_to_string(f.wc.join("a.txt")).unwrap(), "a\n");
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert_eq!(
        std::fs::read_to_string(f.wc.join("a.txt")).unwrap(),
        "a2\n",
        "{:?}",
        app.command_lines()
    );
}

#[test]
fn s_stashes_the_local_changes_and_space_in_the_stash_puts_them_back() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    std::fs::write(f.wc.join("b.bin"), b"\0\x01bin").unwrap();
    f.svn(&["add", "-q", "a.txt", "b.bin"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.write("a.txt", "a2\n");
    std::fs::write(f.wc.join("b.bin"), b"\0\x02new").unwrap();
    f.write("new.txt", "n\n");
    f.svn(&["add", "-q", "new.txt"]);
    let state = tempfile::tempdir().unwrap();

    let mut app = App::new(Svn::new(&f.wc));
    app.state_dir = Some(state.path().to_path_buf());
    app.reload();
    press(&mut app, KeyCode::Char('s'));
    type_text(&mut app, "wip");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message.as_deref(), Some("Stashed as wip."));
    assert_eq!(std::fs::read_to_string(f.wc.join("a.txt")).unwrap(), "a\n");
    assert_eq!(std::fs::read(f.wc.join("b.bin")).unwrap(), b"\0\x01bin");
    assert!(!f.wc.join("new.txt").exists());
    assert!(app.files.is_empty(), "{:?}", app.files);
    assert_eq!(app.stashes.len(), 1);
    assert_eq!(app.stashes[0].name, "wip");

    press(&mut app, KeyCode::Char('5'));
    assert!(app.main.iter().any(|l| l.contains("+a2")), "{:?}", app.main);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(app.message, None);
    assert_eq!(std::fs::read_to_string(f.wc.join("a.txt")).unwrap(), "a2\n");
    assert_eq!(
        std::fs::read_to_string(f.wc.join("new.txt")).unwrap(),
        "n\n"
    );
    assert_eq!(std::fs::read(f.wc.join("b.bin")).unwrap(), b"\0\x02new");
    assert!(app.stashes.is_empty());
    let added = app.files.iter().find(|s| s.path == "new.txt").unwrap();
    assert_eq!(added.item, lazy_svn::svn::Item::Added);
}

#[test]
fn v_puts_files_into_a_changelist_and_c_on_its_header_commits_only_it() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.write("b.txt", "b\n");
    f.svn(&["add", "-q", "a.txt", "b.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a and b"]);
    f.write("a.txt", "a2\n");
    f.write("b.txt", "b2\n");

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    select(&mut app, "a.txt");
    press(&mut app, KeyCode::Char('v'));
    type_text(&mut app, "feat");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(
        app.file_rows(),
        vec![
            lazy_svn::app::FileRow::File(0),
            lazy_svn::app::FileRow::Changelist("feat".into()),
            lazy_svn::app::FileRow::File(1),
        ]
    );
    assert_eq!(app.files[1].path, "a.txt");
    app.file_selected = 1;
    press(&mut app, KeyCode::Char('c'));
    type_text(&mut app, "Change a");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    let left: Vec<&str> = app.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(left, vec!["b.txt"]);
    assert_eq!(app.files[0].changelist, None);
}

#[test]
fn shift_k_locks_a_file_that_needs_a_lock_and_gives_the_lock_back() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["propset", "-q", "svn:needs-lock", "*", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.svn(&["update", "-q"]);

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "a.txt");
    assert!(app.selected_file().unwrap().needs_lock);
    press(&mut app, KeyCode::Char('K'));
    type_text(&mut app, "editing");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    select(&mut app, "a.txt");
    let file = app.selected_file().unwrap();
    assert_eq!(file.lock.as_ref().unwrap().comment, "editing");
    assert!(!file.needs_lock);
    app.show_selected();
    assert!(
        app.main[0].starts_with("Locked by ") && app.main[0].ends_with(": editing"),
        "{:?}",
        app.main
    );

    press(&mut app, KeyCode::Char('K'));
    assert_eq!(app.message, None);
    select(&mut app, "a.txt");
    let file = app.selected_file().unwrap();
    assert_eq!(file.lock, None);
    assert!(file.needs_lock);
}

#[test]
fn a_moved_file_is_not_stashed() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.svn(&["move", "-q", "a.txt", "b.txt"]);
    let state = tempfile::tempdir().unwrap();

    let mut app = App::new(Svn::new(&f.wc));
    app.state_dir = Some(state.path().to_path_buf());
    app.reload();
    press(&mut app, KeyCode::Char('s'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.message.as_deref(),
        Some("Moved or copied files cannot be stashed: commit or revert them first.")
    );
    assert!(app.stashes.is_empty());
    assert!(f.wc.join("b.txt").exists());
}

#[test]
fn a_lock_held_by_someone_else_shows_its_owner_and_cannot_be_taken() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["propset", "-q", "svn:needs-lock", "*", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    f.svn(&["update", "-q"]);
    let other = f.wc.parent().unwrap().join("bob-wc");
    common::run(
        f.wc.parent().unwrap(),
        "svn",
        &["checkout", "-q", &f.url, other.to_str().unwrap()],
    );
    common::run(
        &other,
        "svn",
        &[
            "lock",
            "-q",
            "--username",
            "bob",
            "-m",
            "bob has it",
            "a.txt",
        ],
    );

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "a.txt");
    app.show_selected();
    assert_eq!(app.main[0], "Locked by bob: bob has it");
    press(&mut app, KeyCode::Char('K'));
    press(&mut app, KeyCode::Enter);
    assert!(app.message.is_some());
    select(&mut app, "a.txt");
    assert_eq!(app.selected_file().unwrap().lock, None);
}

#[test]
fn shift_d_lowers_and_raises_the_depth_of_a_folder() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    std::fs::create_dir(f.wc.join("sub")).unwrap();
    f.write("sub/x.txt", "x\n");
    f.svn(&["add", "-q", "sub"]);
    f.svn(&["commit", "-q", "-m", "Add sub"]);
    f.svn(&["update", "-q"]);

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('A'));
    select(&mut app, "sub");
    press(&mut app, KeyCode::Char('D'));
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('k'));
    }
    press(&mut app, KeyCode::Enter);
    let Some(lazy_svn::app::Popup::Confirm { question, .. }) = &app.popup else {
        panic!("no confirmation: {:?}", app.message);
    };
    assert!(question.starts_with("Lower sub from infinity to empty?"));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.message, None);
    assert!(!f.wc.join("sub/x.txt").exists());

    select(&mut app, "sub");
    press(&mut app, KeyCode::Char('D'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(app.popup, None);
    assert!(f.wc.join("sub/x.txt").exists());
}

#[test]
fn the_checkout_popup_checks_out_at_the_chosen_depth() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    std::fs::create_dir(f.wc.join("sub")).unwrap();
    f.write("sub/x.txt", "x\n");
    f.svn(&["add", "-q", "a.txt", "sub"]);
    f.svn(&["commit", "-q", "-m", "Add a and sub"]);
    let base = f.wc.canonicalize().unwrap().parent().unwrap().to_path_buf();

    let mut app = App::new(Svn::new(&f.wc));
    app.reload();
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, &f.url);
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "shallow");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(app.svn.dir(), base.join("shallow").as_path());
    assert!(base.join("shallow/a.txt").exists());
    assert!(!base.join("shallow/sub").exists());
}

#[test]
fn started_outside_a_working_copy_the_switch_popup_checks_one_out_there() {
    if !svn_available() {
        eprintln!("svn not installed, skipped");
        return;
    }
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.svn(&["add", "-q", "a.txt"]);
    f.svn(&["commit", "-q", "-m", "Add a"]);
    let outside = tempfile::tempdir().unwrap();
    let outside_path = outside.path().canonicalize().unwrap();

    let mut app = App::new(Svn::new(&outside_path));
    let Err(error) = app.svn.info() else {
        panic!("a working copy");
    };
    app.start_outside(&error.to_string());
    assert!(matches!(
        app.popup,
        Some(lazy_svn::app::Popup::Switch { .. })
    ));
    assert!(
        app.message
            .as_deref()
            .unwrap()
            .contains("is no working copy")
    );
    press(&mut app, KeyCode::Tab);
    match &app.popup {
        Some(lazy_svn::app::Popup::Checkout { target, .. }) => {
            assert_eq!(std::path::Path::new(target), outside_path.as_path())
        }
        other => panic!("no checkout popup: {other:?}"),
    }
    type_text(&mut app, &f.url);
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "wc2");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.message, None);
    assert_eq!(app.svn.dir(), outside_path.join("wc2").as_path());
    assert!(app.info.is_some());
}
