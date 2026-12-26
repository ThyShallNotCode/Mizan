//! The window's words: text the app shows names no section of the design, no decision id, no
//! command line and no crate (the project's rule: say it in plain words), and promises nothing
//! the window does not do. Every screen is read through the accessible tree, with the status
//! message, the Setup error and the Review help, in the demo and in real exams whose core text
//! names the command line's way: a key inferred from the sheets, a key read from key sheets
//! and not confirmed yet, a probable mis-key, CLO mappings that differ between versions, a key
//! cell given what it cannot take. What fails says what happened and what to do in words (an
//! exam a newer version saved, a file that cannot be read, New exam without an exams folder),
//! and the Scan screen and the parallel run name what the engine did as a person would. The
//! markup says the exam's folder, never the project. Its shortcuts are written as the system
//! running it writes them: "Ctrl+D" on Windows and Linux, "⌘D" on a Mac, each checked on every
//! system. The reasons the Mac app gives when macOS asks whether it may read files (its
//! Info.plist) are in plain words too, checked on every system. Synthetic data only.

mod support;

use i_slint_backend_testing::{AccessibleRole, ElementQuery};
use omr_app::ExamProject;
use shell_slint::app_backend::AppBackend;
use shell_slint::backend::{Backend, ExamId, ItemId, Lane, RemarkRequest};
use shell_slint::bind::Shell;
use shell_slint::demo::DemoBackend;
use shell_slint::host::Prefs;
use shell_slint::platform::Platform;
use shell_slint::screenshot;
use shell_slint::ui::{
    App, AppWindow, Page, RemarkVM, ResultsVM, ReviewVM, ScanVM, SetupVM, Shortcuts, Theme, Tone,
};
use shell_slint::words::technical;
use slint::platform::Key;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use support::a11::{all_texts, click, one, settle, special, type_text, undo_label, with_prefix};
use support::harness::{FakeHost, harness, held_spawner};
use support::synthetic_exam::{self as synth, MIDTERM};
use support::synthetic_remark as remark;

/// Every screen, by the label of its tab in the navigation rail.
const PAGES: [(Page, &str); 7] = [
    (Page::Exams, "Exams"),
    (Page::Setup, "Setup"),
    (Page::Scan, "Scan"),
    (Page::Review, "Review"),
    (Page::Results, "Results"),
    (Page::Outcomes, "Outcomes"),
    (Page::Settings, "Settings"),
];

/// Everything the window shows now: its accessible texts, the status message, the Setup error
/// and the Review help.
fn shown(ui: &AppWindow) -> Vec<String> {
    let mut texts = all_texts(ui);
    texts.push(ui.global::<App>().get_message().to_string());
    texts.push(ui.global::<SetupVM>().get_error().to_string());
    texts.push(ui.global::<ReviewVM>().get_help_text().to_string());
    texts
}

fn assert_plain(ui: &AppWindow, screen: &str) {
    for t in shown(ui) {
        if let Some(what) = technical(&t) {
            panic!("{screen} shows {what}: {t:?}");
        }
    }
}

fn assert_plain_text(t: &str, what: &str) {
    if let Some(found) = technical(t) {
        panic!("{what} shows {found}: {t:?}");
    }
}

/// The status line, once the window has settled (a command that reads or writes files runs on
/// the window's next turn).
fn message(ui: &AppWindow) -> String {
    settle();
    ui.global::<App>().get_message().to_string()
}

/// Opens the screen `name` with a click on its tab in the navigation rail (a tab may carry a
/// count after its name: "Review, 3 open").
fn open(ui: &AppWindow, page: Page, name: &str) {
    let tabs: Vec<_> = with_prefix(ui, name)
        .into_iter()
        .filter(|(l, e)| {
            e.accessible_role() == Some(AccessibleRole::Tab)
                && (l == name || l.starts_with(&format!("{name},")))
        })
        .collect();
    assert_eq!(
        tabs.len(),
        1,
        "one tab {name:?}: {:?}",
        tabs.iter().map(|t| &t.0).collect::<Vec<_>>()
    );
    click(ui, &tabs[0].1);
    assert_eq!(ui.global::<App>().get_page(), page, "{name}");
}

/// Every screen, and every lane of Review.
fn walk(shell: &Shell, ui: &AppWindow, exam: &str) {
    for (p, name) in PAGES {
        open(ui, p, name);
        assert_plain(ui, &format!("{exam}: {p:?}"));
    }
    open(ui, Page::Review, "Review");
    for lane in Lane::ALL {
        shell.set_lane(lane);
        assert_plain(ui, &format!("{exam}: Review, {lane:?}"));
    }
}

/// The demo, on every screen and after the buttons only the demo has: the rail's mark, the
/// status line and the demo's own messages say how to open real exams in words, never as a
/// command line, and never point to a step the demo does not offer. A decision undone is said
/// in words too.
#[test]
fn the_demo_says_everything_in_plain_words() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    walk(&shell, &ui, "demo");
    let engine = ui.global::<App>().get_engine().to_string();
    assert!(engine.starts_with("Mizan "), "{engine}");
    // the demo's own buttons answer in words
    for (page, name, button) in [
        (Page::Exams, "Exams", "New exam"),
        (Page::Scan, "Scan", "Rescan pull list"),
        (Page::Review, "Review", "Filter the queue"),
        (Page::Results, "Results", "What-if preview"),
    ] {
        open(&ui, page, name);
        click(&ui, &one(&ui, button));
        assert_plain(&ui, &format!("demo: {button}"));
    }
    let what_if = message(&ui);
    assert!(
        what_if.starts_with("What-if preview: not in the desktop app yet;"),
        "{what_if}"
    );
    // a decision undone says so in words, not in the audit log's
    shell.set_lane(Lane::Marks);
    open(&ui, Page::Review, "Review");
    let accept = format!("Accept {}", ui.global::<ReviewVM>().get_suggestion_word());
    click(&ui, &one(&ui, &accept));
    click(&ui, &one(&ui, &undo_label()));
    assert_eq!(message(&ui), "Undone: the item is open again");
    assert_plain(&ui, "demo: undo");
    // what the demo refuses says how to leave it, in words: it cannot open an exams folder
    let exam = ExamId(shell_slint::demo::CS211.into());
    let mut d = demo.borrow_mut();
    let file = Path::new("x.csv");
    let refusals = [
        d.release(&exam).unwrap_err(),
        d.export(&exam).unwrap_err(),
        d.export_blackboard(&exam, None).unwrap_err(),
        d.set_operator("Dr. A").unwrap_err(),
        d.add_scans(&exam, &[]).unwrap_err(),
        d.open_workspace(Path::new("x")).unwrap_err(),
        d.replace_key(&exam, file).unwrap_err(),
        d.approve_mappings(&exam).unwrap_err(),
        d.replace_clos(&exam, file).unwrap_err(),
        d.read_key_sheets(&exam, &[]).unwrap_err(),
        d.confirm_key_sheets(&exam, None, &[]).unwrap_err(),
        d.read_remark_import(Some(&exam), &RemarkRequest::default())
            .unwrap_err(),
        d.apply_remark_import(&exam).unwrap_err(),
        d.compare_remark(&exam, &RemarkRequest::default())
            .unwrap_err(),
        d.queue_parallel_differences(&exam).unwrap_err(),
        d.save_parallel_run(&exam, Path::new("x")).unwrap_err(),
    ];
    for e in refusals {
        let e = e.to_string();
        assert_plain_text(&e, "a demo refusal");
        assert!(e.contains("start Mizan again"), "{e}");
    }
    assert_plain_text(
        &d.create_exam_blocker().unwrap_or_default(),
        "the demo's New exam",
    );
}

/// How `t` says a count as no one writes it, if it does: a noun for one or many ("2 row(s)"), or
/// a count of one with its noun for many ("1 findings", "1 items", "1 more codes").
fn miscounted(t: &str) -> Option<String> {
    if t.contains("(s)") {
        return Some("a noun for one or many".into());
    }
    for many in ["findings", "items", "more codes"] {
        for space in [' ', '\u{a0}'] {
            let said = format!("1{space}{many}");
            for (i, _) in t.match_indices(&said) {
                let starts = t[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '.' || c == ','));
                let ends = t[i + said.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric());
                if starts && ends {
                    return Some(format!("1 {many}"));
                }
            }
        }
    }
    None
}

fn assert_counted(ui: &AppWindow, screen: &str) {
    assert_counted_in(&shown(ui), screen);
}

fn assert_counted_in(texts: &[String], screen: &str) {
    for t in texts {
        if let Some(how) = miscounted(t) {
            panic!("{screen} says {how}: {t:?}");
        }
    }
}

/// The demo says each count with its noun for one or for many, as the count asks, on every
/// screen as the screenshots stage it and in every lane of Review: never "(s)", and never a
/// count of one with a noun for many (a group of one in the review queue has "1 item").
#[test]
fn the_demo_says_each_count_in_words() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    for shot in screenshot::SHOTS {
        screenshot::stage(&shell, &demo, shot);
        assert_counted(&ui, &format!("demo: {}", shot.name));
    }
    for lane in Lane::ALL {
        shell.navigate(Page::Review);
        shell.set_lane(lane);
        assert_counted(&ui, &format!("demo: Review, {lane:?}"));
    }
    // a group of one item, on show: its header counts it in the singular
    let exam = ExamId(shell_slint::demo::CS211.into());
    let (lane, item) = Lane::ALL
        .into_iter()
        .find_map(|lane| {
            let q = demo.borrow().review_queue(&exam, lane);
            q.groups
                .iter()
                .find(|g| g.items.len() == 1)
                .map(|g| (lane, g.items[0].id))
        })
        .expect("the demo has a group of one item");
    shell.select_exam(&exam);
    shell.navigate(Page::Review);
    shell.set_lane(lane);
    shell.select_item(Some(item));
    assert_counted(&ui, "demo: a group of one item");
    assert!(
        all_texts(&ui).iter().any(|t| t.ends_with(", 1 item")),
        "{:?}",
        all_texts(&ui)
    );
}

/// Setup says a count of one in the singular and any other in the plural: "1 finding before the
/// key is published", a CLO with "1 item", "1 imported mapping row needs review".
#[test]
fn setup_says_a_count_of_one_in_the_singular() {
    use slint::{ModelRc, VecModel};
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let setup = screenshot::SHOTS
        .iter()
        .find(|s| s.page == Page::Setup)
        .expect("a Setup shot");
    screenshot::stage(&shell, &demo, setup);
    let su = ui.global::<SetupVM>();
    let lint = su.get_lints().row_data(0).expect("the demo has findings");
    let clos = su.get_clos();
    let clo = clos.row_data(0).expect("the demo has CLOs");
    for n in [1, 2] {
        su.set_lints(ModelRc::new(VecModel::from(vec![lint.clone(); n])));
        let mut one_clo = clo.clone();
        one_clo.items = n as i32;
        clos.set_row_data(0, one_clo);
        su.set_mappings_proposed(n as i32);
        let texts = shown(&ui);
        let (findings, items, rows) = if n == 1 {
            (
                "1 finding before the key is published",
                " · 1 item",
                "1 imported mapping row needs review",
            )
        } else {
            (
                "2 findings before the key is published",
                " · 2 items",
                "2 imported mapping rows need review",
            )
        };
        assert!(texts.iter().any(|t| t == findings), "{findings}: {texts:?}");
        assert!(
            texts.iter().any(|t| t.ends_with(items)),
            "{items}: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.starts_with(rows)),
            "{rows}: {texts:?}"
        );
        assert_counted(&ui, &format!("Setup, {n} of each"));
    }
}

/// An exam graded without a key (the key is inferred): the release reason, the Setup findings
/// and the status line name Setup's Replace key…, not the command that replaces a key.
#[test]
fn an_inferred_key_is_said_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&synth::BARE, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    h.ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    walk(&h.shell, &h.ui, "inferred key");
    let r = h.app.borrow().results(&h.exam).expect("results");
    let why = r.release_blocked.expect("an inferred key blocks release");
    assert!(why.contains("Replace key…"), "{why}");
    assert_plain_text(&why, "the release reason");
}

/// An exam graded with the instructor's key sheets and not confirmed yet: the Setup findings,
/// the key-sheet summary, a key typed into the grid and a batch of scans added say where in
/// this window the key is confirmed (Setup, Key from answer sheets), never the command line.
#[test]
fn a_key_from_key_sheets_is_said_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    let built = synth::build_with_key_sheets(&spec, dir.path());
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::project(&built.exam_dir, "principal:words").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 2400.0));
    walk(&h.shell, ui, "key sheets");
    open(ui, Page::Setup, "Setup");
    let lints = h.app.borrow().exam_setup(&h.exam).expect("setup").lints;
    assert!(
        lints
            .iter()
            .any(|l| l.message.contains("Key from answer sheets")),
        "{lints:?}"
    );
    let sum = h.app.borrow().key_sheets(&h.exam).expect("key sheets");
    for (v, from) in &sum.other_versions {
        assert_plain_text(from, &format!("version {v}'s key"));
    }
    // the grid, with its Checks card, in place of the key-sheet summary Setup opens on
    click(ui, &one(ui, "Key and CLO mapping"));
    assert_plain(ui, "Setup's grid while the key sheets wait");
    // a key cell clicked (it steps to the next letter) and typed into while the key waits:
    // refused where it is confirmed, without the typing hint of a refused entry
    let cell = one(ui, "Q01 version A key");
    click(ui, &cell);
    for m in [message(ui), {
        type_text(ui, "b");
        message(ui)
    }] {
        assert!(m.contains("Key from answer sheets"), "{m}");
        assert!(!m.contains("Type an answer letter"), "{m}");
        assert_plain_text(&m, "a key typed while the key sheets wait");
    }
    // a batch of scans is refused at once, in words, before the exam is handed to a worker
    let scans = dir.path().join("more");
    std::fs::create_dir_all(&scans).expect("dir");
    let e = h
        .app
        .borrow_mut()
        .add_scans(&h.exam, &[scans])
        .expect_err("the key waits for its confirmation");
    let e = e.to_string();
    assert!(
        e.contains("waits for your confirmation") && e.contains("Key from answer sheets"),
        "{e}"
    );
    assert_plain_text(&e, "scans added while the key sheets wait");
    // other key sheets too, before they are read: their run would refuse them only after every
    // row had been checked
    let e = h
        .app
        .borrow_mut()
        .read_key_sheets(&h.exam, &[dir.path().join("more")])
        .expect_err("the key waits for its confirmation");
    let e = e.to_string();
    assert!(
        e.contains("waits for your confirmation") && e.contains("Key from answer sheets"),
        "{e}"
    );
    assert_plain_text(&e, "key sheets read while the exam's own wait");
    // and once a key file has replaced the exam's own: more of them would never be used
    let file = dir.path().join("key.csv");
    let mut key = "question,A,B\n".to_string();
    for q in 0..synth::QUESTIONS {
        let answer = |form| char::from(b'A' + synth::key(&spec, form, q));
        key.push_str(&format!("{},{},{}\n", q + 1, answer(0), answer(1)));
    }
    std::fs::write(&file, key).expect("write");
    h.app
        .borrow_mut()
        .replace_key(&h.exam, &file)
        .expect("the key file");
    let e = h
        .app
        .borrow_mut()
        .read_key_sheets(&h.exam, &[dir.path().join("more")])
        .expect_err("a key file replaced the key sheets");
    let e = e.to_string();
    assert!(e.starts_with("A key file replaced"), "{e}");
    assert_plain_text(
        &e,
        "key sheets read once a key file replaced the exam's own",
    );
    assert!(h.app.borrow().exam_setup(&h.exam).is_some(), "still open");
}

/// A key read from key sheets says what each waiting row asks in the words of the row's
/// buttons (Accept A|C, Void), never in a key file's notation (A|C, *), and a screen reader
/// hears it with the row. Each key sheet says how it lined up in words: on how many of the
/// sheet's printed bubbles, without the figures of the fit.
#[test]
fn a_key_sheet_row_says_its_choices_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    let built = synth::build_with_key_sheets(&spec, dir.path());
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::project(&built.exam_dir, "principal:words").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    open(ui, Page::Setup, "Setup");
    let rows = with_prefix(ui, "Question 2 version A");
    assert_eq!(
        rows.len(),
        1,
        "{:?}",
        rows.iter().map(|(l, _)| l).collect::<Vec<_>>()
    );
    let detail = |q: &str| {
        ui.global::<SetupVM>()
            .get_ks_rows()
            .iter()
            .find(|r| r.q.as_str() == q)
            .unwrap_or_else(|| panic!("no row {q}"))
            .detail
            .to_string()
    };
    let several = detail("Q02");
    assert!(
        several.contains("accept every marked option") && !several.contains("(A|C)"),
        "{several}"
    );
    let blank = detail("Q05");
    assert!(
        blank.contains("void the question") && !blank.contains("(*)"),
        "{blank}"
    );
    let heard = rows[0].1.accessible_description().unwrap_or_default();
    assert!(heard.contains("choose the answer"), "{heard}");
    let texts = shown(ui);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("lined up on ") && t.ends_with(" printed bubbles")),
        "{texts:?}"
    );
    for t in &texts {
        let rms = t.split(|c: char| !c.is_alphanumeric()).any(|w| w == "rms");
        assert!(!rms && !t.contains(", scale "), "{t}");
    }
}

/// A key cell takes one key press: an answer letter, * or Delete. What it cannot take (a
/// letter the exam does not use, an AND key) is refused with that, and two accepted answers
/// are pointed to a key file: never the core's remedy, which writes a key file's entries. The
/// refusal says "answer letter", as the markup does: a Mac user reads "option letter" or
/// "option key" as the Option key (⌥). A question or a version the exam does not have is said
/// as such.
#[test]
fn a_key_cell_refusal_says_what_the_cell_takes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let mut app = AppBackend::project(&built.project, "principal:words").expect("open");
    let exam = app.default_exam().expect("exam");
    for typed in ["Z", "+"] {
        let e = app
            .set_key(&exam, 0, 1, typed)
            .expect_err("a key cell takes one answer letter")
            .to_string();
        assert!(
            e.contains("Type an answer letter") && e.contains("Replace key…"),
            "{e}"
        );
        for promise in ["several accepted letters", "write A|C", "write one letter"] {
            assert!(!e.contains(promise), "{typed}: {e}");
        }
        let lower = e.to_lowercase();
        for words in ["option key", "option letter"] {
            assert!(
                !lower.contains(words),
                "{typed}: says {words:?}, which a Mac reads as its Option key: {e}"
            );
        }
        assert_plain_text(&e, "a refused key cell");
    }
    // a question or a version the exam does not have: said as such, on its own, never as an
    // item resolved elsewhere
    for (version, question, says) in [
        (0, 99, "no question 99 in version A"),
        (5, 1, "no version 6 in this exam: its versions are A, B"),
    ] {
        let e = app
            .set_key(&exam, version, question, "A")
            .expect_err("no such key entry")
            .to_string();
        assert_eq!(e, says);
        assert_plain_text(&e, "a key entry the exam does not have");
    }
}

/// Keeping the key of a probable mis-key needs a reason and a note whatever the reason (the
/// core refuses it otherwise): in the window the item asks why the key is kept, waits for a
/// reason and then for the note, and only then acknowledges; its detail names the decisions
/// in words.
#[test]
fn keeping_a_probable_mis_key_asks_for_a_reason_and_a_note() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    // version A's key is made wrong on the question where a distractor most tells the weaker
    // half of the class from the stronger: a probable mis-key (SCO-001)
    let mut p = ExamProject::open(&built.project, "principal:words").expect("open");
    give_key(&mut p, Some(miskeyed(&MIDTERM)));
    p.close().expect("close");
    let app = AppBackend::project(&built.project, "principal:words").expect("open");
    let exam = app.default_exam().expect("exam");
    let flagged: Vec<u64> = app
        .with_project(&exam, |p| {
            p.session
                .review
                .items
                .iter()
                .filter(|i| i.flag.is_some() && i.is_open())
                .map(|i| i.id)
                .collect()
        })
        .expect("project");
    assert!(!flagged.is_empty(), "the planted mis-key is flagged");
    for &id in &flagged {
        let it = app.review_item(&exam, ItemId(id)).expect("the item");
        assert!(!it.reasons.is_empty(), "{}", it.code);
        assert_eq!(
            it.reasons_needing_note, it.reasons,
            "every reason to keep the key needs a note"
        );
        assert_plain_text(&it.summary, "a probable mis-key");
        if let Some(n) = &it.notice {
            for (k, x) in &n.lines {
                assert_plain_text(x, k);
            }
        }
    }
    // in the window
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let id = ItemId(flagged[0]);
    let lane = Lane::ALL
        .into_iter()
        .find(|&l| {
            h.app
                .borrow()
                .review_queue(&h.exam, l)
                .groups
                .iter()
                .any(|g| g.items.iter().any(|i| i.id == id))
        })
        .expect("the flagged item is queued");
    open(ui, Page::Review, "Review");
    h.shell.set_lane(lane);
    h.shell.select_item(Some(id));
    assert!(
        all_texts(ui).iter().any(|t| t == "WHY KEEP THE KEY?"),
        "the item asks why the key is kept"
    );
    assert_eq!(one(ui, "Choose a reason").accessible_enabled(), Some(false));
    let chips = with_prefix(ui, "Reason: ");
    assert!(!chips.is_empty(), "a reason to choose");
    let reason = chips[0].0.clone();
    // a reason chosen and taken back (a chip clicked twice): Enter asks for one
    click(ui, &one(ui, &reason));
    click(ui, &one(ui, &reason));
    special(ui, Key::Return);
    assert!(
        message(ui).contains("Keeping the key needs a reason and a note"),
        "{}",
        message(ui)
    );
    click(ui, &one(ui, &reason));
    assert_eq!(
        one(ui, "Write why in the note").accessible_enabled(),
        Some(false)
    );
    special(ui, Key::Return);
    assert!(message(ui).contains("needs a note"), "{}", message(ui));
    one(ui, "Reviewer note (personal data, PDPL)")
        .set_accessible_value("checked with the instructor: the key is right");
    click(ui, &one(ui, "Acknowledge"));
    let open_now = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            p.session.review.item(id.0).map(|i| i.is_open())
        })
        .expect("project");
    assert_eq!(open_now, Some(false), "{}", message(ui));
    let last = h
        .app
        .borrow()
        .review_history(&h.exam)
        .pop()
        .expect("recorded");
    assert!(last.reason.is_some(), "{last:?}");
    assert_plain(ui, "Review after keeping the key");
}

/// The decision to keep a key is undone after a key file has corrected that entry: the question
/// does not come back, and the window says so. It said that the item was open again.
#[test]
fn undoing_a_decision_about_a_key_that_has_changed_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let mut p = ExamProject::open(&built.project, "principal:words").expect("open");
    let wrong = miskeyed(&MIDTERM);
    give_key(&mut p, Some(wrong));
    let flagged = |i: &&omr_app::ReviewItem| i.flag.is_some() && i.question == Some(wrong.0);
    let id = p
        .session
        .review
        .items
        .iter()
        .find(flagged)
        .expect("item")
        .id;
    let keep = omr_app::Action::Resolve {
        decision: omr_app::Decision::Acknowledge,
        accepted_suggestion: false,
        note: String::new(),
    };
    let why = omr_app::review::ReviewReason::with_note("ADJUDICATION", "checked");
    p.apply_with_reason(id, keep, Some(why)).expect("kept");
    give_key(&mut p, None);
    p.close().expect("close");
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    open(&h.ui, Page::Review, "Review");
    click(&h.ui, &one(&h.ui, &undo_label()));
    let said = message(&h.ui);
    assert!(said.contains("so the question is not open now"), "{said}");
    assert_plain(&h.ui, "Review after the undo");
}

/// Gives the midterm its key as a file and judges the flags. `wrong`: the question of version A
/// (0-based) that is keyed wrong, and with what.
fn give_key(p: &mut ExamProject, wrong: Option<(u16, u8)>) {
    let mut key = "question,A,B\n".to_string();
    for k in 0..synth::QUESTIONS {
        let a = wrong.filter(|w| w.0 == k);
        let a = a.map_or_else(|| synth::key(&MIDTERM, 0, k), |w| w.1);
        key.push_str(&format!(
            "{},{},{}\n",
            k + 1,
            char::from(b'A' + a),
            char::from(b'A' + synth::key(&MIDTERM, 1, k))
        ));
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("key.csv");
    std::fs::write(&file, key).expect("write");
    let kf = omr_app::define::read_key_path_full(&file, &p.session.definition).expect("key file");
    p.replace_key_points(kf.forms, None, None)
        .expect("key replaced");
    p.judge_flags().expect("flags judged");
}

/// The question of version A (0-based, not the planted one) and the distractor whose choosers
/// are most the weaker half of the class: keyed so, the key discriminates against the class.
fn miskeyed(spec: &synth::Spec) -> (u16, u8) {
    let sheets: Vec<synth::SheetTruth> = (0..spec.sheets)
        .map(|k| synth::sheet_truth(spec, k))
        .collect();
    let score = |t: &synth::SheetTruth| {
        (0..synth::QUESTIONS)
            .filter(|&q| t.answers[usize::from(q)] == Some(synth::key(spec, t.form, q)))
            .count()
    };
    let mut a: Vec<(usize, &synth::SheetTruth)> = sheets
        .iter()
        .filter(|t| t.form == 0)
        .map(|t| (score(t), t))
        .collect();
    a.sort_by_key(|(s, _)| *s);
    let half = a.len() / 2;
    let mut best = (0, 0, i64::MIN);
    for q in (0..synth::QUESTIONS).filter(|&q| q != synth::MISKEY_Q) {
        for d in (0..synth::OPTIONS).filter(|&d| d != synth::key(spec, 0, q)) {
            let chose = |t: &synth::SheetTruth| i64::from(t.answers[usize::from(q)] == Some(d));
            let low: i64 = a[..half].iter().map(|(_, t)| chose(t)).sum();
            let high: i64 = a[half..].iter().map(|(_, t)| chose(t)).sum();
            if low - high > best.2 {
                best = (q, d, low - high);
            }
        }
    }
    (best.0, best.1)
}

/// CLO mappings that differ between versions (one cell stands for several rows): a weight or a
/// note typed into the grid is refused in words, with Setup's Replace CLOs as the way. A CLO
/// file that cannot be read is said in words too, a folder given as one as a folder.
#[test]
fn a_per_version_mapping_cell_is_refused_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(
        &synth::Spec {
            sheets: 12,
            ..MIDTERM
        },
        dir.path(),
    );
    let clo = dir.path().join("clo-per-version.csv");
    std::fs::write(
        &clo,
        "clo,domain,title,plo,questions,weight,note,form\n\
         CLO1,K,Describe the basic data structures,K1,1-15,1,,A\n\
         CLO1,K,Describe the basic data structures,K1,16-30,1,,B\n\
         CLO2,S,Analyse the cost of an algorithm,S1,16-30,1,,A\n\
         CLO2,S,Analyse the cost of an algorithm,S1,1-15,1,,B\n",
    )
    .expect("write");
    let mut app = AppBackend::project(&built.project, "principal:words").expect("open");
    let exam = app.default_exam().expect("exam");
    app.replace_clos(&exam, &clo).expect("per-version rows");
    assert!(
        app.with_project(&exam, |p| p.session.definition.has_form_mapping())
            .expect("project")
    );
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    open(ui, Page::Setup, "Setup");
    let weights = |h: &support::harness::Harness| {
        h.app
            .borrow()
            .exam_setup(&h.exam)
            .expect("setup")
            .mapping
            .iter()
            .map(|r| r.cells.iter().map(|c| (c.weight, c.note.clone())).collect())
            .collect::<Vec<Vec<_>>>()
    };
    let before = weights(&h);
    // a weight typed into a cell
    click(ui, &one(ui, "Q01 CLO1 weight"));
    type_text(ui, "0.5");
    special(ui, Key::Return);
    // a note given to the cell in the editor beside the grid
    let note = with_prefix(ui, "Note of Q");
    assert_eq!(note.len(), 1, "the cell's note");
    let typed = message(ui);
    note[0].1.set_accessible_value("asked twice");
    for m in [typed, message(ui)] {
        assert!(
            m.contains("Replace CLOs") && !m.contains("weight above 0"),
            "{m}"
        );
        assert_plain_text(&m, "a mapping cell edit");
    }
    assert_eq!(weights(&h), before, "nothing changed");
    assert_plain(ui, "Setup after a refused cell");
    // a CLO file that cannot be read is said without the system's error number
    let missing = dir.path().join("no-such-clo.csv");
    let e = h
        .app
        .borrow_mut()
        .replace_clos(&h.exam, &missing)
        .expect_err("no such file")
        .to_string();
    assert!(
        e.contains("could not be read") && e.contains("check the path of the CLO file"),
        "{e}"
    );
    assert!(!e.contains("(os error"), "{e}");
    // a folder given as the CLO file is said as a folder on every system
    let folder = dir.path().join("clo-folder");
    std::fs::create_dir(&folder).expect("folder");
    let e = h
        .app
        .borrow_mut()
        .replace_clos(&h.exam, &folder)
        .expect_err("a folder")
        .to_string();
    assert!(
        e.contains("could not be read: a folder, not a file; check the path of the CLO file"),
        "{e}"
    );
    for never in ["Access is denied", "Is a directory", "(os error"] {
        assert!(!e.contains(never), "{never}: {e}");
    }
}

/// The Scan screen of a graded exam says how its pages were read in words: the kind of scans
/// (never the engine's name for it), the whole run's time and each step of it, the pages that
/// could not be graded, and the workers the status bar names.
#[test]
fn the_scan_screen_says_how_the_pages_were_read_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&synth::BARE, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    open(ui, Page::Scan, "Scan");
    assert_plain(ui, "Scan");
    let sc = ui.global::<ScanVM>();
    // the synthetic sheets are greyscale JPEG files at 200 dpi
    assert_eq!(sc.get_device(), "200 dpi · greyscale scan");
    let activity: Vec<String> = sc.get_activity().iter().map(|a| a.to_string()).collect();
    let workers = format!("· {} workers", sc.get_workers());
    assert!(activity[0].ends_with(&workers), "{workers}: {activity:?}");
    // the whole run, then each step of it with its time
    assert!(
        activity[1].starts_with("graded in ")
            && activity[1].ends_with(" ms (files read to results saved; exports left out)"),
        "{activity:?}"
    );
    let steps: Vec<&str> = activity
        .iter()
        .filter_map(|a| a.strip_suffix(" ms"))
        .filter_map(|a| a.trim_end().rsplit_once(' '))
        .map(|(step, _)| step.trim_end())
        .collect();
    assert_eq!(
        steps,
        [
            "files read",
            "pages read",
            "marks decided",
            "students matched",
            "scored",
            "saved"
        ],
        "{activity:?}"
    );
    let stages: Vec<String> = sc
        .get_stages()
        .iter()
        .map(|s| s.label.to_string())
        .collect();
    assert!(stages.iter().any(|s| s == "Not graded"), "{stages:?}");
}

/// A page scanned in portrait, which the engine read turned, is said in the Scan log in words:
/// "portrait, read turned 90° counter-clockwise", never "ccw" or "cw".
#[test]
fn the_scan_log_says_which_way_a_page_was_turned_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        folder: "turned",
        ..MIDTERM
    };
    // the last sheet comes on day two, scanned in portrait
    let built = synth::build_in_two_batches(&spec, dir.path(), 5);
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    let ui = &h.ui;
    open(ui, Page::Scan, "Scan");
    let activity: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|a| a.to_string())
        .collect();
    let turned: Vec<&String> = activity.iter().filter(|a| a.contains("90°")).collect();
    assert_eq!(turned.len(), 1, "{activity:?}");
    let words: Vec<&str> = turned[0].split(|c: char| !c.is_alphanumeric()).collect();
    assert!(
        !words.contains(&"ccw") && !words.contains(&"cw"),
        "{}",
        turned[0]
    );
    assert!(turned[0].ends_with("clockwise"), "{}", turned[0]);
}

/// A key sheet named as one is said so in the Scan log, in the words Setup's Key sheets card
/// uses: "named as a key sheet", never a bare "named".
#[test]
fn the_scan_log_says_a_key_sheet_was_named_as_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    let built = synth::build_with_key_sheets(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    let ui = &h.ui;
    open(ui, Page::Scan, "Scan");
    let activity: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|a| a.to_string())
        .collect();
    let keys: Vec<&String> = activity.iter().filter(|a| a.starts_with("KEY ")).collect();
    assert!(!keys.is_empty(), "{activity:?}");
    for k in keys {
        assert!(k.contains(" · named as a key sheet · "), "{k}");
    }
    assert!(
        activity.iter().all(|a| !a.contains(" · named · ")),
        "{activity:?}"
    );
}

/// The catalogue codes `t` names ("CAP-011", "REG-002"): three capitals, a hyphen and three
/// digits.
fn codes_in(t: &str) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    c.windows(7)
        .filter(|w| {
            w[..3].iter().all(char::is_ascii_uppercase)
                && w[3] == '-'
                && w[4..].iter().all(char::is_ascii_digit)
        })
        .map(|w| w.iter().collect())
        .collect()
}

/// What the Scan screen says in words, once settled: the batch, its source, device and state,
/// the captions of its four tiles, the steps of its pipeline, the lines of its reconciliation
/// and the note of Add scans. Its chips name codes (the codes column, the sheets, the
/// reconciliation's code), and so does its log, line by line: they are left out.
fn scan_words(ui: &AppWindow) -> Vec<String> {
    settle();
    let sc = ui.global::<ScanVM>();
    let mut words: Vec<String> = [
        sc.get_empty_text(),
        sc.get_batch_label(),
        sc.get_source(),
        sc.get_device(),
        sc.get_state_text(),
        sc.get_pages_caption(),
        sc.get_auto_caption(),
        sc.get_first_caption(),
        sc.get_remaining_caption(),
        sc.get_add_note(),
    ]
    .iter()
    .map(|t| t.to_string())
    .collect();
    for kv in sc.get_stages().iter().chain(sc.get_recon().iter()) {
        words.push(format!("{}: {}", kv.label, kv.value));
    }
    words
}

fn assert_no_code_in_scan_words(ui: &AppWindow, what: &str) {
    for t in scan_words(ui) {
        let codes = codes_in(&t);
        assert!(codes.is_empty(), "{what}: {t:?} names {codes:?}");
    }
}

/// The demo's Scan screen names a catalogue code only in its chips and its log, in the batch
/// being read and in the batch complete: beside its COL-005 chip, the reconciliation says the
/// duplicates ignored and the blank backs dropped in words. The notice of that code in Review,
/// opened from the codes column, counts the duplicates without a code too.
#[test]
fn the_demo_scan_screen_names_codes_only_in_its_chips() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    for exam in [shell_slint::demo::MATH101, shell_slint::demo::CS211] {
        shell.select_exam(&ExamId(exam.into()));
        open(&ui, Page::Scan, "Scan");
        assert_no_code_in_scan_words(&ui, exam);
        assert_eq!(ui.global::<ScanVM>().get_recon_code(), "COL-005", "{exam}");
    }
    shell.select_exam(&ExamId(shell_slint::demo::MATH101.into()));
    let labels: Vec<String> = ui
        .global::<ScanVM>()
        .get_recon()
        .iter()
        .map(|kv| kv.label.to_string())
        .collect();
    for line in ["Duplicates ignored", "Blank backs dropped"] {
        assert!(labels.iter().any(|l| l == line), "{line}: {labels:?}");
    }
    // the batch count's notice, opened from the codes column of the batch complete
    shell.select_exam(&ExamId(shell_slint::demo::CS211.into()));
    let row = with_prefix(&ui, "COL-005 ");
    assert_eq!(
        row.len(),
        1,
        "{:?}",
        row.iter().map(|r| &r.0).collect::<Vec<_>>()
    );
    click(&ui, &row[0].1);
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    let lines: Vec<(String, String)> = ui
        .global::<ReviewVM>()
        .get_notice_lines()
        .iter()
        .map(|kv| (kv.label.to_string(), kv.value.to_string()))
        .collect();
    assert!(
        lines.contains(&("Duplicates ignored".into(), "1".into())),
        "{lines:?}"
    );
    for (label, value) in &lines {
        assert!(
            codes_in(label).is_empty() && codes_in(value).is_empty(),
            "{lines:?}"
        );
    }
}

/// A real exam's Scan screen names a catalogue code only in its chips and its log, as the
/// screenshots stage it: the default exam (a quiz graded in two batches, the second with a page
/// scanned turned and a blank back), with Add scans open, and an exam graded with its key
/// sheets.
#[test]
fn a_real_scan_screen_names_codes_only_in_its_chips() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let quiz = synth::Spec {
        sheets: 6,
        folder: "two-batch-quiz",
        ..synth::BARE
    };
    synth::build_in_two_batches(&quiz, &ws, 3);
    let final_spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    synth::build_with_key_sheets(&final_spec, &ws);
    let h = harness(AppBackend::workspace(&ws, "principal:words"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let shots: Vec<screenshot::Shot> = screenshot::real_shots(&*h.app.borrow())
        .into_iter()
        .filter(|s| s.page == Page::Scan)
        .collect();
    let names: Vec<&str> = shots.iter().map(|s| s.name).collect();
    assert_eq!(names, ["scan", "scan-add", "scan-keysheet"]);
    for shot in &shots {
        screenshot::stage(&h.shell, &*h.app, shot);
        assert_no_code_in_scan_words(ui, shot.name);
        let labels: Vec<String> = ui
            .global::<ScanVM>()
            .get_recon()
            .iter()
            .map(|kv| kv.label.to_string())
            .collect();
        let lines: &[&str] = if shot.keysheet {
            &["Refused", "Key sheets, not students"]
        } else {
            &["Refused", "Blank backs dropped", "Read turned upright"]
        };
        for line in lines {
            assert!(
                labels.iter().any(|l| l == line),
                "{}: {labels:?}",
                shot.name
            );
        }
    }
}

/// Add scans says what grading again does with a review decision the new run disagrees with,
/// as the line of a roster run says it: the decision is kept and listed for review. Under the
/// field and as the description of *Add scans…*, which a screen reader reads on the button;
/// never "reread", nor the code of that finding.
#[test]
fn adding_scans_says_a_decision_the_run_disagrees_with_is_kept() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::project(&built.project, "principal:words").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    open(ui, Page::Scan, "Scan");
    click(ui, &one(ui, "Add scans…"));
    settle();
    assert!(ui.global::<ScanVM>().get_add_open(), "Add scans is open");
    let notes: Vec<String> = shown(ui)
        .into_iter()
        .filter(|t| t.starts_with("Every page is graded again"))
        .collect();
    // the note under the field, a text of its own, and the description of the button
    assert_eq!(
        with_prefix(ui, "Every page is graded again").len(),
        1,
        "{notes:?}"
    );
    let described = one(ui, "Add scans…")
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(notes.contains(&described), "{described:?}");
    for t in &notes {
        assert!(!t.contains("SYS-032") && !t.contains("reread"), "{t:?}");
        assert!(t.contains("kept and listed for review"), "{t:?}");
    }
}

/// Where a line may part a figure of a Scan caption from what goes with it: the word or sign
/// after it ("0 refused", "77 %", "3 s"), or the name before it ("AR 0.8", "< 3").
fn parted(t: &str) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    let mut found: Vec<String> = c
        .windows(3)
        .filter(|w| w[0].is_ascii_digit() && w[1] == ' ' && (w[2].is_alphabetic() || w[2] == '%'))
        .map(|w| w.iter().collect())
        .collect();
    found.extend(
        ["AR ", "< "]
            .into_iter()
            .filter(|n| t.contains(n))
            .map(String::from),
    );
    found
}

/// A figure on the Scan screen's tiles stays on one line with what goes with it: the captions
/// join a figure to the word or sign after it, and "AR" and "<" to their figure, with a no-break
/// space (U+00A0), so a narrow tile never ends a line on "0" and starts the next on "refused".
/// In the demo's batch being read, paused, and complete.
#[test]
fn the_scan_captions_keep_each_figure_with_its_word() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let sc = ui.global::<ScanVM>();
    let captions = || {
        settle();
        [
            sc.get_pages_caption(),
            sc.get_auto_caption(),
            sc.get_first_caption(),
            sc.get_remaining_caption(),
        ]
        .map(|c| c.to_string())
    };
    shell.select_exam(&ExamId(shell_slint::demo::MATH101.into()));
    open(&ui, Page::Scan, "Scan");
    let reading = captions();
    assert!(reading[3].starts_with("time left · "), "{reading:?}");
    demo.borrow_mut().set_live(false);
    shell.refresh_all();
    let paused = captions();
    assert!(paused[3].starts_with("paused · "), "{paused:?}");
    shell.select_exam(&ExamId(shell_slint::demo::CS211.into()));
    let complete = captions();
    for c in reading.iter().chain(&paused).chain(&complete) {
        assert!(parted(c).is_empty(), "{c:?} parts {:?}", parted(c));
    }
    assert_eq!(
        complete,
        [
            "of 186\u{a0}found · 0\u{a0}blank, 0\u{a0}refused",
            "questions · AR\u{a0}0.4\u{a0}%",
            "target <\u{a0}3\u{a0}s",
            "batch complete",
        ]
    );
}

/// The demo's batch being read says what its REMAINING tile counts in words: under the time
/// left, "time left · 388 pages queued", never the clock's format, "m:ss".
#[test]
fn the_scan_screen_says_the_time_left_in_words() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.select_exam(&ExamId(shell_slint::demo::MATH101.into()));
    open(&ui, Page::Scan, "Scan");
    let texts = all_texts(&ui);
    assert!(texts.iter().all(|t| !t.contains("m:ss")), "{texts:?}");
    // the tile is read out whole: its label, its value, then its caption (the accessible tree
    // reports an element once per level of its inheritance chain)
    let value = ui.global::<ScanVM>().get_remaining_value();
    let mut tile: Vec<&String> = texts
        .iter()
        .filter(|t| t.starts_with("REMAINING: "))
        .collect();
    tile.sort();
    tile.dedup();
    assert_eq!(tile.len(), 1, "{texts:?}");
    assert!(
        tile[0].starts_with(&format!("REMAINING: {value}, time left · ")),
        "{}",
        tile[0]
    );
}

/// The demo's Scan screen says what a real exam's says: the pages that could not be graded are
/// "Not graded", in the warning tone while there are any (never "Quarantined"), and its scans
/// are said by their resolution and kind, "300 dpi · greyscale scan" (never "gray"). In both
/// its batches.
#[test]
fn the_demo_scan_screen_says_what_a_real_exam_says() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    for (exam, device) in [
        (shell_slint::demo::MATH101, "300 dpi · greyscale scan"),
        (shell_slint::demo::CS211, "200 dpi · greyscale scan"),
    ] {
        shell.select_exam(&ExamId(exam.into()));
        open(&ui, Page::Scan, "Scan");
        let sc = ui.global::<ScanVM>();
        assert_eq!(sc.get_device(), device, "{exam}");
        let stages: Vec<(String, String, Tone)> = sc
            .get_stages()
            .iter()
            .map(|kv| (kv.label.to_string(), kv.value.to_string(), kv.tone))
            .collect();
        let not_graded = stages.iter().find(|s| s.0 == "Not graded");
        assert!(
            not_graded.is_some_and(|s| s.1 != "0" && s.2 == Tone::Warning),
            "{exam}: {stages:?}"
        );
        for t in shown(&ui) {
            assert!(
                !t.contains("Quarantined") && !t.contains("gray"),
                "{exam}: {t:?}"
            );
        }
    }
}

/// The words of `t` that are identifiers joined by underscores (`weak_mark`, `not_on_roster`):
/// a name with capitals or digits (a workbook's file name) is not one.
fn joined_words(t: &str) -> Vec<&str> {
    t.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.contains('_') && w.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        .collect()
}

/// The parallel run with Remark says what our reading found in words: an identity difference
/// quotes no ID in code quotes, no finding is an identifier joined by underscores, and none is
/// a code alone. A file of handwritten student numbers that cannot be read is said without the
/// system's error number and named as the status bar names a path, and a folder given as that
/// file as a folder on every system.
#[test]
fn the_parallel_run_says_its_findings_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let books = remark::write_books_with(&MIDTERM, &dir.path().join("remark"), true);
    let h = harness(AppBackend::project(&built.exam_dir, "principal:words").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 2400.0));
    open(ui, Page::Results, "Results");
    click(ui, &one(ui, "Compare with Remark export…"));
    let paths: Vec<&str> = books
        .iter()
        .map(|b| b.to_str().expect("utf-8 path"))
        .collect();
    one(ui, "Remark workbooks to compare").set_accessible_value(paths.join(";"));
    click(ui, &one(ui, "Compare"));
    settle();
    let rm = ui.global::<RemarkVM>();
    assert!(
        rm.get_cmp_open() && !rm.get_cmp_refused(),
        "{}",
        message(ui)
    );
    let identity: Vec<String> = rm
        .get_identity()
        .iter()
        .map(|l| format!("{}: {}", l.title, l.detail))
        .collect();
    let findings: Vec<String> = rm
        .get_diffs()
        .iter()
        .map(|d| d.findings.to_string())
        .collect();
    assert_plain(ui, "the parallel run");
    // the synthetic run has both: an identity finding of ours, and weak marks
    assert!(identity.iter().any(|t| t.contains("IDN-")), "{identity:?}");
    assert!(
        findings.iter().any(|f| f.starts_with("MRK-001 ")),
        "{findings:?}"
    );
    for t in identity.iter().chain(&findings) {
        assert!(joined_words(t).is_empty(), "{t}");
    }
    // each finding says what it is after its code: its reason ("MRK-001 weak mark"), or the
    // code's title where it has none ("MRK-002 multiple marks")
    for f in findings
        .iter()
        .flat_map(|f| f.split(", "))
        .filter(|f| !f.is_empty())
    {
        assert!(f.split_once(' ').is_some(), "{f}: a code alone");
    }
    // a file that is not there, in a folder named in Arabic, is named as the status bar names a
    // path: as one left-to-right run (LRI … PDI), its folders in their order, the words after it
    // after it
    let sep = std::path::MAIN_SEPARATOR;
    let missing = dir.path().join("مقررات").join("handwritten.csv");
    let view = h
        .app
        .borrow_mut()
        .compare_remark(
            &h.exam,
            &RemarkRequest {
                workbooks: books.clone(),
                handwritten: vec![missing],
                ..RemarkRequest::default()
            },
        )
        .expect("a view");
    let refusal = view.refusal.expect("refused");
    assert!(
        refusal.message.contains("could not be read") && !refusal.message.contains("(os error"),
        "{}",
        refusal.message
    );
    assert!(
        refusal.message.starts_with('\u{2066}')
            && refusal.message.contains(&format!(
                "مقررات{sep}\u{200E}handwritten.csv\u{2069} could not be read: "
            )),
        "{}",
        refusal.message
    );
    // a folder given as the file is said as a folder on every system
    let folder = dir.path().join("handwritten");
    std::fs::create_dir(&folder).expect("folder");
    let view = h
        .app
        .borrow_mut()
        .compare_remark(
            &h.exam,
            &RemarkRequest {
                workbooks: books,
                handwritten: vec![folder],
                ..RemarkRequest::default()
            },
        )
        .expect("a view");
    let refusal = view.refusal.expect("refused");
    assert!(
        refusal
            .message
            .ends_with("could not be read: a folder, not a file"),
        "{}",
        refusal.message
    );
}

/// The item flags name their figures in words: the synthetic midterm's Results flagged its items
/// with the core's names for the item–rest correlations ("Low discrimination (r_ir = 0.08)",
/// "Probable mis-key: B (r_key = …, r_B = …)"), and the demo's Scoring notices named theirs the
/// same way ("r_ir −0.14 while D has r_d 0.21"). No text of the midterm's Results, nor of the
/// demo's Scoring lane with each of its notices opened, is an identifier joined by underscores.
#[test]
fn the_item_flags_name_their_figures_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:words").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 2400.0));
    open(ui, Page::Results, "Results");
    let texts = shown(ui);
    assert!(
        texts.iter().any(|t| t.contains("Low discrimination")),
        "the midterm's low-discrimination flags are shown"
    );
    for t in &texts {
        assert!(joined_words(t).is_empty(), "Results: {t}");
    }
    // the demo, in a second window: its Scoring lane, each notice opened
    let demo_ui = AppWindow::new().expect("window");
    demo_ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&demo_ui, dynamic);
    demo_ui.show().expect("show");
    demo_ui
        .window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let exam = ExamId(shell_slint::demo::CS211.into());
    shell.select_exam(&exam);
    open(&demo_ui, Page::Review, "Review");
    shell.set_lane(Lane::Scoring);
    let notices: Vec<(ItemId, String)> = demo
        .borrow()
        .review_queue(&exam, Lane::Scoring)
        .groups
        .iter()
        .flat_map(|g| g.items.iter().map(|i| (i.id, i.label.clone())))
        .collect();
    assert!(notices.len() >= 2, "{notices:?}");
    // the notices' lines are among the texts read: one names the item–rest r
    let mut named = false;
    for (id, label) in notices {
        shell.select_item(Some(id));
        for t in shown(&demo_ui) {
            assert!(joined_words(&t).is_empty(), "the demo's {label}: {t}");
            named |= t.to_lowercase().contains("item–rest r");
        }
    }
    assert!(named, "a demo notice names the item–rest r");
}

/// The lines of Remark's screens, on show or scrolled away (their lists scroll: the lines on
/// show are read through the accessible tree, all of them through the view-model).
fn remark_lines(ui: &AppWindow) -> Vec<String> {
    let rm = ui.global::<RemarkVM>();
    let mut out: Vec<String> = rm.get_notes().iter().map(|n| n.to_string()).collect();
    for kv in rm.get_facts().iter().chain(rm.get_workbooks().iter()) {
        out.push(kv.value.to_string());
    }
    for k in rm.get_key_sheets().iter() {
        out.extend([k.title.to_string(), k.detail.to_string()]);
    }
    for lines in [
        rm.get_identity(),
        rm.get_totals(),
        rm.get_cmp_key_sheets(),
        rm.get_cmp_workbooks(),
    ] {
        for l in lines.iter() {
            out.extend([l.title.to_string(), l.detail.to_string()]);
        }
    }
    out
}

/// A real exam says each count with its noun for one or for many, as the count asks, never
/// "(s)": on every screen as the screenshots stage it, in every lane of Review, and on Remark's
/// screens (the New-exam form's import and its use, Setup's import, the parallel run and its
/// differences queued for review), read from Remark's workbooks of the exam. Remark graded the
/// key sheet as a student in one of them: "1 key-sheet row excluded".
#[test]
fn a_real_exam_says_each_count_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    synth::build(&MIDTERM, &ws);
    let books = remark::write_books(&MIDTERM, &dir.path().join("remark"));
    let h = harness(AppBackend::workspace(&ws, "principal:words"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let files = screenshot::ShotFiles {
        workbooks: books,
        ..screenshot::ShotFiles::default()
    };
    let shots: Vec<screenshot::Shot> = screenshot::real_shots(&*h.app.borrow())
        .into_iter()
        .chain(screenshot::remark_shots())
        .collect();
    for shot in &shots {
        screenshot::stage_with(&h.shell, &*h.app, shot, &files);
        assert_counted(ui, shot.name);
        assert_counted_in(&remark_lines(ui), shot.name);
        if shot.remark == 2 {
            let facts = ui.global::<RemarkVM>().get_facts();
            let facts: Vec<String> = facts.iter().map(|kv| kv.value.to_string()).collect();
            assert!(
                facts
                    .iter()
                    .any(|f| f.ends_with(" · 1 key-sheet row excluded")),
                "{facts:?}: {}",
                message(ui)
            );
        }
    }
    // the parallel run's settled difference, queued for review
    let rm = ui.global::<RemarkVM>();
    assert!(
        rm.get_cmp_open() && rm.get_cmp_can_queue(),
        "{}",
        message(ui)
    );
    click(ui, &one(ui, "Queue for review"));
    assert!(message(ui).starts_with("Queued "), "{}", message(ui));
    assert_counted(ui, "the parallel run, queued");
    assert_counted_in(&remark_lines(ui), "the parallel run, queued");
    for lane in Lane::ALL {
        h.shell.navigate(Page::Review);
        h.shell.set_lane(lane);
        assert_counted(ui, &format!("Review, {lane:?}"));
    }
    // the New-exam form, using the import
    let new_exam = shots.iter().find(|s| s.remark == 1).expect("exams-remark");
    screenshot::stage_with(&h.shell, &*h.app, new_exam, &files);
    click(ui, &one(ui, "Use this import"));
    assert!(rm.get_new_using(), "{}", message(ui));
    assert_counted(ui, "New exam, using the import");
}

/// Where `t` calls a version of the exam a form, if it does: the word "Form" or "Forms" (a
/// header, a label, a title), or "form" said of a version, before its letter ("form B", "forms
/// A, B", "form ?") or after a count ("4 forms", "1 form inferred"). The window's word is
/// "version". The New-exam form, a file's form column ("form,Q1,Q2,…") and a legacy form (a
/// sheet) are other things.
fn form_for_a_version(t: &str) -> Option<String> {
    let words: Vec<&str> = t
        .split(|c: char| !(c.is_alphanumeric() || c == '?'))
        .filter(|w| !w.is_empty())
        .collect();
    for (i, &w) in words.iter().enumerate() {
        if !matches!(w, "Form" | "Forms" | "form" | "forms") {
            continue;
        }
        let next = words.get(i + 1).copied().unwrap_or_default();
        let letter =
            next == "?" || (next.len() == 1 && next.chars().all(|c| c.is_ascii_uppercase()));
        let counted = i > 0 && words[i - 1].chars().all(|c| c.is_ascii_digit());
        if w.starts_with('F') || letter || counted {
            return Some(words[i.saturating_sub(1)..(i + 2).min(words.len())].join(" "));
        }
    }
    None
}

/// What the window shows now, and what Review holds out of view: the headers, details and
/// spoken labels of its queue's rows, the caption of the crop, the item's summary and where its
/// suggestion comes from.
fn version_words(ui: &AppWindow) -> Vec<String> {
    let mut texts = shown(ui);
    let rv = ui.global::<ReviewVM>();
    for e in rv.get_queue().iter() {
        texts.extend([e.title, e.detail, e.a11y].map(|t| t.to_string()));
    }
    texts.extend(
        [
            rv.get_caption(),
            rv.get_summary(),
            rv.get_suggestion_source(),
        ]
        .map(|t| t.to_string()),
    );
    texts
}

/// Adds to `found` each text of [`version_words`] that calls a version a form, with `screen`.
fn forms_in(ui: &AppWindow, screen: &str, found: &mut Vec<String>) {
    for t in version_words(ui) {
        if let Some(said) = form_for_a_version(&t) {
            found.push(format!("{screen}: {said:?} in {t:?}"));
        }
    }
}

/// Every item of every lane of `exam`, opened in Review: its group's title, its row and the item
/// on show, as [`forms_in`] reads them.
fn forms_in_every_item<B: Backend + ?Sized>(
    shell: &Shell,
    backend: &RefCell<B>,
    ui: &AppWindow,
    exam: &ExamId,
    found: &mut Vec<String>,
) {
    shell.select_exam(exam);
    shell.navigate(Page::Review);
    for lane in Lane::ALL {
        shell.set_lane(lane);
        let groups = backend.borrow().review_queue(exam, lane).groups;
        for g in &groups {
            for it in &g.items {
                shell.select_item(Some(it.id));
                let what = format!("{}, {lane:?}, {} {}", exam.0, g.code, it.label);
                for t in [&g.title, &it.label, &it.detail] {
                    if let Some(said) = form_for_a_version(t) {
                        found.push(format!("{what}: {said:?} in {t:?}"));
                    }
                }
                forms_in(ui, &what, found);
            }
        }
    }
}

/// The demo calls each version of an exam a version, never a form: on every screen as the
/// screenshots stage it, on every screen of each of its exams and in every item of Review (the
/// queue's rows, the crop's caption, the item's summary).
#[test]
fn the_demo_calls_a_version_a_version() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let mut found = Vec::new();
    for shot in screenshot::SHOTS {
        screenshot::stage(&shell, &demo, shot);
        forms_in(&ui, shot.name, &mut found);
    }
    for exam in [shell_slint::demo::MATH101, shell_slint::demo::CS211] {
        let exam = ExamId(exam.into());
        shell.select_exam(&exam);
        for (page, _) in PAGES {
            shell.navigate(page);
            forms_in(&ui, &format!("{} {page:?}", exam.0), &mut found);
        }
        forms_in_every_item(&shell, &*demo, &ui, &exam, &mut found);
    }
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "{found:#?}");
}

/// A real exam calls each version a version, never a form: on every screen as the screenshots
/// stage it and in every item of Review (a mark's version on its row, its crop and its summary;
/// the booklet whose version was inferred from its answers, its group and its summary), and
/// Results counts the version inferred.
#[test]
fn a_real_exam_calls_a_version_a_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    synth::build(&MIDTERM, &ws);
    let h = harness(AppBackend::workspace(&ws, "principal:words"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let mut found = Vec::new();
    let shots = screenshot::real_shots(&*h.app.borrow());
    for shot in &shots {
        screenshot::stage(&h.shell, &*h.app, shot);
        forms_in(ui, shot.name, &mut found);
    }
    forms_in_every_item(&h.shell, &*h.app, ui, &h.exam, &mut found);
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "{found:#?}");
    h.shell.navigate(Page::Results);
    settle();
    let checks: Vec<String> = ui
        .global::<ResultsVM>()
        .get_readiness()
        .iter()
        .map(|c| c.text.to_string())
        .collect();
    assert!(
        checks.iter().any(|c| c == "1 version inferred"),
        "{checks:?}"
    );
}

/// An exam a newer version of Mizan saved after the window listed it stays listed, and every
/// screen says why it does not open, in words, with what to do: never the store's own words
/// ("project store", a schema version), and never "read-only", which it is not. (One saved so
/// before the folder is read is named under the list instead:
/// `exam_folders_that_cannot_be_read_are_named_in_plain_words`.)
#[test]
fn an_exam_saved_by_a_newer_version_is_said_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    let built = synth::build(&synth::BARE, &ws);
    let app = AppBackend::workspace(&ws, "principal:words");
    let marker = built.project.join("project.omr");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&marker).expect("project.omr")).expect("json");
    v["format_major"] = serde_json::json!(99);
    std::fs::write(&marker, serde_json::to_vec(&v).expect("json")).expect("write");
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    walk(&h.shell, ui, "an exam of a newer version");
    let why = h.app.borrow().closed(&h.exam).expect("not opened");
    assert!(
        why.contains("newer version of Mizan") && why.contains("Update Mizan"),
        "{why}"
    );
    for never in ["project store", "schema", "read-only", "SYS-016"] {
        assert!(!why.contains(never), "{why}");
    }
    open(ui, Page::Results, "Results");
    assert_eq!(ui.global::<ResultsVM>().get_empty_text(), why);
}

/// Exam folders that cannot be read (one a newer version of Mizan saved, one whose snapshot was
/// cut short) are named on the Exams screen from the start, each with why and what to do in
/// words, and every screen stays in plain words beside them.
#[test]
fn exam_folders_that_cannot_be_read_are_named_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    let small = |folder: &'static str| synth::Spec {
        sheets: 6,
        folder,
        ..synth::BARE
    };
    synth::build(&small("cs213-quiz-1"), &ws);
    let newer = synth::build(&small("cs213-newer"), &ws);
    // the version its database was saved with, in the database's header, is a newer one
    let db = newer.project.join("project.db");
    let mut bytes = std::fs::read(&db).expect("project.db");
    bytes[60..64].copy_from_slice(&99u32.to_be_bytes());
    std::fs::write(&db, bytes).expect("write");
    let cut = synth::build(&small("cs213-cut"), &ws);
    let session = cut.project.join("cache/session.json");
    let bytes = std::fs::read(&session).expect("session.json");
    std::fs::write(&session, &bytes[..bytes.len() / 2]).expect("write");
    let h = harness(AppBackend::workspace(&ws, "principal:words"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let note = all_texts(ui)
        .into_iter()
        .find(|t| t.starts_with("2 exam folders could not be read, so they are not listed:"))
        .expect("named from the start");
    assert!(note.contains("\ncs213-cut: "), "{note}");
    assert!(
        note.contains("\ncs213-newer: This exam was saved by a newer version of Mizan"),
        "{note}"
    );
    assert!(!note.contains("cs213-quiz-1"), "{note}");
    walk(&h.shell, ui, "exam folders that cannot be read");
}

/// New exam in a window that has no exams folder (a grading run started on its own) says how
/// to open one, naming the button that is there to do it.
#[test]
fn new_exam_without_an_exams_folder_says_how_to_open_one() {
    let (_tx, rx) = std::sync::mpsc::channel();
    let app = AppBackend::grading(
        &synth::definition(&synth::BARE),
        rx,
        Default::default(),
        None,
        "principal:words",
    );
    let h = harness(app);
    let ui = &h.ui;
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    open(ui, Page::Exams, "Exams");
    click(ui, &one(ui, "New exam"));
    let why = h
        .app
        .borrow()
        .create_exam_blocker()
        .expect("no exams folder");
    assert_eq!(message(ui), why);
    assert!(why.contains("Open folder…"), "{why}");
    one(ui, "Open folder…");
    assert_plain(ui, "New exam without an exams folder");
}

/// Every text written into the window's markup (`ui/**/*.slint`: labels, placeholders,
/// descriptions, titles, keycaps), with where it is written ("file:line"). Comments are left
/// out.
fn markup_texts() -> Vec<(String, String)> {
    fn slint_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("ui folder") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                slint_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "slint") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    slint_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"),
        &mut files,
    );
    assert!(files.len() > 5, "{files:?}");
    let mut texts = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).expect("read");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            // the string literals of the line (a literal may hold an escaped quote)
            let mut rest = code;
            while let Some(open) = rest.find('"') {
                let body = &rest[open + 1..];
                let mut end = None;
                let mut escaped = false;
                for (i, c) in body.char_indices() {
                    match c {
                        '\\' if !escaped => escaped = true,
                        '"' if !escaped => {
                            end = Some(i);
                            break;
                        }
                        _ => escaped = false,
                    }
                }
                let Some(end) = end else {
                    break;
                };
                texts.push((
                    format!("{}:{}", f.display(), n + 1),
                    body[..end].to_string(),
                ));
                rest = &body[end + 1..];
            }
        }
    }
    texts
}

/// Every text written into the window's markup is in plain words too, whatever state shows it.
#[test]
fn the_markup_says_everything_in_plain_words() {
    for (at, literal) in markup_texts() {
        if let Some(what) = technical(&literal) {
            panic!("{at} shows {what}: {literal:?}");
        }
    }
}

/// The markup writes no glyph the app's fonts lack: "Advanced options" ended in ▸ or ▾ (U+25B8,
/// U+25BE), which no bundled font draws; a chevron icon says that it opens instead.
#[test]
fn the_markup_writes_no_triangle_the_fonts_lack() {
    for (at, literal) in markup_texts() {
        for glyph in ['\u{25B8}', '\u{25BE}'] {
            assert!(
                !literal.contains(glyph),
                "{at} writes {glyph:?}: {literal:?}"
            );
        }
    }
}

/// The markup names where an exam's files are (the exam's folder), never the project, the
/// program's own word for it.
#[test]
fn the_markup_says_the_exams_folder_not_the_project() {
    for (at, literal) in markup_texts() {
        let project = literal
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.eq_ignore_ascii_case("project"));
        assert!(!project, "{at} says \"project\": {literal:?}");
    }
}

/// `t` writes a figure with its percent sign straight after it ("86%"), where the window puts
/// a space between them ("86 %").
fn glued_percent(t: &str) -> bool {
    t.chars()
        .zip(t.chars().skip(1))
        .any(|(a, b)| a.is_numeric() && b == '%')
}

/// Every line of the window's markup (`ui/**/*.slint`) with where it is ("file:line"), its
/// comment left out.
fn markup_lines() -> Vec<(String, String)> {
    fn slint_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("ui folder") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                slint_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "slint") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    slint_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"),
        &mut files,
    );
    assert!(files.len() > 5, "{files:?}");
    let mut lines = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).expect("read");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            lines.push((format!("{}:{}", f.display(), n + 1), code.to_string()));
        }
    }
    lines
}

/// The markup writes a percent sign a space after its figure: no text holds a figure with "%"
/// straight after it, and no "%" is joined straight to the figure before it (`round(…) + "%"`),
/// as the Exams drawer's coverage ring, Review's progress and the progress bars' spoken value
/// were. A unit on its own (a tile's "%") is set apart from its figure by the tile.
#[test]
fn the_markup_writes_a_space_between_a_figure_and_its_percent() {
    for (at, literal) in markup_texts() {
        assert!(!glued_percent(&literal), "{at} writes {literal:?}");
    }
    for (at, code) in markup_lines() {
        let mut rest = code.as_str();
        while let Some(i) = rest.find("\"%") {
            assert!(
                !rest[..i].trim_end().ends_with('+'),
                "{at} joins \"%\" straight to the figure before it: {:?}",
                code.trim()
            );
            rest = &rest[i + 2..];
        }
    }
}

/// The demo writes every share and mean a space after its figure ("86 %") on every screen and
/// in every lane of Review, in what it shows and in what a screen reader reads: the Exams
/// drawer's coverage ring, the progress bars' spoken values, Setup's CLO shares and Outcomes' μ
/// and π wrote "86%".
#[test]
fn the_demo_writes_a_space_between_a_figure_and_its_percent() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo: Rc<RefCell<dyn Backend>> = Rc::new(RefCell::new(DemoBackend::new()));
    let shell = Shell::bind(&ui, demo);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    // each text once, however many elements carry it
    let mut glued = std::collections::BTreeSet::new();
    let mut read = |what: &str| {
        for t in shown(&ui) {
            if glued_percent(&t) {
                glued.insert(format!("{what}: {t:?}"));
            }
        }
    };
    for (p, name) in PAGES {
        open(&ui, p, name);
        read(name);
    }
    open(&ui, Page::Review, "Review");
    for lane in Lane::ALL {
        shell.set_lane(lane);
        read(&format!("Review, {lane:?}"));
    }
    let glued: Vec<String> = glued.into_iter().collect();
    assert!(glued.is_empty(), "{}", glued.join("\n"));
    // what was read: the coverage ring of the demo's 25 mapped items in 29, a CLO's share and
    // its mean
    open(&ui, Page::Exams, "Exams");
    one(&ui, "86 %");
    open(&ui, Page::Setup, "Setup");
    let share = one(&ui, "CLO1 share of the evidence")
        .accessible_value()
        .unwrap_or_default();
    assert!(share.ends_with(" %"), "{share}");
    open(&ui, Page::Outcomes, "Outcomes");
    assert_eq!(
        one(&ui, "CLO1 average").accessible_value().as_deref(),
        Some("μ 74 %")
    );
}

/// The window writes its units in words, as the Scan screen's throughput does ("pages a
/// second"), and calls a blind item one thing: the Exams tiles said "s / item" and "pages / s",
/// Review's median "s / item", and a blind item's tag "Verify (blind)" under its card "Blind
/// verify". A tile with no figure ("–") names no unit.
#[test]
fn the_window_writes_its_units_in_words() {
    use shell_slint::ui::ExamsVM;
    let texts = markup_texts();
    for old in ["s / item", "pages / s", "Verify (blind)"] {
        for (at, literal) in &texts {
            assert!(!literal.contains(old), "{at} writes {old:?}: {literal:?}");
        }
    }
    for new in ["seconds an item", "pages a second", "Blind verify"] {
        assert!(
            texts.iter().any(|(_, l)| l == new),
            "the markup writes {new:?}"
        );
    }
    // the demo
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    open(&ui, Page::Exams, "Exams");
    one(
        &ui,
        "MEDIAN REVIEW TIME: 1.4 seconds an item, Marks lane, this week",
    );
    one(&ui, "THROUGHPUT: 62 pages a second, latest grading run");
    // as an exams folder with no review time recorded and no grading run says it
    let ex = ui.global::<ExamsVM>();
    ex.set_median_review("–".into());
    ex.set_median_caption("review times are not recorded yet".into());
    ex.set_throughput("–".into());
    ex.set_throughput_caption("no grading run yet".into());
    one(
        &ui,
        "MEDIAN REVIEW TIME: –, review times are not recorded yet",
    );
    one(&ui, "THROUGHPUT: –, no grading run yet");
    open(&ui, Page::Review, "Review");
    one(&ui, "median 1.4 seconds an item");
    let exam = ExamId(shell_slint::demo::CS211.into());
    let blind = demo
        .borrow()
        .review_queue(&exam, Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id)
        .expect("a blind item");
    shell.select_item(Some(blind));
    assert!(with_prefix(&ui, "Verify (blind)").is_empty());
    assert!(!with_prefix(&ui, "Blind verify").is_empty());
}

/// The markup writes no noun for one or many ("row(s)"): a count it shows has its noun for one
/// or for many, as the count asks.
#[test]
fn the_markup_writes_no_noun_for_one_or_many() {
    for (at, literal) in markup_texts() {
        assert!(!literal.contains("(s)"), "{at}: {literal:?}");
    }
}

/// The markup calls a version of the exam a version, never a form ("Forms and key"), whatever
/// state shows it; a file's form column keeps its name.
#[test]
fn the_markup_calls_a_version_a_version() {
    for (at, literal) in markup_texts() {
        if let Some(said) = form_for_a_version(&literal) {
            panic!("{at} says {said:?}: {literal:?}");
        }
    }
}

// ------------------------------------------------------------------ shortcuts

/// The markup writes no modifier key itself, in any system's notation: every shortcut with a
/// modifier that a screen names comes from the `Shortcuts` global, which Rust writes as the
/// system running the window does. So does every keycap a screen reader does not read (the
/// Settings keymap, the Review legend, the exams search field), which the tests below cannot
/// see on the screen.
#[test]
fn the_markup_writes_no_modifier_key_itself() {
    // the names Windows and Linux give the modifiers, their other spellings, a Mac's symbols
    let modifiers = [
        "Ctrl", "Shift+", "Shift-", "Alt+", "Cmd", "Command", "Win+", "Super+", "⌘", "⇧", "⌥", "⌃",
    ];
    for (at, literal) in markup_texts() {
        for modifier in modifiers {
            assert!(
                !literal.contains(modifier),
                "{at} writes {modifier:?} itself: {literal:?}"
            );
        }
    }
}

/// On a Mac, Option is a modifier key (⌥). The markup names the keys that set an answer after
/// the answer ("Answer letters, digits", "the answer (A–E, 1–5, or the Arabic letter)"), never
/// "option keys" or "Option letters", which a Mac user reads as the Option key.
#[test]
fn the_markup_says_answer_letters_not_option_keys() {
    for (at, literal) in markup_texts() {
        let lower = literal.to_lowercase();
        for words in ["option key", "option letter"] {
            assert!(
                !lower.contains(words),
                "{at} says {words:?}, which a Mac reads as its Option key: {literal:?}"
            );
        }
    }
}

/// The keys each control of the demo names, by shot: the control's label (or how it starts,
/// for one with a count or the answer it records), then its keys as Windows and Linux write
/// them and as a Mac does. A screen reader reads them in the control's description.
const NAMED_KEYS: [(&str, &str, &str, &str); 13] = [
    ("exams", "New exam", "Ctrl+N", "⌘N"),
    ("exams", "Continue review", "Ctrl+4", "⌘4"),
    ("scan", "Pause", "Ctrl+Space", "⌘Space"),
    ("scan", "Open review", "Ctrl+4", "⌘4"),
    ("scan", "Rescan pull list", "Ctrl+R", "⌘R"),
    ("review", "Defer", "Ctrl+D", "⌘D"),
    ("review", "Escalate to instructor", "Ctrl+E", "⌘E"),
    ("review", "Add to rescan list", "Ctrl+R", "⌘R"),
    ("review", "Accept", "Enter", "Enter"),
    ("review", "Apply to group", "Shift+Enter", "⇧Enter"),
    ("review", "Multi", "Ctrl+M", "⌘M"),
    ("review", "Unreadable", "Ctrl+U", "⌘U"),
    ("results", "What-if preview", "Ctrl+P", "⌘P"),
];

/// Texts that name shortcuts, by shot, as Windows and Linux write them and as a Mac does.
const SHORTCUT_TEXTS: [(&str, &str, &str); 4] = [
    (
        "review",
        "Undo last decision (Ctrl+Z)",
        "Undo last decision (⌘Z)",
    ),
    (
        "review-blind",
        "Enter what is marked: the answer (A–E, 1–5, or the Arabic letter), Backspace for blank, \
         Ctrl+M for multiple marks, Ctrl+U for unreadable. Then press Enter.",
        "Enter what is marked: the answer (A–E, 1–5, or the Arabic letter), Backspace for blank, \
         ⌘M for multiple marks, ⌘U for unreadable. Then press Enter.",
    ),
    (
        "settings",
        "Answer letters, digits, / and +/− act only while the review canvas has focus; turn off \
         to use Ctrl chords and arrows only",
        "Answer letters, digits, / and +/− act only while the review canvas has focus; turn off \
         to use ⌘ chords and arrows only",
    ),
    (
        "settings",
        "Exams … Outcomes; Ctrl+comma opens Settings",
        "Exams … Outcomes; ⌘, opens Settings",
    ),
];

/// Every element's label with its description, as a screen reader reads them.
fn described(ui: &AppWindow) -> Vec<(String, String)> {
    settle();
    ElementQuery::from_root(ui)
        .match_descendants()
        .find_all()
        .into_iter()
        .filter_map(|e| {
            Some((
                e.accessible_label()?.to_string(),
                e.accessible_description()?.to_string(),
            ))
        })
        .collect()
}

/// `label` is `control`'s, or starts with it before a count or a mark: "Open review · 3",
/// "Continue review (12)", "Multi, suggested".
fn names(label: &str, control: &str) -> bool {
    label
        .strip_prefix(control)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ',']))
}

/// What one staged shot of the demo window showed: its texts (see [`shown`]) and each
/// element's label with its description.
struct Seen {
    shot: String,
    texts: Vec<String>,
    described: Vec<(String, String)>,
}

/// The demo window in the words of `platform`: every shot staged as the screenshots stage it
/// (each screen, the identity and blind-verify frames, the New-exam card) and every lane of
/// Review, then the `Shortcuts` global by the name of each shortcut. The test's thread has its
/// testing platform.
fn shortcut_words(platform: Platform) -> (Vec<Seen>, Vec<(&'static str, String)>) {
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    shell.set_platform(platform);
    let see = |shot: String| Seen {
        shot,
        texts: shown(&ui),
        described: described(&ui),
    };
    let mut seen = Vec::new();
    for shot in screenshot::SHOTS {
        screenshot::stage(&shell, &demo, shot);
        seen.push(see(shot.name.to_string()));
    }
    for lane in Lane::ALL {
        shell.navigate(Page::Review);
        shell.set_lane(lane);
        seen.push(see(format!("review, {lane:?}")));
    }
    // the keycaps no screen reader reads (the Settings keymap among them) show these
    let k = ui.global::<Shortcuts>();
    let global = [
        ("Ctrl", k.get_ctrl()),
        ("Ctrl+1", k.get_ctrl_1()),
        ("Ctrl+4", k.get_ctrl_4()),
        ("Ctrl+6", k.get_ctrl_6()),
        ("Ctrl+comma", k.get_ctrl_comma()),
        ("Ctrl+D", k.get_ctrl_d()),
        ("Ctrl+E", k.get_ctrl_e()),
        ("Ctrl+F", k.get_ctrl_f()),
        ("Ctrl+K", k.get_ctrl_k()),
        ("Ctrl+M", k.get_ctrl_m()),
        ("Ctrl+N", k.get_ctrl_n()),
        ("Ctrl+O", k.get_ctrl_o()),
        ("Ctrl+P", k.get_ctrl_p()),
        ("Ctrl+R", k.get_ctrl_r()),
        ("Ctrl+Space", k.get_ctrl_space()),
        ("Ctrl+U", k.get_ctrl_u()),
        ("Ctrl+Z", k.get_ctrl_z()),
        ("Shift+Enter", k.get_shift_enter()),
    ];
    let global = global
        .into_iter()
        .map(|(name, keys)| (name, keys.to_string()))
        .collect();
    (seen, global)
}

/// Checks the demo window's shortcuts in `platform`'s words: the keys each control names, the
/// texts that name keys, the `Shortcuts` global (in the Windows words, each holds its own
/// name), and that no text writes a modifier the way the other systems do.
fn assert_shortcut_words(platform: Platform) {
    let mac = platform == Platform::MacOs;
    let (seen, global) = shortcut_words(platform);
    // what Windows and Linux call the modifiers on a Mac; a Mac's symbols elsewhere
    let foreign: &[&str] = if mac {
        &["Ctrl", "Shift+", "Alt+", "Win+", "Super+"]
    } else {
        &["⌘", "⇧", "⌥", "⌃"]
    };
    for s in &seen {
        for t in s.texts.iter().chain(s.described.iter().map(|(_, d)| d)) {
            for f in foreign {
                assert!(!t.contains(f), "{platform:?}, {}: {t:?} has {f:?}", s.shot);
            }
        }
    }
    let shot = |name: &str| {
        seen.iter()
            .find(|s| s.shot == name)
            .unwrap_or_else(|| panic!("no shot {name}"))
    };
    for (name, control, pc, mac_keys) in NAMED_KEYS {
        let want = if mac { mac_keys } else { pc };
        let found: Vec<_> = shot(name)
            .described
            .iter()
            .filter(|(l, _)| names(l, control))
            .collect();
        assert!(!found.is_empty(), "{platform:?}, {name}: no {control:?}");
        for (label, keys) in found {
            assert_eq!(keys, want, "{platform:?}, {name}: {label:?}");
        }
    }
    for (name, pc, mac_text) in SHORTCUT_TEXTS {
        let want = if mac { mac_text } else { pc };
        assert!(
            shot(name).texts.iter().any(|t| t == want),
            "{platform:?}, {name}: no {want:?}"
        );
    }
    for (name, keys) in &global {
        let want = if mac {
            name.replace("Ctrl+comma", "⌘,")
                .replace("Ctrl+", "⌘")
                .replace("Ctrl", "⌘")
                .replace("Shift+", "⇧")
        } else {
            name.to_string()
        };
        assert_eq!(keys, &want, "{platform:?}: Shortcuts for {name}");
    }
}

/// A Mac's Command key reaches the window as Ctrl, so every shortcut the window names reads as
/// a Mac writes it ("⌘D", "⇧Enter"), never "Ctrl+D", which a Mac user takes for the Control
/// key. Checked on every system, in a Mac's words.
#[test]
fn a_mac_reads_every_shortcut_in_its_own_notation() {
    i_slint_backend_testing::init_no_event_loop();
    assert_shortcut_words(Platform::MacOs);
}

/// Windows and Linux keep the window's words as they were: "Ctrl+D", "Shift+Enter".
#[test]
fn windows_and_linux_read_ctrl_and_shift_as_before() {
    i_slint_backend_testing::init_no_event_loop();
    assert_shortcut_words(Platform::Windows);
    assert_shortcut_words(Platform::Linux);
}

// ------------------------------------------------------------------ the Mac app's Info.plist

/// The keys of the Mac app's Info.plist under which macOS finds the reason it shows when it
/// asks whether Mizan may read files: in Desktop, in Documents, in Downloads, on a USB stick or
/// an external disk, on a network volume.
const REASON_KEYS: [&str; 5] = [
    "NSDesktopFolderUsageDescription",
    "NSDocumentsFolderUsageDescription",
    "NSDownloadsFolderUsageDescription",
    "NSRemovableVolumesUsageDescription",
    "NSNetworkVolumesUsageDescription",
];

/// The keys the Mac app's Info.plist never sets, each with what it would do.
const NEVER_KEYS: [(&str, &str); 4] = [
    (
        "NSSupportsSuddenTermination",
        "macOS could quit Mizan without asking, in the middle of grading",
    ),
    (
        "NSSupportsAutomaticTermination",
        "macOS could quit Mizan without asking, in the middle of grading",
    ),
    (
        "LSUIElement",
        "it hides Mizan from the Dock and the menu bar",
    ),
    (
        "LSBackgroundOnly",
        "it hides Mizan from the Dock and the menu bar",
    ),
];

/// The Mac app's Info.plist template, `packaging/macos/Info.plist.in`, as text without its
/// comments (`<!-- … -->`), which name the keys the app never sets to say why.
fn info_plist() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/macos/Info.plist.in");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut text = String::new();
    let mut rest = raw.as_str();
    while let Some(start) = rest.find("<!--") {
        text.push_str(&rest[..start]);
        let comment = &rest[start + 4..];
        let end = comment
            .find("-->")
            .expect("every comment in Info.plist.in ends (with -->)");
        rest = &comment[end + 3..];
    }
    text.push_str(rest);
    text
}

/// What follows `<key>{key}</key>` in `text`, from the next tag on. The key is there once:
/// `missing` says what would happen without it.
fn after_key<'a>(text: &'a str, key: &str, missing: &str) -> &'a str {
    let tag = format!("<key>{key}</key>");
    let mut found = text.match_indices(&tag);
    let Some((at, _)) = found.next() else {
        panic!("Info.plist.in has no {key}: {missing}");
    };
    assert!(
        found.next().is_none(),
        "Info.plist.in has {key} more than once"
    );
    text[at + tag.len()..].trim_start()
}

/// When macOS asks whether Mizan may read files in Desktop, Documents or Downloads, on a USB
/// stick or an external disk, or on a network volume, it shows the reason the app's Info.plist
/// gives under that place's key. Each place has one reason, which is text the app shows: in
/// plain words, with no section sign. The Info.plist also lets a Mac with two graphics chips
/// keep the one that uses less power, and sets none of the keys that let macOS quit the app on
/// its own or hide it from the Dock (`packaging/macos/Info.plist.in` says why each matters).
/// Checked on every system, in the template; build-app.sh checks the Info.plist it builds as
/// macOS reads it.
#[test]
fn the_mac_app_says_why_it_asks_for_files_in_plain_words() {
    let text = info_plist();
    let unsaid = "macOS would ask for access without saying why";
    for key in REASON_KEYS {
        let reason = after_key(&text, key, unsaid)
            .strip_prefix("<string>")
            .and_then(|s| s.split_once("</string>"))
            .map(|(reason, _)| reason)
            .unwrap_or_else(|| panic!("{key} has no reason after it (a <string>): {unsaid}"));
        assert!(
            !reason.trim().is_empty(),
            "the reason under {key} is empty: {unsaid}"
        );
        assert!(
            !reason.contains('§'),
            "the reason under {key} holds a section sign: {reason:?}"
        );
        assert_plain_text(reason, &format!("the reason under {key}"));
    }
    let power = "a Mac with two graphics chips would switch to the one that uses more power for \
                 as long as Mizan is open";
    let graphics = after_key(&text, "NSSupportsAutomaticGraphicsSwitching", power);
    assert!(
        graphics.starts_with("<true/>"),
        "NSSupportsAutomaticGraphicsSwitching is not <true/>: {power}"
    );
    for (key, why) in NEVER_KEYS {
        assert!(
            !text.contains(key),
            "Info.plist.in names {key}, which Mizan.app never sets: {why}"
        );
    }
}

/// What the core's and the engines' words would leave on a notice or a key-sheet row: the code
/// of a mark or of a check of the scores (an item's own code is shown beside these words, never
/// in them), the PDF format of a compact PDF, the check of a page code, the geometry of a scan.
const ENGINE_WORDS: [&str; 5] = ["MRK-", "SCO-", "JBIG2", "MAC-valid", "anisotropy"];

/// What Review and Setup say of what was found, once settled, each with where it is shown: the
/// headers of the queue's groups and the details of its rows, the notice on show (its title,
/// headline and lines) and the details of the key-sheet rows.
fn found_words(ui: &AppWindow) -> Vec<(String, String)> {
    settle();
    let rv = ui.global::<ReviewVM>();
    let mut words = Vec::new();
    for e in rv.get_queue().iter() {
        let place = if e.header {
            format!("the {} group's header", e.code)
        } else {
            format!("a {} row", e.code)
        };
        let t = if e.header { e.title } else { e.detail };
        words.push((place, t.to_string()));
    }
    words.push(("the notice's title".into(), rv.get_code_title().to_string()));
    words.push((
        "the notice's headline".into(),
        rv.get_notice_headline().to_string(),
    ));
    for l in rv.get_notice_lines().iter() {
        words.push((
            format!("the notice's {} line", l.label),
            l.value.to_string(),
        ));
    }
    for r in ui.global::<SetupVM>().get_ks_rows().iter() {
        words.push((format!("key-sheet row {}", r.q), r.detail.to_string()));
    }
    words
}

fn assert_found_in_words(ui: &AppWindow, what: &str) {
    for (place, t) in found_words(ui) {
        for w in ENGINE_WORDS {
            assert!(!t.contains(w), "{what}: {place} says {w:?}: {t:?}");
        }
    }
}

/// The notice on show keeps its code where it is deliberate: on its card, in its row's label and
/// at the head of its help.
fn assert_code_kept(ui: &AppWindow, code: &str, what: &str) {
    settle();
    let rv = ui.global::<ReviewVM>();
    assert_eq!(rv.get_code(), code, "{what}");
    let help = rv.get_help_text().to_string();
    assert!(help.starts_with(code), "{what}: {help}");
    let row = rv
        .get_queue()
        .iter()
        .find(|e| e.selected)
        .unwrap_or_else(|| panic!("{what}: the row on show"));
    assert!(row.a11y.contains(code), "{what}: {}", row.a11y);
}

/// Every lane of `exam` in Review: the first item of each group and every notice, opened, say
/// what was found in words, and each notice keeps its code.
fn walk_found<B: Backend + ?Sized>(
    shell: &Shell,
    backend: &RefCell<B>,
    ui: &AppWindow,
    exam: &ExamId,
) {
    shell.select_exam(exam);
    open(ui, Page::Review, "Review");
    for lane in Lane::ALL {
        shell.set_lane(lane);
        let groups = backend.borrow().review_queue(exam, lane).groups;
        for g in &groups {
            for (n, it) in g.items.iter().enumerate() {
                let notice = it.kind == shell_slint::backend::ReviewKind::Notice;
                if n > 0 && !notice {
                    continue;
                }
                shell.select_item(Some(it.id));
                let what = format!("{}, {lane:?}, {} {}", exam.0, g.code, it.label);
                assert_found_in_words(ui, &what);
                if notice {
                    assert_code_kept(ui, &g.code, &what);
                }
            }
        }
    }
}

/// The demo's notices say what was found in words: the headers of its groups, its rows and
/// each notice's title, headline and lines hold no code of a mark or a check of the scores and
/// none of the engines' words, and each notice keeps its code on its card, in its row's label
/// and at the head of its help.
#[test]
fn the_demo_notices_say_what_was_found_in_words() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    for exam in [shell_slint::demo::MATH101, shell_slint::demo::CS211] {
        walk_found(&shell, &*demo, &ui, &ExamId(exam.into()));
    }
    for shot in screenshot::SHOTS {
        screenshot::stage(&shell, &*demo, shot);
        assert_found_in_words(&ui, shot.name);
    }
}

/// A real exam's notices and the rows of a key read from key sheets say what was found in
/// words, as the screenshots stage them and item by item: no row of the key waits for the
/// instructor under the code of its check (SCO-027, SCO-003), and a notice keeps its own code.
#[test]
fn real_notices_and_key_sheet_rows_say_what_was_found_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let quiz = synth::Spec {
        sheets: 6,
        folder: "two-batch-quiz",
        ..synth::BARE
    };
    synth::build_in_two_batches(&quiz, &ws, 3);
    let final_spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    synth::build_with_key_sheets(&final_spec, &ws);
    let h = harness(AppBackend::workspace(&ws, "principal:words"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    walk_found(&h.shell, &*h.app, ui, &h.exam);
    let shots: Vec<screenshot::Shot> = screenshot::real_shots(&*h.app.borrow())
        .into_iter()
        .filter(|s| s.page == Page::Review || s.keysheet)
        .collect();
    let names: Vec<&str> = shots.iter().map(|s| s.name).collect();
    for name in ["review", "review-scoring", "setup-keysheet"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    for shot in &shots {
        screenshot::stage(&h.shell, &*h.app, shot);
        assert_found_in_words(ui, shot.name);
        if shot.name == "setup-keysheet" {
            let waiting: Vec<String> = ui
                .global::<SetupVM>()
                .get_ks_rows()
                .iter()
                .map(|r| r.detail.to_string())
                .filter(|d| !d.is_empty())
                .collect();
            assert_eq!(waiting.len(), 3, "{waiting:?}");
            for d in &waiting {
                assert!(codes_in(d).is_empty(), "{d}");
            }
            assert!(
                waiting[0].starts_with("several marks on a single-answer question"),
                "{waiting:?}"
            );
        }
    }
}

/// A one-page PDF whose page image is coded as a scanner's compact PDF (JBIG2), which the core
/// refuses to read: a few bytes of image data are enough, as it is refused before it is decoded.
fn compact_pdf() -> Vec<u8> {
    let (w_pt, h_pt) = (595.2756, 841.8898);
    let content = format!("q {w_pt} 0 0 {h_pt} 0 0 cm /Im0 Do Q");
    let mut out: Vec<u8> = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(
        &mut out,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w_pt} {h_pt}] /Resources << /XObject \
             << /Im0 5 0 R >> >> /Contents 4 0 R >>"
        )
        .as_bytes(),
    );
    obj(
        &mut out,
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len() + 1
        )
        .as_bytes(),
    );
    let data = [0u8; 16];
    let mut img = format!(
        "<< /Type /XObject /Subtype /Image /Width 1654 /Height 2339 /ColorSpace /DeviceGray \
         /BitsPerComponent 1 /Filter /JBIG2Decode /Length {} >>\nstream\n",
        data.len()
    )
    .into_bytes();
    img.extend_from_slice(&data);
    img.extend_from_slice(b"\nendstream");
    obj(&mut out, &img);
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A page scanned with the scanner's compact PDF setting, which the core refuses to read, is
/// titled and said in the words of the window's help: "Compact PDF", what the setting does and
/// that it is switched off to scan again. Its code stays on its card, in its row's label and at
/// the head of its help.
#[test]
fn a_compact_pdf_is_named_in_the_windows_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 4,
        folder: "compact-pdf",
        ..synth::BARE
    };
    let built = synth::build(&spec, dir.path());
    let more = dir.path().join("scans-compact-pdf-day2");
    std::fs::create_dir_all(&more).expect("folder");
    std::fs::write(more.join("compact.pdf"), compact_pdf()).expect("write the PDF");
    let mut p = ExamProject::open(&built.project, "principal:synthetic").expect("open");
    let add = omr_app::GradeOptions {
        threads: 0,
        project_dir: None,
        snapshot_utc: None,
        operator: "principal:synthetic".into(),
        max_pages: None,
        cancel: Default::default(),
    };
    p.add_scans(&[more], &add, &|_| {}).expect("the PDF added");
    p.close().expect("close");
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let q = h.app.borrow().review_queue(&h.exam, Lane::Capture);
    let g = q
        .groups
        .iter()
        .find(|g| g.code == "CAP-004")
        .expect("the compact PDF's notice");
    assert_eq!(g.title, "Compact PDF");
    let id = g.items[0].id;
    open(ui, Page::Review, "Review");
    h.shell.set_lane(Lane::Capture);
    h.shell.select_item(Some(id));
    settle();
    let rv = ui.global::<ReviewVM>();
    assert_eq!(rv.get_code_title(), "Compact PDF");
    assert_eq!(rv.get_notice_headline(), "Compact PDF");
    let detail = rv
        .get_notice_lines()
        .iter()
        .find(|l| l.label == "Detail")
        .map(|l| l.value.to_string());
    assert_eq!(
        detail.as_deref(),
        Some(
            "compact.pdf page 1: the scanner saved the page as a compact PDF, which can change \
             faint marks, so it is not graded; scan the sheets again with compact PDF off"
        )
    );
    let header = rv
        .get_queue()
        .iter()
        .find(|e| e.header && e.code == "CAP-004")
        .map(|e| e.title.to_string());
    assert_eq!(header.as_deref(), Some("Compact PDF"));
    let row = rv
        .get_queue()
        .iter()
        .find(|e| e.selected)
        .map(|e| e.detail.to_string());
    assert_eq!(row.as_deref(), Some("Compact PDF"));
    assert_found_in_words(ui, "the compact PDF");
    assert_code_kept(ui, "CAP-004", "the compact PDF");
}

/// A page on which the core does not find the exam's sheet (here a page of dark bars, nothing
/// like an answer sheet) is said in the window's words: what was not found, then what to do,
/// never how the engines look for a sheet (a bubble lattice, a correlation, corner tags).
#[test]
fn a_page_without_the_sheet_is_said_in_the_windows_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 4,
        folder: "no-sheet",
        ..synth::BARE
    };
    let built = synth::build(&spec, dir.path());
    let more = dir.path().join("scans-no-sheet-day2");
    std::fs::create_dir_all(&more).expect("folder");
    let bars = image::GrayImage::from_fn(1654, 2339, |x, y| {
        image::Luma([if (y / 120) % 2 == 1 && (150..1500).contains(&x) {
            40
        } else {
            245
        }])
    });
    let jpeg = omr_sim::capture::encode_jpeg(&bars, 88, 200).expect("jpeg");
    std::fs::write(more.join("bars.jpg"), jpeg).expect("write the page");
    let mut p = ExamProject::open(&built.project, "principal:synthetic").expect("open");
    let add = omr_app::GradeOptions {
        threads: 0,
        project_dir: None,
        snapshot_utc: None,
        operator: "principal:synthetic".into(),
        max_pages: None,
        cancel: Default::default(),
    };
    p.add_scans(&[more], &add, &|_| {}).expect("the page added");
    p.close().expect("close");
    let h = harness(AppBackend::project(&built.project, "principal:words").expect("open"));
    let ui = &h.ui;
    let q = h.app.borrow().review_queue(&h.exam, Lane::Capture);
    let g = q
        .groups
        .iter()
        .find(|g| g.code == "REG-001")
        .unwrap_or_else(|| {
            let codes: Vec<&str> = q.groups.iter().map(|g| g.code.as_str()).collect();
            panic!("no notice of the sheet not found: {codes:?}")
        });
    assert_eq!(g.title, "Sheet not found on the page");
    let id = g.items[0].id;
    open(ui, Page::Review, "Review");
    h.shell.set_lane(Lane::Capture);
    h.shell.select_item(Some(id));
    settle();
    let rv = ui.global::<ReviewVM>();
    let detail = rv
        .get_notice_lines()
        .iter()
        .find(|l| l.label == "Detail")
        .map(|l| l.value.to_string())
        .expect("the notice's detail");
    assert!(detail.starts_with("bars.jpg page 1: "), "{detail}");
    assert!(
        detail.ends_with(
            "; check that the page is this exam's answer sheet; rescan it flat and upright, or \
             choose Acknowledge to leave it out"
        ),
        "{detail}"
    );
    for w in ["lattice", "NCC", "corner tag", "degenerate"] {
        assert!(!detail.contains(w), "{w:?}: {detail}");
    }
    assert_found_in_words(ui, "the page without the sheet");
    assert_code_kept(ui, "REG-001", "the page without the sheet");
}
