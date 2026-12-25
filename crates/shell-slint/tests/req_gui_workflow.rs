//! The desktop workflow without the command line (G-3): file dialogs on every path field,
//! opening another exams folder, the file manager, and the settings kept between starts. The
//! window gets what the binary supplies from the operating system through a fake host (it
//! records each dialog asked for and answers from a queue, each folder shown and each save of
//! the preferences), and is driven as a user does: real pointer clicks and typed keys, on
//! synthetic exams (no real data).
//!
//! Each test runs on its own thread with its own Slint testing platform.

mod support;

use i_slint_backend_testing::{AccessibleLiveness, AccessibleRole, ElementHandle};
use omr_app::ExamProject;
use omr_app::define::Sheet;
use omr_app::propose::{Answer, Context, Given, propose};
use shell_slint::app_backend::AppBackend;
use shell_slint::backend::{Backend, ExamId};
use shell_slint::host::{PickKind, PickTarget, Prefs};
use shell_slint::platform::Platform;
use shell_slint::screenshot;
use shell_slint::ui::{
    App, AppWindow, ExamsVM, RemarkVM, ResultsVM, ReviewVM, ScanVM, SetupVM, Theme,
};
use slint::platform::Key;
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};
use support::a11::{
    all_texts, by_label, chord, click, near, one, said_in_bar, settle, special, tab, type_text,
    under, with_prefix,
};
use support::harness::{
    FakeHost, Harness, Held, grade, harness, harness_in, held_spawner, run_held, run_survey,
    settle_card,
};
use support::synthetic_exam::{self as synth, MIDTERM};
use support::synthetic_remark as remark;

/// An exams folder (`exams`) beside the scans of six synthetic sheets (`scans`), the window on
/// its Exams screen with the work it starts held.
struct Workspace {
    h: Harness,
    held: Held,
    ws: PathBuf,
    scans: PathBuf,
}

fn workspace(dir: &Path) -> Workspace {
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.join("scans"));
    let ws = dir.join("exams");
    std::fs::create_dir_all(&ws).expect("workspace");
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let h = harness_in(app);
    Workspace { h, held, ws, scans }
}

/// The status line, once the window has settled (a command that reads or writes files runs on
/// the window's next turn).
fn message(ui: &AppWindow) -> String {
    settle();
    ui.global::<App>().get_message().to_string()
}

/// Clicks into the field labelled `label` and types `text`, key by key.
fn type_into(ui: &AppWindow, label: &str, text: &str) {
    click(ui, &one(ui, label));
    type_text(ui, text);
}

/// Clicks the button labelled `label`.
fn press(ui: &AppWindow, label: &str) {
    click(ui, &one(ui, label));
}

/// Clicks Accept with nothing chosen: its label names the suggestion it records.
fn accept_suggestion(ui: &AppWindow) {
    let word = ui.global::<ReviewVM>().get_suggestion_word();
    press(ui, &format!("Accept {word}"));
}

/// The labels of every Browse… and Folder… button on show.
fn browse_buttons(ui: &AppWindow) -> Vec<String> {
    let mut v: Vec<String> = with_prefix(ui, "Browse for ")
        .into_iter()
        .chain(with_prefix(ui, "Choose a folder for "))
        .map(|(l, _)| l)
        .collect();
    v.sort();
    v
}

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|e| e.to_string()).collect()
}

/// The card's answer to "no answer key" that grades without one (these exams have none).
const PROVISIONAL: &str = "Grade with a provisional key (cannot be released)";

/// Types `fields` (label, text) on the open New-exam card, lets it check the scans, answers the
/// missing key with the provisional one and grades: the run is held.
fn grade_with_card(h: &Harness, held: &Held, fields: &[(&str, &str)]) {
    let ui = &h.ui;
    for (label, text) in fields {
        type_into(ui, label, text);
    }
    settle_card(h, held);
    press(ui, PROVISIONAL);
    press(ui, "Grade exam");
}

/// D1: without file dialogs (headless tests) no Browse button exists and typed paths grade as
/// before; given a host, every path field of the New-exam form has its buttons.
#[test]
fn no_host_hides_browse_buttons() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    assert!(ui.global::<ExamsVM>().get_new_open(), "the form opens");
    assert!(!ui.global::<App>().get_can_browse());
    assert_eq!(browse_buttons(ui), Vec::<String>::new());
    grade_with_card(
        &w.h,
        &w.held,
        &[("Scan files or folders", w.scans.to_str().unwrap())],
    );
    let msg = message(ui);
    assert!(msg.contains("Grading 6 scan files"), "{msg}");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    let d = w.h.app.borrow().dashboard();
    assert_eq!(d.exams.len(), 1);
    assert_eq!(d.exams[0].sheets_scanned, 6);

    // the desktop app's window: Browse… beside each path, Folder… for the scans
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    assert!(ui.global::<App>().get_can_browse());
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    let shown = [
        "Browse for Answer key file",
        "Browse for CLO mapping file",
        "Browse for Key sheets",
        "Browse for Roster file",
        "Browse for Scan files or folders",
        "Choose a folder for Scan files or folders",
    ];
    assert_eq!(browse_buttons(ui), texts(&shown));
    // the sheet and the exam's folder under Advanced options
    press(ui, "Advanced options");
    let mut all = texts(&shown);
    all.extend(texts(&[
        "Browse for Output folder",
        "Browse for Sheet template or spec file",
    ]));
    all.sort();
    assert_eq!(browse_buttons(ui), all);
    // each button says which dialog it opens: a folder's, or a file's
    for b in &all {
        let said = one(ui, b).accessible_description().unwrap_or_default();
        press(ui, b);
        let folder = host.last_request().kind == PickKind::Folder;
        let want = if folder {
            "Opens the folder dialog; the folder you choose fills the field"
        } else {
            "Opens the file dialog; what you choose fills the field"
        };
        assert_eq!(said, want, "{b}");
    }
    assert_eq!(
        one(ui, "Browse for Output folder").accessible_description(),
        Some("Opens the folder dialog; the folder you choose fills the field".into())
    );
}

/// D2: the scans picked in the dialog are graded exactly as picked, a `;` in a file name
/// included (typed, it would separate two paths); the dialog offers the scan types, opens in
/// the exams folder first and, from then on, where the scans were picked (saved).
#[test]
fn browse_fills_the_scans_field_with_the_picked_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    // a scanner's file name may hold a ;
    let odd = w.scans.join("batch;1.jpg");
    std::fs::rename(w.scans.join("scan-001.jpg"), &odd).expect("rename");
    let first = w.scans.join("scan-000.jpg");
    let last = w.scans.join("scan-002.jpg");
    press(ui, "New exam");
    host.will_pick(&[&first, &odd, &last]);
    press(ui, "Browse for Scan files or folders");
    let req = host.last_request();
    assert_eq!(req.target, PickTarget::NewScans);
    assert_eq!(req.kind, PickKind::Files);
    let (name, exts) = &req.filters[0];
    assert_eq!(name, "Scans");
    for e in ["pdf", "tif", "tiff", "jpg", "jpeg", "png"] {
        assert!(exts.iter().any(|x| x == e), "{e} offered: {exts:?}");
    }
    assert_eq!(
        req.start.as_deref(),
        Some(w.ws.as_path()),
        "the exams folder"
    );
    let shown = ui.global::<ExamsVM>().get_new_scans().to_string();
    assert_eq!(
        shown,
        format!("{}; {}; {}", first.display(), odd.display(), last.display())
    );
    let saved = host
        .saved
        .borrow()
        .last()
        .cloned()
        .expect("preferences saved");
    assert_eq!(saved.last_dirs.get("scans"), Some(&w.scans));
    // the picked files are checked at once, exactly as picked
    run_survey(&w.h, &w.held);
    assert_eq!(ui.global::<ExamsVM>().get_survey_state(), 2);
    let scans = one(ui, "Scans: 3 files — typed (3 student sheets)");
    assert_eq!(scans.accessible_role(), Some(AccessibleRole::Text));

    grade_with_card(&w.h, &w.held, &[("Number of questions", "30")]);
    let msg = message(ui);
    assert!(msg.contains("Grading 3 scan files"), "{msg}");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    let d = w.h.app.borrow().dashboard();
    assert_eq!(d.exams[0].sheets_scanned, 3);

    // the next exam's scans: a folder this time, the dialog opens where the scans were
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    press(ui, "Choose a folder for Scan files or folders");
    let req = host.last_request();
    assert_eq!(req.target, PickTarget::NewScanFolder);
    assert_eq!(req.kind, PickKind::Folder);
    assert!(req.filters.is_empty());
    assert_eq!(req.start.as_deref(), Some(w.scans.as_path()));
}

/// A dialog closed without a choice leaves what was typed, says once what to do when no dialog
/// appears, and the next click opens a dialog again.
#[test]
fn a_cancelled_dialog_keeps_the_typed_text() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", "~/typed scans");
    host.will_cancel();
    press(ui, "Browse for Scan files or folders");
    assert_eq!(host.requests.borrow().len(), 1);
    assert_eq!(ui.global::<ExamsVM>().get_new_scans(), "~/typed scans");
    let msg = message(ui);
    assert!(
        msg.contains("Nothing was chosen") && msg.contains("type the path"),
        "{msg}"
    );
    assert!(host.saved.borrow().is_empty(), "nothing to remember");
    press(ui, "Browse for Scan files or folders");
    assert_eq!(host.requests.borrow().len(), 2, "the dialog closed");
    assert_eq!(ui.global::<ExamsVM>().get_new_scans(), "~/typed scans");
}

/// Picked paths are used only while the field shows them: edited, it is read as typed.
#[test]
fn editing_a_picked_field_falls_back_to_typed_paths() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    press(ui, "New exam");
    host.will_pick(&[&w.scans.join("scan-000.jpg"), &w.scans.join("scan-001.jpg")]);
    press(ui, "Browse for Scan files or folders");
    assert!(ui.global::<ExamsVM>().get_new_scans().contains("; "));
    // the whole folder instead, typed over the picked files
    click(ui, &one(ui, "Scan files or folders"));
    chord(ui, Key::Control, "a");
    type_text(ui, w.scans.to_str().unwrap());
    assert_eq!(
        ui.global::<ExamsVM>().get_new_scans(),
        w.scans.to_str().unwrap()
    );
    grade_with_card(&w.h, &w.held, &[("Number of questions", "30")]);
    let msg = message(ui);
    assert!(msg.contains("Grading 6 scan files"), "{msg}");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().dashboard().exams[0].sheets_scanned, 6);
}

/// While a dialog is open, Browse clicks (of any field) open no other; its answer fills the
/// field it was opened for. A dialog that could not show at all does not block the next.
#[test]
fn browse_clicks_wait_for_the_open_dialog() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    press(ui, "New exam");
    host.hold.set(true);
    press(ui, "Browse for Answer key file");
    press(ui, "Browse for Answer key file");
    press(ui, "Browse for Roster file");
    assert_eq!(host.requests.borrow().len(), 1, "one dialog at a time");
    let key = w.ws.join("key.csv");
    host.will_pick(&[&key]);
    host.close();
    let ex = ui.global::<ExamsVM>();
    assert_eq!(ex.get_new_key(), key.to_str().unwrap());
    assert_eq!(ex.get_new_roster(), "");
    press(ui, "Browse for Roster file");
    assert_eq!(host.requests.borrow().len(), 2);
    assert_eq!(host.last_request().target, PickTarget::NewRoster);
    host.fail_held();
    assert_eq!(ex.get_new_roster(), "");
    press(ui, "Browse for Roster file");
    assert_eq!(host.requests.borrow().len(), 3, "the failed dialog closed");
}

/// Each file field of the New-exam form offers its own file types; the Remark import panel
/// offers Remark's graded exports only (its own files are never opened).
#[test]
fn roster_and_clo_browse_use_their_filters() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    press(ui, "New exam");
    press(ui, "Advanced options");
    let cases: [(&str, PickTarget, PickKind, &str, &[&str]); 5] = [
        (
            "Answer key file",
            PickTarget::NewKey,
            PickKind::File,
            "Key file",
            &["csv", "tsv", "txt"],
        ),
        (
            "Roster file",
            PickTarget::NewRoster,
            PickKind::File,
            "Roster",
            &["csv", "xlsx"],
        ),
        (
            "CLO mapping file",
            PickTarget::NewClo,
            PickKind::File,
            "CLO file",
            &["csv"],
        ),
        (
            "Key sheets",
            PickTarget::NewKeySheets,
            PickKind::Files,
            "Scans",
            omr_app::ingest::EXTENSIONS,
        ),
        (
            "Sheet template or spec file",
            PickTarget::NewSpec,
            PickKind::File,
            "Sheet spec",
            &["json"],
        ),
    ];
    for (label, target, kind, filter, exts) in cases {
        let file = dir.path().join(format!("{}.{}", target.name(), exts[0]));
        host.will_pick(&[&file]);
        press(ui, &format!("Browse for {label}"));
        let req = host.last_request();
        assert_eq!((req.target, req.kind), (target, kind), "{label}");
        assert_eq!(req.filters[0], (filter.to_string(), texts(exts)), "{label}");
        assert_eq!(
            req.filters.last().map(|f| f.0.as_str()),
            Some("All files"),
            "{label}"
        );
        assert_eq!(
            one(ui, label).accessible_value().unwrap_or_default(),
            file.to_str().unwrap(),
            "{label} shows the picked file"
        );
    }
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_new_roster().ends_with("new-roster.csv"));
    assert!(ex.get_new_clo().ends_with("new-clo.csv"));

    press(ui, "Import from Remark export…");
    assert!(ui.global::<RemarkVM>().get_new_panel());
    press(ui, "Browse for Remark workbooks");
    let req = host.last_request();
    assert_eq!(
        (req.target, req.kind),
        (PickTarget::RemarkBooks, PickKind::Files)
    );
    assert_eq!(
        req.filters,
        vec![("Remark exports".to_string(), texts(&["xlsx"]))]
    );
    press(ui, "Browse for Points file (optional)");
    assert_eq!(host.last_request().target, PickTarget::RemarkPoints);
}

/// A mistyped Remark workbook is refused naming it once, with the system's words and what to
/// check, never the system's error number: in the refusal and in the status line.
#[test]
fn a_mistyped_remark_workbook_is_named_once_without_the_systems_number() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let h = harness_in(AppBackend::workspace(&ws, "principal:a11"));
    let ui = &h.ui;
    press(ui, "New exam");
    press(ui, "Import from Remark export…");
    let typo = dir.path().join("remark").join("All_Sectoin_A.xlsx");
    type_into(ui, "Remark workbooks", typo.to_str().unwrap());
    press(ui, "Read export");
    let status = message(ui);
    let rm = ui.global::<RemarkVM>();
    assert!(rm.get_refused() && !rm.get_has(), "{status}");
    let path = typo.display().to_string();
    for t in [rm.get_refusal().to_string(), status] {
        assert_eq!(t.matches(path.as_str()).count(), 1, "{t}");
        assert!(t.contains("; check the path of the file"), "{t}");
        assert!(!t.contains("(os error") && !t.contains("i/o:"), "{t}");
    }
}

/// Setup's key file is read as one path: quoted as Explorer's "Copy as path" gives it, or
/// picked in the dialog.
#[test]
fn setup_replace_key_accepts_a_quoted_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("bare-quiz/project.omrproj");
    let def = synth::definition(&spec);
    grade(&def, &scans, &project);
    // the instructor's key file (one column per form), and a corrected one
    let key_csv = |first: u8| {
        let mut csv = format!("question,{}\n", def.forms.join(","));
        for q in 0..def.questions {
            csv.push_str(&(q + 1).to_string());
            for f in 0..def.forms.len() {
                let k = if q == 0 {
                    first
                } else {
                    synth::key(&spec, f, q)
                };
                csv.push(',');
                csv.push(char::from(b'A' + k));
            }
            csv.push('\n');
        }
        csv
    };
    let key = dir.path().join("key.csv");
    std::fs::write(&key, key_csv(synth::key(&spec, 0, 0))).unwrap();
    let fixed_dir = dir.path().join("keys; corrected");
    std::fs::create_dir_all(&fixed_dir).unwrap();
    let fixed = fixed_dir.join("key.csv");
    std::fs::write(&fixed, key_csv((synth::key(&spec, 0, 0) + 1) % 5)).unwrap();

    let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
    let ui = &h.ui;
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    click(ui, &tab(ui, "Setup"));
    press(ui, "Replace key…");
    assert!(ui.global::<SetupVM>().get_key_open());
    type_into(ui, "Key file", &format!("\"{}\"", key.display()));
    press(ui, "Replace and rescore");
    let msg = message(ui);
    assert!(
        msg.contains("in force") && msg.contains("rescored"),
        "{msg}"
    );
    let label = h.app.borrow().results(&h.exam).expect("results").key_label;
    assert!(!label.to_uppercase().contains("INFERRED"), "{label}");

    press(ui, "Replace key…");
    host.will_pick(&[&fixed]);
    press(ui, "Browse for Key file");
    let req = host.last_request();
    assert_eq!(
        (req.target, req.kind),
        (PickTarget::SetupKey, PickKind::File)
    );
    assert_eq!(
        req.filters[0],
        ("Key file".to_string(), texts(&["csv", "tsv", "txt"]))
    );
    assert_eq!(
        ui.global::<SetupVM>().get_key_path(),
        fixed.to_str().unwrap()
    );
    let before = msg;
    press(ui, "Replace and rescore");
    let msg = message(ui);
    assert!(msg.contains("in force") && msg != before, "{msg}");
}

/// Setup's key file given as the Excel workbook the instructor keeps it in is refused for what
/// it is, with how to save it as a key file, never by a rule about the layout of a key file;
/// the key in force stays.
#[test]
fn setup_refuses_a_workbook_given_as_the_key_for_what_it_is() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let mut wb = rust_xlsxwriter::Workbook::new();
    let sheet = wb.add_worksheet();
    sheet.write_string(0, 0, "question").expect("cell");
    sheet.write_string(0, 1, "key").expect("cell");
    for q in 1..=30u16 {
        sheet
            .write_number(u32::from(q), 0, f64::from(q))
            .expect("cell");
        sheet.write_string(u32::from(q), 1, "A").expect("cell");
    }
    let key = dir.path().join("key.xlsx");
    std::fs::write(&key, wb.save_to_buffer().expect("workbook")).expect("key file");
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let inferred = |h: &Harness| {
        let r = h.app.borrow().results(&h.exam).expect("results");
        r.key_label.to_uppercase().contains("INFERRED")
    };
    assert!(inferred(&h));
    click(ui, &tab(ui, "Setup"));
    press(ui, "Replace key…");
    type_into(ui, "Key file", key.to_str().unwrap());
    press(ui, "Replace and rescore");
    let msg = message(ui);
    assert!(
        msg.contains("workbook") && msg.contains("CSV UTF-8"),
        "{msg}"
    );
    assert!(!msg.contains("PK"), "{msg}");
    assert_eq!(shell_slint::words::technical(&msg), None, "{msg}");
    assert!(inferred(&h), "the key in force stays");
}

/// A cell Setup refuses is named where the refusal is said, on the cell editor's line and the
/// status line: by then Tab, or a click elsewhere, has the selection on another cell. A weight
/// and a note of question 1 × CLO2, and a key entry; the note's refusal names the cell once.
#[test]
fn setup_names_the_cell_it_refuses() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(
        &synth::Spec {
            sheets: 6,
            ..MIDTERM
        },
        dir.path(),
    );
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    click(ui, &tab(ui, "Setup"));
    let su = ui.global::<SetupVM>();
    // the mode's line: an item counts at its weight, never "the full item" (untrue below 1)
    assert_eq!(
        su.get_mapping_mode(),
        "Full mode: each mapped CLO counts the item at its weight"
    );
    // a weight above 1, committed by Tab: the cell editor shows the next cell
    click(ui, &one(ui, "Q01 CLO2 weight"));
    type_text(ui, "2");
    special(ui, Key::Tab);
    let said = message(ui);
    assert!(said.starts_with("Q01 × CLO2: "), "{said}");
    assert_eq!(su.get_error(), said.as_str(), "the cell editor's line");
    assert_eq!(su.get_sel_title(), "Q01 × CLO3");
    // a letter the exam does not use, in question 2's first key cell (Tab from question 1's
    // last weight reaches it)
    click(ui, &one(ui, "Q01 CLO4 weight"));
    special(ui, Key::Tab);
    type_text(ui, "z");
    let said = message(ui);
    assert!(said.starts_with("Q02 version A key: "), "{said}");
    assert_eq!(su.get_error(), said.as_str());
    // the answer the cell holds, typed again: nothing to change, and nothing refused any more
    let held = h.app.borrow().exam_setup(&h.exam).expect("setup").keys[0].answers[1].clone();
    type_text(ui, &held.to_lowercase());
    assert_eq!(su.get_error(), "");
    // a note for question 1 × CLO2, which has no weight
    click(ui, &one(ui, "Q01 CLO2 weight"));
    click(ui, &one(ui, "Note of Q01 × CLO2"));
    type_text(ui, "asked twice");
    special(ui, Key::Return);
    let said = message(ui);
    assert_eq!(
        said,
        "Q01 × CLO2: give the cell a weight first, then its note"
    );
    assert_eq!(su.get_error(), said.as_str());
}

/// Replacing the CLOs or approving the imported mapping empties the line where Setup said
/// which cell it refused: that refusal is not about the mapping in force any more.
#[test]
fn a_replaced_or_approved_mapping_clears_a_refused_cell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(
        &synth::Spec {
            sheets: 6,
            ..MIDTERM
        },
        dir.path(),
    );
    // the CLOs as another program exported them: rows to approve in Setup
    let clo = dir.path().join("clo-imported.csv");
    std::fs::write(
        &clo,
        "clo,domain,title,plo,questions,weight,note,source\n\
         CLO1,K,Describe linear data structures,K1,1-15,1,,Remark import\n\
         CLO2,K,Explain the complexity of standard algorithms,K2,16-30,1,,Remark import\n",
    )
    .expect("write");
    let mut app = AppBackend::project(&built.project, "principal:a11").expect("open");
    let exam = app.default_exam().expect("exam");
    app.replace_clos(&exam, &clo).expect("imported rows");
    let h = harness(app);
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    click(ui, &tab(ui, "Setup"));
    let su = ui.global::<SetupVM>();
    // question 1 × CLO2 given a weight above 1
    let refuse = || {
        click(ui, &one(ui, "Q01 CLO2 weight"));
        type_text(ui, "2");
        special(ui, Key::Return);
        settle();
        assert_ne!(su.get_error(), "", "the weight is refused");
    };
    refuse();
    press(ui, "Approve imported mappings");
    let said = message(ui);
    assert!(said.starts_with("Approved"), "{said}");
    assert_eq!(su.get_error(), "", "a refusal from before the approval");
    refuse();
    type_into(ui, "CLO file", clo.to_str().expect("path"));
    press(ui, "Replace CLOs");
    let said = message(ui);
    assert!(said.starts_with("Replaced the CLO mapping"), "{said}");
    assert_eq!(su.get_error(), "", "a refusal of the mapping replaced");
}

/// A quiz of twelve sheets with CLOs, graded with an inferred key, in an exams folder at `dir`;
/// the window on its Setup screen at 1600 × 1100, the work it starts held.
fn quiz_in_setup(dir: &Path) -> (Harness, Held, synth::Spec) {
    let spec = synth::Spec {
        sheets: 12,
        ..synth::QUIZ
    };
    let ws = exams_folder(&dir.join("exams"), &[&spec]);
    let (h, held, _host) = window_on(&ws);
    h.ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    click(&h.ui, &tab(&h.ui, "Setup"));
    (h, held, spec)
}

/// Question 1 × CLO2 given a weight above 1: Setup refuses it on the cell editor's line.
fn refuse_a_weight(ui: &AppWindow) {
    click(ui, &one(ui, "Q01 CLO2 weight"));
    type_text(ui, "2");
    special(ui, Key::Return);
    settle();
    assert_ne!(
        ui.global::<SetupVM>().get_error(),
        "",
        "the weight is refused"
    );
}

/// A key put in force from a key file empties the line where Setup said which cell it refused,
/// as a replaced or approved mapping does: the refusal is older than the key.
#[test]
fn a_key_from_a_key_file_clears_a_refused_cell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (h, _held, spec) = quiz_in_setup(dir.path());
    let ui = &h.ui;
    let key = dir.path().join("key.csv");
    key_file(&spec, &key);
    refuse_a_weight(ui);
    press(ui, "Replace key…");
    type_into(ui, "Key file", key.to_str().expect("path"));
    press(ui, "Replace and rescore");
    let said = message(ui);
    assert!(said.contains("in force"), "{said}");
    assert_eq!(
        ui.global::<SetupVM>().get_error(),
        "",
        "a refusal from before the key file"
    );
}

/// Key sheets read in Setup and confirmed empty the line where Setup said which cell it refused,
/// as the run that applies them starts: the refusal is older than their key.
#[test]
fn a_key_from_key_sheets_clears_a_refused_cell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (h, held, spec) = quiz_in_setup(dir.path());
    let ui = &h.ui;
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
    refuse_a_weight(ui);
    press(ui, "Read key from answer sheet…");
    type_into(
        ui,
        "Key-sheet files",
        &format!(
            "{};{}",
            keys[0].to_str().unwrap(),
            keys[1].to_str().unwrap()
        ),
    );
    press(ui, "Read key sheets");
    let said = message(ui);
    assert!(
        said.ends_with("nothing changes until you confirm"),
        "{said}"
    );
    press(ui, "Confirm every version");
    let said = message(ui);
    assert!(said.starts_with("Applying the key"), "{said}");
    assert_eq!(
        ui.global::<SetupVM>().get_error(),
        "",
        "a refusal from before the key sheets"
    );
    run_held(&h, &held);
    assert_eq!(ui.global::<SetupVM>().get_error(), "");
}

/// A key put in force from a Remark import empties the line where Setup said which cell it
/// refused: the refusal is older than the key.
#[test]
fn a_key_from_a_remark_import_clears_a_refused_cell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (h, _held, spec) = quiz_in_setup(dir.path());
    let ui = &h.ui;
    let books = remark::write_books_with(&spec, &dir.path().join("remark"), true);
    refuse_a_weight(ui);
    press(ui, "Import from Remark export…");
    one(ui, "Remark workbooks").set_accessible_value(
        books[..2]
            .iter()
            .map(|b| b.to_str().expect("path"))
            .collect::<Vec<_>>()
            .join(";"),
    );
    one(ui, "Read export").invoke_accessible_default_action();
    settle();
    let rm = ui.global::<RemarkVM>();
    // a small class may not tell an objective's questions apart: its split is then suggested
    if rm.get_refused() {
        one(ui, "Use the suggested points").invoke_accessible_default_action();
        settle();
    }
    assert!(rm.get_has() && rm.get_can_apply(), "{}", rm.get_applies());
    one(ui, "Apply key and points").invoke_accessible_default_action();
    let said = message(ui);
    assert!(said.contains("in force from the Remark import"), "{said}");
    assert_eq!(
        ui.global::<SetupVM>().get_error(),
        "",
        "a refusal from before the Remark import"
    );
}

/// Setup (key sheets, CLO file, Remark import), Scan (added scans, files or a folder) and the
/// parallel run (Remark's workbooks, the report folder) take picked paths too; picked
/// workbooks in a folder whose name holds a `;` are compared as picked.
#[test]
fn setup_scan_and_parallel_run_fields_browse() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let books = remark::write_books_with(&MIDTERM, &dir.path().join("remark; October"), true);
    let reports = dir.path().join("reports; October");
    std::fs::create_dir_all(&reports).unwrap();
    let app = AppBackend::project(&built.exam_dir, "principal:a11-instructor").expect("open");
    let h = harness_in(app);
    let ui = &h.ui;
    ui.window().set_size(slint::PhysicalSize::new(1440, 2400));
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));

    click(ui, &tab(ui, "Setup"));
    press(ui, "Browse for CLO file");
    assert_eq!(
        host.last_request().filters[0],
        ("CLO file".to_string(), texts(&["csv"]))
    );
    press(ui, "Read key from answer sheet…");
    let key_sheet = built.exam_dir.join("key-sheet.jpg");
    host.will_pick(&[&key_sheet]);
    press(ui, "Browse for Key-sheet files");
    let req = host.last_request();
    assert_eq!(
        (req.target, req.kind),
        (PickTarget::SetupKeySheets, PickKind::Files)
    );
    assert_eq!(req.filters[0].0, "Scans");
    assert_eq!(
        ui.global::<SetupVM>().get_ks_path(),
        key_sheet.to_str().unwrap()
    );
    press(ui, "Import from Remark export…");
    press(ui, "Browse for Remark workbooks");
    assert_eq!(host.last_request().target, PickTarget::RemarkBooks);

    click(ui, &tab(ui, "Scan"));
    press(ui, "Add scans…");
    press(ui, "Browse for Scan files or folders to add");
    assert_eq!(
        (host.last_request().target, host.last_request().kind),
        (PickTarget::AddScans, PickKind::Files)
    );
    let day2 = dir.path().join("day 2");
    host.will_pick(&[&day2]);
    press(ui, "Choose a folder for Scan files or folders to add");
    assert_eq!(host.last_request().kind, PickKind::Folder);
    assert_eq!(ui.global::<ScanVM>().get_add_path(), day2.to_str().unwrap());

    click(ui, &tab(ui, "Results"));
    press(ui, "Compare with Remark export…");
    let picked: Vec<&Path> = books.iter().map(PathBuf::as_path).collect();
    host.will_pick(&picked);
    press(ui, "Browse for Remark workbooks to compare");
    assert_eq!(host.last_request().target, PickTarget::CompareBooks);
    press(ui, "Compare");
    settle();
    let rm = ui.global::<RemarkVM>();
    assert!(
        rm.get_cmp_open() && !rm.get_cmp_refused(),
        "compared as picked: {}",
        message(ui)
    );
    host.will_pick(&[&reports]);
    assert!(
        one(ui, "Browse for Report folder")
            .accessible_description()
            .is_some_and(|d| d.starts_with("Opens the folder dialog")),
        "a folder's dialog"
    );
    press(ui, "Browse for Report folder");
    assert_eq!(
        (host.last_request().target, host.last_request().kind),
        (PickTarget::ParallelDir, PickKind::Folder)
    );
    press(ui, "Save report");
    assert!(
        message(ui).contains("Wrote the Restricted parallel-run report"),
        "{}",
        message(ui)
    );
    for f in omr_app::parallel::REPORT_FILES {
        assert!(reports.join(f).exists(), "{f} in the picked folder");
    }
}

/// A folder the window proposes below the home folder reads `~`, as the status bar writes it:
/// the parallel run's report folder (read back as the same folder).
#[test]
fn the_proposed_report_folder_reads_a_tilde() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let dir = tempfile::Builder::new()
        .prefix(".mizan-test-")
        .tempdir_in(&home)
        .expect("temp dir in the home folder");
    let built = synth::build(&MIDTERM, dir.path());
    let books = remark::write_books_with(&MIDTERM, &dir.path().join("remark"), true);
    let app = AppBackend::project(&built.exam_dir, "principal:a11-instructor").expect("open");
    let h = harness_in(app);
    let ui = &h.ui;
    ui.window().set_size(slint::PhysicalSize::new(1440, 2400));
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    click(ui, &tab(ui, "Results"));
    press(ui, "Compare with Remark export…");
    let picked: Vec<&Path> = books.iter().map(PathBuf::as_path).collect();
    host.will_pick(&picked);
    press(ui, "Browse for Remark workbooks to compare");
    press(ui, "Compare");
    settle();
    let rm = ui.global::<RemarkVM>();
    assert!(rm.get_cmp_open(), "{}", message(ui));
    let sep = std::path::MAIN_SEPARATOR;
    let report = built.exam_dir.join("parallel-run-remark");
    let rel = report.strip_prefix(&home).expect("below home").display();
    assert_eq!(rm.get_save_path(), format!("~{sep}{rel}"));
    assert_eq!(
        shell_slint::bind::one_path(&rm.get_save_path()),
        Some(report.clone())
    );
}

/// Turns the mouse wheel over the element labelled `label` by `dy` logical pixels (negative:
/// the content moves up, as scrolling down does).
fn wheel(ui: &AppWindow, label: &str, dy: f32) {
    let e = one(ui, label);
    let (p, sz) = (e.absolute_position(), e.size());
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(p.x + sz.width / 2.0, p.y + sz.height / 2.0),
            delta_x: 0.0,
            delta_y: dy,
        });
}

/// Every Browse… and Folder… button on show sits inside the window, and leaves its field room
/// for a path.
fn buttons_inside(ui: &AppWindow, what: &str) {
    let width = ui.window().size().width as f32;
    let height = ui.window().size().height as f32;
    let buttons: Vec<_> = with_prefix(ui, "Browse for ")
        .into_iter()
        .map(|(l, e)| (l["Browse for ".len()..].to_string(), e))
        .chain(
            with_prefix(ui, "Choose a folder for ")
                .into_iter()
                .map(|(l, e)| (l["Choose a folder for ".len()..].to_string(), e)),
        )
        .collect();
    assert!(!buttons.is_empty(), "{what}: no Browse button");
    for (field, b) in buttons {
        let (p, sz) = (b.absolute_position(), b.size());
        assert!(
            p.x >= 0.0 && p.x + sz.width <= width + 0.5 && p.y + sz.height <= height + 0.5,
            "{what}: the button of {field:?} ends at ({}, {}) past the window",
            p.x + sz.width,
            p.y + sz.height
        );
        let f = one(ui, &field);
        assert!(
            f.size().width >= 120.0,
            "{what}: {field:?} is {} px wide beside its buttons",
            f.size().width
        );
    }
}

/// With file dialogs, every screen's path fields and their buttons still fit the smallest
/// window, in both themes.
#[test]
fn browse_buttons_fit_the_smallest_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let books = remark::write_books_with(&MIDTERM, &dir.path().join("remark"), true);
    let ws = built.exam_dir.parent().map(Path::to_path_buf).expect("ws");
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11-instructor");
    app.set_spawner(spawn);
    let h = harness_in(app);
    let ui = &h.ui;
    ui.window().set_size(slint::PhysicalSize::new(1280, 800));
    h.shell.set_host(FakeHost::new().host(Prefs::default()));
    let (ex, su, rm) = (
        ui.global::<ExamsVM>(),
        ui.global::<SetupVM>(),
        ui.global::<RemarkVM>(),
    );
    for dark in [false, true] {
        ui.global::<shell_slint::ui::Theme>().set_dark(dark);
        let what = |screen: &str| format!("{screen}, dark {dark}");
        click(ui, &tab(ui, "Exams"));
        press(ui, "New exam");
        buttons_inside(ui, &what("New exam"));
        press(ui, "Advanced options");
        // the card scrolls to them in the smallest window, step by step (how far depends on
        // how tall the card's texts are, which the fonts decide)
        let height = ui.window().size().height as f32;
        for _ in 0..40 {
            let b = one(ui, "Browse for Output folder");
            if b.absolute_position().y + b.size().height <= height {
                break;
            }
            wheel(ui, "Advanced options", -60.0);
        }
        buttons_inside(ui, &what("New exam, advanced options"));
        wheel(ui, "Output folder", 4000.0);
        press(ui, "Advanced options");
        press(ui, "Import from Remark export…");
        buttons_inside(ui, &what("New exam, Remark import"));
        rm.set_new_panel(false);
        ex.set_new_open(false);

        click(ui, &tab(ui, "Setup"));
        buttons_inside(ui, &what("Setup"));
        press(ui, "Replace key…");
        buttons_inside(ui, &what("Setup, replace key"));
        su.set_key_open(false);
        press(ui, "Read key from answer sheet…");
        buttons_inside(ui, &what("Setup, key sheets"));
        su.set_ks_open(false);

        click(ui, &tab(ui, "Scan"));
        press(ui, "Add scans…");
        buttons_inside(ui, &what("Scan, add scans"));
        ui.global::<ScanVM>().set_add_open(false);

        click(ui, &tab(ui, "Results"));
        press(ui, "Compare with Remark export…");
        buttons_inside(ui, &what("Results, compare"));
        h.shell.remark_compare(
            &books
                .iter()
                .map(|b| b.display().to_string())
                .collect::<Vec<_>>()
                .join(";"),
        );
        assert!(rm.get_cmp_open(), "{}", message(ui));
        buttons_inside(ui, &what("Results, parallel run"));
        press(ui, "Back to results");
    }
}

// ------------------------------------------------------------------ exams folders (D3, D4)

/// A small exam (six sheets, the key inferred): CS 213 Quiz 1.
const QUIZ_1: synth::Spec = synth::Spec {
    sheets: 6,
    ..synth::BARE
};

/// Another small exam, graded earlier than [`QUIZ_1`]: CS 299 Quiz 9.
const QUIZ_9: synth::Spec = synth::Spec {
    course_code: "CS 299",
    course_title: "Compilers",
    course_title_ar: "المترجمات",
    title: "Quiz 9",
    date: "2026-09-30",
    snapshot: "2026-10-01T08:00:00Z",
    sheets: 6,
    seed: 20_261_020,
    folder: "cs299-quiz-9",
    ..synth::BARE
};

/// An exams folder holding the exams `specs`, graded from their synthetic sheets.
fn exams_folder(dir: &Path, specs: &[&synth::Spec]) -> PathBuf {
    std::fs::create_dir_all(dir).expect("exams folder");
    for s in specs {
        synth::build(s, dir);
    }
    dir.to_path_buf()
}

/// The window on the exams folder `ws`, with file dialogs and the file manager (the fake host),
/// the work it starts held.
fn window_on(ws: &Path) -> (Harness, Held, std::rc::Rc<FakeHost>) {
    window_on_listed(ws, || {})
}

/// [`window_on`], with `meanwhile` done once the exams folder is listed and before any exam in
/// it is opened.
fn window_on_listed(ws: &Path, meanwhile: impl FnOnce()) -> (Harness, Held, std::rc::Rc<FakeHost>) {
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(ws, "principal:a11");
    app.set_spawner(spawn);
    meanwhile();
    let h = harness_in(app);
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    (h, held, host)
}

/// The course codes of the exams table, top to bottom.
fn courses(ui: &AppWindow) -> Vec<String> {
    use slint::Model;
    let rows = ui.global::<ExamsVM>().get_rows();
    rows.iter().map(|r| r.code.to_string()).collect()
}

/// The navigation tab whose label starts with `label` (Review carries its open count).
fn tab_of(ui: &AppWindow, label: &str) -> ElementHandle {
    let tabs: Vec<_> = with_prefix(ui, label)
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.accessible_role() == Some(AccessibleRole::Tab))
        .collect();
    assert_eq!(tabs.len(), 1, "one tab labelled {label}…");
    tabs.into_iter().next().unwrap()
}

/// The preferences as the last save gave them.
fn last_saved(host: &FakeHost) -> Prefs {
    let saved = host.saved.borrow().last().cloned();
    saved.expect("the preferences were saved")
}

/// The exam's last event recorded by a person (engines record their own work after it).
fn last_actor(h: &Harness, exam: &ExamId) -> String {
    h.app
        .borrow()
        .with_project(exam, |p| {
            let events = p.store().expect("a store").events().expect("events");
            let last = events
                .iter()
                .rev()
                .find(|e| !e.actor_id.starts_with("engine:"));
            last.map(|e| e.actor_id.clone()).unwrap_or_default()
        })
        .expect("the exam is open")
}

/// D3: Open folder… (and Ctrl+O) chooses another exams folder in the folder dialog: its exams
/// are listed, the first one selected, and it is the folder opened next time.
#[test]
fn open_folder_lists_the_other_folders_exams_and_remembers_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fall = exams_folder(&dir.path().join("fall"), &[&QUIZ_1]);
    let spring = exams_folder(&dir.path().join("spring"), &[&QUIZ_9]);
    let (h, _held, host) = window_on(&fall);
    let ui = &h.ui;
    assert_eq!(courses(ui), ["CS 213"]);

    host.will_pick(&[&spring]);
    press(ui, "Open folder…");
    let req = host.last_request();
    assert_eq!(
        (req.target, req.kind),
        (PickTarget::Workspace, PickKind::Folder)
    );
    assert!(req.filters.is_empty());
    assert_eq!(courses(ui), ["CS 299"], "the other folder's exams");
    let app = ui.global::<App>();
    assert!(app.get_course().starts_with("CS 299"), "its exam is open");
    assert!(app.get_workspace().ends_with("spring"));
    let msg = message(ui);
    assert!(msg.contains("Opened") && msg.contains("1 exam"), "{msg}");
    let saved = last_saved(&host);
    assert_eq!(saved.workspace.as_deref(), Some(spring.as_path()));
    assert_eq!(saved.recent.first(), Some(&spring));
    // the next dialog opens beside the folder chosen
    assert_eq!(
        saved.last_dirs.get("folders"),
        Some(&dir.path().to_path_buf())
    );

    // Ctrl+O on the Exams screen; a dialog closed without a choice changes nothing
    host.will_cancel();
    chord(ui, Key::Control, "o");
    assert_eq!(host.requests.borrow().len(), 2, "Ctrl+O opens the dialog");
    assert_eq!(host.last_request().target, PickTarget::Workspace);
    assert_eq!(courses(ui), ["CS 299"]);
    // back to the first folder
    host.will_pick(&[&fall]);
    chord(ui, Key::Control, "o");
    assert_eq!(courses(ui), ["CS 213"]);
    let saved = last_saved(&host);
    assert_eq!(saved.workspace.as_deref(), Some(fall.as_path()));
    assert_eq!(saved.recent, vec![fall.clone(), spring.clone()]);
}

/// D3: choosing the folder of one exam opens the folder it sits in, with that exam selected
/// (not the newest).
#[test]
fn open_exam_folder_selects_that_exam() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1, &QUIZ_9]);
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let (h, _held, host) = window_on(&empty);
    let ui = &h.ui;
    assert!(courses(ui).is_empty());
    host.will_pick(&[&ws.join(QUIZ_9.folder)]);
    press(ui, "Open folder…");
    assert_eq!(courses(ui), ["CS 213", "CS 299"], "newest first");
    let ex = ui.global::<ExamsVM>();
    assert_eq!(ex.get_selected(), 1, "the exam chosen is selected");
    assert!(ex.get_drawer_open());
    assert_eq!(ex.get_drawer().code, "CS 299");
    assert!(ui.global::<App>().get_course().starts_with("CS 299"));
    let msg = message(ui);
    assert!(msg.contains("CS 299 Quiz 9 is selected"), "{msg}");
    assert_eq!(last_saved(&host).workspace.as_deref(), Some(ws.as_path()));

    // its project.omrproj chosen works the same; a folder with no exam is refused as it is
    host.will_pick(&[&ws.join(QUIZ_1.folder).join("project.omrproj")]);
    press(ui, "Open folder…");
    assert_eq!(ex.get_drawer().code, "CS 213");
    host.will_pick(&[&dir.path().join("nowhere")]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(msg.contains("no such folder"), "{msg}");
    assert_eq!(courses(ui), ["CS 213", "CS 299"], "nothing changed");
    assert_eq!(
        last_saved(&host).workspace.as_deref(),
        Some(ws.as_path()),
        "the folder opened next time is still the last one opened"
    );
}

/// D3: Refresh (F5) reads the folder again: an exam graded meanwhile (here, as the command
/// line would) is listed, and one whose folder was removed goes.
#[test]
fn refresh_shows_an_exam_graded_behind_the_apps_back() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    assert_eq!(courses(ui), ["CS 213"]);
    synth::build(&QUIZ_9, &ws);
    assert_eq!(courses(ui), ["CS 213"], "not read yet");
    special(ui, Key::F5);
    assert_eq!(courses(ui), ["CS 213", "CS 299"]);
    let msg = message(ui);
    assert!(msg.contains("2 exams") && msg.contains("1 new"), "{msg}");
    assert_eq!(
        ui.global::<ExamsVM>().get_drawer().code,
        "CS 213",
        "the exam open stays selected"
    );

    std::fs::remove_dir_all(ws.join(QUIZ_9.folder)).unwrap();
    press(ui, "Refresh the exams list (F5)");
    assert_eq!(courses(ui), ["CS 213"]);
    let msg = message(ui);
    assert!(msg.contains("1 no longer in the folder"), "{msg}");
    press(ui, "Refresh the exams list (F5)");
    assert!(message(ui).contains("nothing changed"), "{}", message(ui));
}

/// D3: Refresh (F5) tries again an exam that could not be opened: once its folder is put
/// right (here, an exam a newer version saved after the window listed it, restored from its
/// backup), it opens without starting Mizan again, and the status line says so by the exam's
/// name, once.
#[test]
fn refresh_opens_an_exam_that_could_not_be_opened() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let marker = ws.join(QUIZ_1.folder).join("project.omrproj/project.omr");
    let backup = std::fs::read(&marker).expect("project.omr");
    let (h, _held, _host) = window_on_listed(&ws, || {
        let mut v: serde_json::Value = serde_json::from_slice(&backup).expect("json");
        v["format_major"] = serde_json::json!(99);
        std::fs::write(&marker, serde_json::to_vec(&v).unwrap()).unwrap();
    });
    let ui = &h.ui;
    assert_eq!(
        courses(ui),
        ["CS 213"],
        "listed, though it cannot be opened"
    );
    assert!(h.app.borrow().closed(&h.exam).is_some(), "not opened");
    std::fs::write(&marker, &backup).unwrap();
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": CS 213 Quiz 1 opens now"), "{msg}");
    assert_eq!(h.app.borrow().closed(&h.exam), None, "{msg}");
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": nothing changed"), "{msg}");
}

/// D3: an exam named in Arabic that Refresh opens (one a newer version saved after the window
/// listed it, restored from its backup) is named as a run of its own (FSI … PDI), after its
/// exams folder, named in Arabic too, as one left-to-right run (LRI … PDI): the words after each
/// stay after it.
#[test]
fn refresh_names_an_arabic_exam_that_opens_now_in_its_place() {
    const ARABIC: synth::Spec = synth::Spec {
        course_code: "احص 101",
        course_title: "Introductory Statistics",
        course_title_ar: "مقدمة في الإحصاء",
        title: "اختبار قصير",
        folder: "احص-101-اختبار-قصير",
        sheets: 6,
        ..synth::BARE
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("مقررات").join("الاختبارات"), &[&ARABIC]);
    let marker = ws.join(ARABIC.folder).join("project.omrproj/project.omr");
    let backup = std::fs::read(&marker).expect("project.omr");
    let (h, _held, _host) = window_on_listed(&ws, || {
        let mut v: serde_json::Value = serde_json::from_slice(&backup).expect("json");
        v["format_major"] = serde_json::json!(99);
        std::fs::write(&marker, serde_json::to_vec(&v).unwrap()).unwrap();
    });
    let ui = &h.ui;
    assert!(h.app.borrow().closed(&h.exam).is_some(), "not opened");
    std::fs::write(&marker, &backup).unwrap();
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    let sep = std::path::MAIN_SEPARATOR;
    assert!(
        msg.starts_with("1 exam in \u{2066}")
            && msg.ends_with(&format!(
                "مقررات{sep}\u{200E}الاختبارات\u{2069}: \u{2068}احص 101 اختبار قصير\u{2069} opens now"
            )),
        "{msg:?}"
    );
    assert_eq!(h.app.borrow().closed(&h.exam), None, "{msg:?}");
}

/// D3: an exam folder that cannot be read (here, one whose snapshot was cut short behind the
/// app's back) is not listed, so it never opens half-read: the Exams screen names it under the
/// list with why and what to do (in the smallest window too, clear of the drawer that lies over
/// the table's edge there), Refresh (F5) says it could not be read (not that it left the
/// folder), Open folder… on it is refused with the same why, and once its folder is restored
/// it is listed again.
#[test]
fn an_exam_folder_that_cannot_be_read_is_named_with_why() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1, &QUIZ_9]);
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    smallest_window(ui);
    assert_eq!(courses(ui), ["CS 213", "CS 299"]);
    let session = ws
        .join(QUIZ_9.folder)
        .join("project.omrproj/cache/session.json");
    let saved = std::fs::read(&session).expect("session.json");
    std::fs::write(&session, &saved[..saved.len() / 2]).unwrap();
    press(ui, "Refresh the exams list (F5)");
    assert_eq!(
        courses(ui),
        ["CS 213"],
        "not listed, so it cannot be opened"
    );
    let msg = message(ui);
    assert!(
        msg.ends_with(": 1 exam folder could not be read: cs299-quiz-9"),
        "{msg}"
    );
    assert!(!msg.contains("no longer in the folder"), "{msg}");
    assert_eq!(
        ui.global::<App>().get_message_tone(),
        shell_slint::ui::Tone::Warning
    );
    // named under the list, with why and what to do: in the window, and clear of the drawer
    let notes = with_prefix(ui, "1 exam folder could not be read, so it is not listed:");
    let Some((note, shown)) = notes.first() else {
        panic!(
            "not named on the Exams screen: {:?}",
            support::a11::all_texts(ui)
        );
    };
    assert!(
        note.contains("\ncs299-quiz-9: SYS-011 the exam snapshot does not match the audit log")
            && note.contains("Restore"),
        "{note}"
    );
    assert!(ui.global::<ExamsVM>().get_drawer_open());
    let (at, size) = (shown.absolute_position(), shown.size());
    let drawer = 1280.0 - ui.global::<Theme>().get_drawer_width();
    assert!(
        size.height > 0.0
            && at.y >= 0.0
            && at.y + size.height <= 800.0
            && at.x + size.width <= drawer,
        "{note:?} lies at {at:?}, {size:?}: out of the 1280 × 800 window, or under the drawer \
         from x = {drawer}"
    );
    // chosen with Open folder…, it is refused with the same why
    host.will_pick(&[&ws.join(QUIZ_9.folder)]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(msg.contains("does not match the audit log"), "{msg}");
    assert_eq!(courses(ui), ["CS 213"]);

    // restored from its backup, it is listed again and no longer named
    std::fs::write(&session, &saved).unwrap();
    press(ui, "Refresh the exams list (F5)");
    assert_eq!(courses(ui), ["CS 213", "CS 299"]);
    let msg = message(ui);
    assert!(msg.ends_with(": 1 new"), "{msg}");
    assert!(with_prefix(ui, "1 exam folder could not be read").is_empty());
}

/// D3: an exams folder whose only exam cannot be read (here, one a newer version of Mizan
/// saved) is never said to have no exams yet: opening it names the exam folder, and the Exams
/// screen says why and what to do in place of an empty folder's welcome. Another folder opened
/// after it names nothing.
#[test]
fn a_folder_whose_exams_cannot_be_read_never_says_it_has_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fall = exams_folder(&dir.path().join("fall"), &[&QUIZ_1]);
    let spring = exams_folder(&dir.path().join("spring"), &[&QUIZ_9]);
    // the version its database was saved with, in the database's header, is a newer one
    let db = spring
        .join(QUIZ_9.folder)
        .join("project.omrproj/project.db");
    let mut bytes = std::fs::read(&db).expect("project.db");
    bytes[60..64].copy_from_slice(&99u32.to_be_bytes());
    std::fs::write(&db, bytes).unwrap();
    let (h, _held, host) = window_on(&fall);
    let ui = &h.ui;
    assert!(with_prefix(ui, "1 exam folder could not be read").is_empty());

    host.will_pick(&[&spring]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(!msg.contains("no exams in it yet"), "{msg}");
    assert!(
        msg.ends_with(": 1 exam folder could not be read: cs299-quiz-9"),
        "{msg}"
    );
    assert!(courses(ui).is_empty());
    assert!(
        by_label(ui, "No exams in this folder yet").is_empty(),
        "an exam folder is there"
    );
    one(ui, "No exam in this folder could be read");
    let notes = with_prefix(ui, "1 exam folder could not be read, so it is not listed:");
    let Some((note, _)) = notes.first() else {
        panic!(
            "not named on the Exams screen: {:?}",
            support::a11::all_texts(ui)
        );
    };
    assert!(
        note.ends_with(
            "\ncs299-quiz-9: This exam was saved by a newer version of Mizan, so this version \
             cannot open it. Update Mizan on this computer; nothing in the exam was changed"
        ),
        "{note}"
    );

    host.will_pick(&[&fall]);
    press(ui, "Open folder…");
    assert_eq!(courses(ui), ["CS 213"]);
    assert!(with_prefix(ui, "1 exam folder could not be read").is_empty());
}

/// D3: however many exam folders cannot be read (here, sixteen saved by a newer version of
/// Mizan, as when an older Mizan opens the folder again), the Exams screen names them in a few
/// lines: the folders that could not be read for the same reason are named together, three of
/// them and how many more, and the reason is said once. The note, the exam listed beside them
/// and the drawer's buttons stay inside the smallest window, above the status bar.
#[test]
fn many_exam_folders_that_cannot_be_read_are_named_in_a_few_lines() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1, &QUIZ_9]);
    // the version its database was saved with, in the database's header, is a newer one; so
    // in fifteen more exam folders
    let package = ws.join(QUIZ_9.folder).join("project.omrproj");
    let mut db = std::fs::read(package.join("project.db")).expect("project.db");
    db[60..64].copy_from_slice(&99u32.to_be_bytes());
    std::fs::write(package.join("project.db"), &db).unwrap();
    for i in 1..=15 {
        let copy = ws.join(format!("cs3{i:02}-quiz")).join("project.omrproj");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("project.db"), &db).unwrap();
        std::fs::copy(package.join("project.omr"), copy.join("project.omr")).unwrap();
    }
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    smallest_window(ui);
    assert_eq!(courses(ui), ["CS 213"]);
    let notes = with_prefix(
        ui,
        "16 exam folders could not be read, so they are not listed:",
    );
    let Some((note, shown)) = notes.first() else {
        panic!(
            "not named on the Exams screen: {:?}",
            support::a11::all_texts(ui)
        );
    };
    assert!(
        note.ends_with(
            "\ncs299-quiz-9, cs301-quiz, cs302-quiz and 13 more: This exam was saved by a newer \
             version of Mizan, so this version cannot open it. Update Mizan on this computer; \
             nothing in the exam was changed"
        ),
        "{note}"
    );
    let bottom = 800.0 - ui.global::<Theme>().get_status_bar_height();
    let (at, size) = (shown.absolute_position(), shown.size());
    assert!(
        at.y >= 0.0 && at.y + size.height <= bottom,
        "{note:?} lies at {at:?}, {size:?}: past the status bar at y = {bottom}"
    );
    for label in ["Open results", "Exam setup"] {
        fits(ui, label);
    }
    // the status line names three of them too
    host.will_pick(&[&ws]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(
        msg.ends_with(
            ": 1 exam; 16 exam folders could not be read: cs299-quiz-9, cs301-quiz, cs302-quiz \
             and 13 more"
        ),
        "{msg}"
    );
}

/// A copy of the exam whose `project.omrproj` is `package` in the exam folder `to`, as a newer
/// version of Mizan saved it (the version in its database's header is a newer one): an exam
/// folder this version cannot read.
fn newer_copy(package: &Path, to: &Path) {
    let copy = to.join("project.omrproj");
    std::fs::create_dir_all(&copy).expect("exam folder");
    let mut db = std::fs::read(package.join("project.db")).expect("project.db");
    db[60..64].copy_from_slice(&99u32.to_be_bytes());
    std::fs::write(copy.join("project.db"), &db).expect("project.db");
    std::fs::copy(package.join("project.omr"), copy.join("project.omr")).expect("project.omr");
}

/// D3: Refresh (F5) names an exam folder that cannot be read once, when it finds it: the next
/// Refresh says nothing changed, while the Exams screen still names it under the list, and a
/// folder found later is named alone.
#[test]
fn refresh_names_an_exam_folder_that_cannot_be_read_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1, &QUIZ_9]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let package = ws.join(QUIZ_9.folder).join("project.omrproj");
    let session = package.join("cache/session.json");
    let saved = std::fs::read(&session).expect("session.json");
    std::fs::write(&session, &saved[..saved.len() / 2]).unwrap();
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(
        msg.ends_with(": 1 exam folder could not be read: cs299-quiz-9"),
        "{msg}"
    );

    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": nothing changed"), "{msg}");
    let notes = with_prefix(ui, "1 exam folder could not be read, so it is not listed:");
    let Some((note, _)) = notes.first() else {
        panic!("no longer named on the Exams screen: {:?}", all_texts(ui));
    };
    assert!(note.contains("\ncs299-quiz-9: "), "{note}");

    newer_copy(&package, &ws.join("cs301-quiz"));
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(
        msg.ends_with(": 1 exam folder could not be read: cs301-quiz"),
        "{msg}"
    );
    let notes = with_prefix(
        ui,
        "2 exam folders could not be read, so they are not listed:",
    );
    let Some((note, _)) = notes.first() else {
        panic!("not named on the Exams screen: {:?}", all_texts(ui));
    };
    assert!(
        note.contains("\ncs299-quiz-9: ") && note.contains("\ncs301-quiz: "),
        "{note}"
    );
}

/// Takes away the right to list a folder until dropped: every permission on Unix, a deny entry
/// for everyone on Windows. `None` where the folder can be listed even so (as root).
struct Locked(PathBuf);

impl Locked {
    fn new(dir: &Path) -> Option<Self> {
        let locked = Locked(dir.to_path_buf());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).expect("locked");
        }
        #[cfg(windows)]
        icacls(dir, &["/deny", "*S-1-1-0:(RD)"]);
        std::fs::read_dir(dir).is_err().then_some(locked)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
        #[cfg(windows)]
        icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
    }
}

/// Changes the access rights of a folder with the system's own tool.
#[cfg(windows)]
fn icacls(dir: &Path, args: &[&str]) {
    let _ = std::process::Command::new("icacls")
        .arg(dir)
        .args(args)
        .output();
}

/// A folder of the exams folder that can no longer be listed (its access taken away) is named by
/// its own name when Refresh (F5) finds it, as a folder whose exams are not listed, never as an
/// exam's folder; the exam in it is not said to be gone. The next Refresh says nothing changed,
/// and once the folder can be listed again its exam is listed again.
#[test]
fn refresh_names_a_folder_it_cannot_list_by_itself() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let sec2 = ws.join("sec2");
    synth::build(&QUIZ_9, &sec2);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    assert_eq!(courses(ui), ["CS 213", "CS 299"]);
    let Some(locked) = Locked::new(&sec2) else {
        eprintln!("skipped: this user lists a folder without the right to (root)");
        return;
    };
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": 1 folder could not be read: sec2"), "{msg}");
    assert!(!msg.contains("no longer in the folder"), "{msg}");
    assert_eq!(courses(ui), ["CS 213"]);
    let notes = with_prefix(
        ui,
        "1 folder could not be read, so the exams in it are not listed:",
    );
    let Some((note, _)) = notes.first() else {
        panic!("not named on the Exams screen: {:?}", all_texts(ui));
    };
    assert!(
        note.ends_with(
            "\nsec2: Mizan may not open it. Ask for access to it, then press Refresh (F5) on the \
             Exams screen"
        ),
        "{note}"
    );
    assert!(!note.contains("exam's folder"), "{note}");

    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": nothing changed"), "{msg}");

    drop(locked);
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": 1 new"), "{msg}");
    assert_eq!(courses(ui), ["CS 213", "CS 299"]);
}

/// The folders a system keeps for itself on a USB stick (`System Volume Information`, which no
/// user may list; a trash, here holding an exam deleted into it) are left out of the exams list,
/// as the scan walk leaves them out: Refresh (F5) names the other folder it cannot list, in the
/// status line and under the list, and never them; the deleted exam is not listed.
#[test]
fn the_exams_list_leaves_out_the_folders_a_system_keeps_for_itself() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    synth::build(&QUIZ_9, &ws.join("$RECYCLE.BIN"));
    let system = ws.join("System Volume Information");
    let sec2 = ws.join("sec2");
    for f in [&system, &sec2] {
        std::fs::create_dir_all(f).expect("folder");
    }
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let (Some(_system), Some(_sec2)) = (Locked::new(&system), Locked::new(&sec2)) else {
        eprintln!("skipped: this user lists a folder without the right to (root)");
        return;
    };
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(msg.ends_with(": 1 folder could not be read: sec2"), "{msg}");
    let notes = with_prefix(
        ui,
        "1 folder could not be read, so the exams in it are not listed:",
    );
    let Some((note, _)) = notes.first() else {
        panic!("not named on the Exams screen: {:?}", all_texts(ui));
    };
    assert!(
        note.ends_with(
            "\nsec2: Mizan may not open it. Ask for access to it, then press Refresh (F5) on the \
             Exams screen"
        ),
        "{note}"
    );
    for t in all_texts(ui) {
        assert!(!t.contains("System Volume Information"), "{t}");
    }
    assert_eq!(
        courses(ui),
        ["CS 213"],
        "the exam in the trash is not listed"
    );
}

/// An exams folder that cannot itself be listed (its access taken away) is named once by the
/// status line, which says it could not be read: read again with Refresh (F5), and chosen with
/// Open folder…
#[test]
fn an_exams_folder_that_cannot_be_listed_is_named_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fall = exams_folder(&dir.path().join("fall-2026"), &[]);
    let spring = exams_folder(&dir.path().join("spring-2026"), &[]);
    let (h, _held, host) = window_on(&fall);
    let ui = &h.ui;
    let (Some(_fall), Some(_spring)) = (Locked::new(&fall), Locked::new(&spring)) else {
        eprintln!("skipped: this user lists a folder without the right to (root)");
        return;
    };
    press(ui, "Refresh the exams list (F5)");
    let msg = message(ui);
    assert!(
        msg.matches("fall-2026").count() == 1
            && msg.starts_with("0 exams in ")
            && msg.ends_with("fall-2026: it could not be read"),
        "{msg}"
    );

    host.will_pick(&[&spring]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(
        msg.matches("spring-2026").count() == 1
            && msg.starts_with("Opened ")
            && msg.ends_with("spring-2026: it could not be read"),
        "{msg}"
    );
}

/// D3: an exam folder that cannot be read and has a long name (here 120 characters) is named
/// by its last characters, as the status bar shortens a path, on the Exams screen and in the
/// status line, so why it could not be read stays in view.
#[test]
fn a_long_exam_folder_name_is_shortened() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let long = format!("cs299-quiz-9-{}-section-171-copy", "x".repeat(90));
    assert_eq!(long.chars().count(), 120);
    newer_copy(
        &ws.join(QUIZ_1.folder).join("project.omrproj"),
        &ws.join(&long),
    );
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    let notes = with_prefix(ui, "1 exam folder could not be read, so it is not listed:");
    let Some((note, _)) = notes.first() else {
        panic!("not named on the Exams screen: {:?}", all_texts(ui));
    };
    assert!(!note.contains(&long), "{note}");
    let line = note.lines().nth(1).expect("the folder's line");
    let (name, why) = line.split_once(": ").expect("the folder, then why");
    assert!(
        why.starts_with("This exam was saved by a newer version of Mizan"),
        "{line}"
    );
    let tail = name.trim_start_matches(['…', std::path::MAIN_SEPARATOR]);
    assert!(
        name.starts_with('…')
            && name.chars().count() <= 48
            && tail.ends_with("-section-171-copy")
            && long.ends_with(tail),
        "{name}"
    );
    host.will_pick(&[&ws]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(
        msg.ends_with(&format!(
            ": 1 exam; 1 exam folder could not be read: {name}"
        )),
        "{msg}"
    );
}

/// D3: while an exam is being graded the folder stays: opening another is refused with what to
/// do, and works once the run has ended.
#[test]
fn opening_a_folder_is_refused_while_grading() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[("Scan files or folders", w.scans.to_str().unwrap())],
    );
    assert!(w.h.app.borrow().grading_in_progress());
    click(ui, &tab(ui, "Exams"));
    host.will_pick(&[&other]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(
        msg.contains("is being graded") && msg.contains("when the Scan screen says"),
        "{msg}"
    );
    assert_eq!(courses(ui).len(), 1, "the run's exam is still listed");
    assert!(ui.global::<App>().get_workspace().ends_with("exams"));
    assert_eq!(
        last_saved(&host).workspace,
        None,
        "nothing opened, nothing remembered"
    );

    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    host.will_pick(&[&other]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(msg.contains("no exams in it yet"), "{msg}");
    assert!(courses(ui).is_empty());
    one(ui, "No exams in this folder yet");
}

/// D3: an exam named in Arabic, graded into an exams folder named in Arabic, keeps its place in
/// the window's English sentences, and so do its folders. The exam's name is a run of its own
/// (FSI … PDI): the words after it stay after it, and a sentence that begins with it still
/// reads left to right. A folder is one left-to-right run (LRI … PDI), a left-to-right mark
/// after each separator: its folders stay in their order, and what follows stays out of it.
/// Without the marks each sentence reads as it is written.
#[test]
fn an_arabic_exam_and_its_folders_keep_their_place_in_a_sentence() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let ws = dir.path().join("مقررات").join("الاختبارات");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let (h, held, host) = window_on(&ws);
    let ui = &h.ui;
    let sep = std::path::MAIN_SEPARATOR;
    let (name, folder) = ("احص 101 اختبار قصير", "احص-101-اختبار-قصير");
    press(ui, "New exam");
    grade_with_card(
        &h,
        &held,
        &[
            ("Scan files or folders", scans.to_str().unwrap()),
            ("Exam title", "اختبار قصير"),
            ("Course code", "احص 101"),
        ],
    );
    // the status line names the exam's new folder whole, as one run
    let msg = message(ui);
    assert!(
        msg.contains("into \u{2066}")
            && msg.contains(&format!(
                "{sep}\u{200E}الاختبارات{sep}\u{200E}{folder}\u{2069}"
            )),
        "{msg:?}"
    );
    let grading = format!("Grading 6 scan files into {}", ws.join(folder).display());
    assert!(
        shell_slint::bidi::plain(&msg).starts_with(&grading),
        "{msg:?}"
    );

    // a refusal that begins with the exam being graded
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    click(ui, &tab(ui, "Exams"));
    host.will_pick(&[&other]);
    press(ui, "Open folder…");
    assert_eq!(
        message(ui),
        format!(
            "\u{2068}{name}\u{2069} is being graded: open another folder when the Scan screen \
             says it is complete"
        )
    );

    // the run's notice: its title names the exam, its text the folder of the exports
    run_held(&h, &held);
    assert_eq!(h.app.borrow().grading_error(), None);
    let (title, text, _) = notice(ui);
    assert_eq!(title, format!("\u{2068}{name}\u{2069} is graded"));
    let exports = text
        .split(" · ")
        .find(|t| t.starts_with("exports in "))
        .unwrap_or_else(|| panic!("no folder of the exports: {text:?}"));
    assert!(
        exports.starts_with("exports in \u{2066}")
            && exports.ends_with(&format!("الاختبارات{sep}\u{200E}{folder}\u{2069}")),
        "{exports:?}"
    );

    // the exam's folder opened: the exams folder it lies in, then the exam, selected
    host.will_pick(&[&ws.join(folder)]);
    press(ui, "Open folder…");
    let msg = message(ui);
    assert!(
        msg.starts_with("Opened \u{2066}")
            && msg.ends_with(&format!(
                "مقررات{sep}\u{200E}الاختبارات\u{2069}: 1 exam; \u{2068}{name}\u{2069} is selected"
            )),
        "{msg:?}"
    );
    // and the status bar names the exams folder as one run
    let bar = ui.global::<App>().get_workspace().to_string();
    assert!(
        bar.starts_with('\u{2066}') && bar.ends_with("الاختبارات\u{2069}"),
        "{bar:?}"
    );

    // the exam's folder shown in the file manager: the status line names it whole, as one run
    press(ui, "Open exam folder");
    let shown = host
        .revealed
        .borrow()
        .last()
        .cloned()
        .expect("a folder shown");
    let msg = message(ui);
    assert!(
        msg.starts_with("Opened \u{2066}")
            && msg.ends_with(&format!("الاختبارات{sep}\u{200E}{folder}\u{2069}")),
        "{msg:?}"
    );
    assert_eq!(
        shell_slint::bidi::plain(&msg),
        format!("Opened {}", shown.display())
    );
}

/// D3: another folder opened saves and closes the exams open: the project is free for another
/// program and its signed checkpoint covers the last decision.
#[test]
fn switching_folders_closes_open_projects() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fall = exams_folder(&dir.path().join("fall"), &[&QUIZ_1]);
    let spring = dir.path().join("spring");
    std::fs::create_dir_all(&spring).unwrap();
    let (h, _held, host) = window_on(&fall);
    let ui = &h.ui;
    let package = fall.join(QUIZ_1.folder).join("project.omrproj");
    let checkpoint = |p: &ExamProject| {
        let st = p.store().expect("a store");
        st.latest_checkpoint().expect("readable").map(|c| c.seq)
    };
    let graded = h
        .app
        .borrow()
        .with_project(&h.exam, checkpoint)
        .flatten()
        .expect("grading ended with a checkpoint");
    // a decision after it
    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    let head = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            p.store().unwrap().events().unwrap().last().map(|e| e.seq)
        })
        .flatten()
        .expect("events");
    assert!(
        head > graded,
        "the decision is recorded after the checkpoint"
    );
    // held open here: another program could not write it
    assert!(ExamProject::open(&package, "principal:other").is_err());

    click(ui, &tab(ui, "Exams"));
    host.will_pick(&[&spring]);
    press(ui, "Open folder…");
    assert!(message(ui).contains("Opened"), "{}", message(ui));
    let p = ExamProject::open(&package, "principal:other").expect("free to open read-write");
    let closed = checkpoint(&p).expect("a checkpoint");
    assert!(
        closed >= head,
        "the close signed a checkpoint over the decision: {closed} < {head}"
    );
}

/// The `--project` exam's folder is not the exams folder: New exam grades beside it.
#[test]
fn project_mode_grades_new_exams_beside_the_exam_not_inside_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let exam_dir = ws.join(QUIZ_1.folder);
    let scans = synth::write_scans(&QUIZ_9, &dir.path().join("scans"));
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::project(&exam_dir, "principal:a11").expect("open");
    app.set_spawner(spawn);
    assert_eq!(app.workspace_dir().as_deref(), Some(ws.as_path()));
    let h = harness(app);
    let ui = &h.ui;
    assert!(ui.global::<App>().get_workspace().ends_with("exams"));
    press(ui, "New exam");
    grade_with_card(
        &h,
        &held,
        &[
            ("Scan files or folders", scans.to_str().unwrap()),
            ("Course code", "CS 299"),
        ],
    );
    let msg = message(ui);
    assert!(msg.contains("Grading 6 scan files"), "{msg}");
    assert!(
        !msg.contains(&format!(
            "{}{}",
            exam_dir.display(),
            std::path::MAIN_SEPARATOR
        )),
        "{msg}"
    );
    run_held(&h, &held);
    assert_eq!(h.app.borrow().grading_error(), None);
    let graded: Vec<PathBuf> = std::fs::read_dir(&ws)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("project.omrproj").is_dir())
        .collect();
    assert_eq!(graded.len(), 2, "the new exam beside the first: {graded:?}");
    assert!(
        std::fs::read_dir(&exam_dir)
            .unwrap()
            .filter_map(Result::ok)
            .all(|e| !e.path().join("project.omrproj").exists()),
        "nothing graded inside the exam's folder"
    );
}

/// D3: the drawer shows the exam's folder (its project and exports) in the file manager.
#[test]
fn drawer_open_exam_folder_reveals_the_exam_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let h = harness_in(app);
    let ui = &h.ui;
    assert!(ui.global::<ExamsVM>().get_drawer_open());
    assert!(
        by_label(ui, "Open exam folder").is_empty(),
        "no file manager, no button"
    );
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    press(ui, "Open exam folder");
    let shown = host.revealed.borrow().clone();
    assert_eq!(shown, vec![ws.join(QUIZ_1.folder)]);
    assert!(shown[0].join("project.omrproj").is_dir());
    assert!(message(ui).contains("Opened"), "{}", message(ui));
}

/// D3: Results' export bar writes the exports and shows the folder they are in.
#[test]
fn results_open_exports_folder_reveals_the_folder_with_results_csv() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    press(ui, "Export…");
    press(ui, "Write all exports");
    let said = message(ui);
    assert!(said.contains("Wrote"), "{said}");
    press(ui, "Open exports folder");
    let shown = host.revealed.borrow().clone();
    assert_eq!(shown, vec![ws.join(QUIZ_1.folder)]);
    let names: Vec<String> = std::fs::read_dir(&shown[0])
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let written = |start: &str, end: &str| -> Vec<&String> {
        names
            .iter()
            .filter(|n| n.starts_with(start) && n.ends_with(end))
            .collect()
    };
    assert_eq!(
        written("results", ".csv").len(),
        1,
        "the results file is in the folder shown"
    );
    // the files to open to read or print are named (a CSV opened in Excel loses the leading
    // zeros of student numbers, and Arabic, on some systems); the CSVs are for other programs
    for (start, end) in [("results", ".xlsx"), ("report", ".html")] {
        let file = written(start, end);
        assert_eq!(file.len(), 1, "{names:?}");
        assert!(said.contains(file[0].as_str()), "{said}");
    }
    assert!(said.contains("the .csv files are for"), "{said}");
}

/// Only folders reach the file manager: the exams folder from Settings, never a file; an exam
/// being graded has no folder yet, so nothing is shown for it. Settings' button names the file
/// manager: Explorer on Windows, Finder on a Mac (checked on every system with a Mac's words).
#[test]
fn reveal_never_receives_a_file_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    // an exam being graded: selected, but no folder to show
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[("Scan files or folders", w.scans.to_str().unwrap())],
    );
    click(ui, &tab(ui, "Exams"));
    press(ui, "Open exam folder");
    assert!(host.revealed.borrow().is_empty());
    assert!(message(ui).contains("no folder yet"), "{}", message(ui));
    run_held(&w.h, &w.held);
    press(ui, "Open exam folder");
    click(ui, &tab(ui, "Settings"));
    let label = ui.global::<App>().get_reveal_label().to_string();
    let expected = if cfg!(windows) {
        "Show in Explorer"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show folder"
    };
    assert_eq!(label, expected);
    press(ui, &label);
    // a Mac's words, whatever system runs the test: the button names Finder
    w.h.shell.set_platform(Platform::MacOs);
    assert_eq!(ui.global::<App>().get_reveal_label(), "Show in Finder");
    press(ui, "Show in Finder");
    let shown = host.revealed.borrow().clone();
    assert_eq!(shown.len(), 3);
    assert_eq!(shown[1], w.ws, "the exams folder");
    assert_eq!(shown[2], w.ws, "the exams folder, shown in Finder");
    for p in &shown {
        assert!(p.is_dir(), "{} is a folder", p.display());
    }
}

/// A folder the file manager cannot show is named once, by the window, with why in the file
/// manager's words (which leave the folder out), as a warning: here the exams folder, shown
/// from Settings.
#[test]
fn a_folder_the_file_manager_cannot_show_is_named_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let h = harness_in(AppBackend::workspace(&ws, "principal:a11"));
    let ui = &h.ui;
    h.shell.set_host(shell_slint::host::Host {
        reveal: Some(std::rc::Rc::new(|_: &Path| {
            Err("it does not exist".to_string())
        })),
        ..Default::default()
    });
    click(ui, &tab(ui, "Settings"));
    press(ui, &ui.global::<App>().get_reveal_label());
    // as it reads: a folder with Arabic in its path (a user's name) is given direction marks
    assert_eq!(
        shell_slint::bidi::plain(&message(ui)),
        format!("Cannot show the folder {}: it does not exist", ws.display())
    );
    assert_eq!(
        format!("{:?}", ui.global::<App>().get_message_tone()),
        "Warning"
    );
}

/// D3: Settings shows the exams folder, changes it in the folder dialog and remembers it.
#[test]
fn settings_change_opens_another_exams_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fall = exams_folder(&dir.path().join("fall"), &[&QUIZ_1]);
    let spring = exams_folder(&dir.path().join("spring"), &[&QUIZ_9]);
    let (h, _held, host) = window_on(&fall);
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    assert!(ui.global::<App>().get_workspace().ends_with("fall"));
    host.will_pick(&[&spring]);
    press(ui, "Change the exams folder…");
    assert_eq!(courses(ui), ["CS 299"]);
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Exams);
    assert_eq!(
        last_saved(&host).workspace.as_deref(),
        Some(spring.as_path())
    );
}

/// D4: an empty folder offers what to do: New exam, another folder (the folder dialog), the
/// Remark import and the demo; the folder button needs the dialog.
#[test]
fn empty_workspace_shows_no_exams_yet_with_four_actions() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    one(ui, "No exams in this folder yet");
    assert!(
        by_label(ui, "Open another folder…").is_empty(),
        "no folder dialog, no button"
    );
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    one(ui, "See a demo");
    press(ui, "New exam…");
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_new_open(), "the form opens");
    press(ui, "Cancel");
    assert!(!ex.get_new_open());
    host.will_cancel();
    press(ui, "Open another folder…");
    assert_eq!(host.last_request().target, PickTarget::Workspace);
    one(ui, "No exams in this folder yet");
    press(ui, "Import from Remark export…");
    assert!(ex.get_new_open());
    assert!(ui.global::<RemarkVM>().get_new_panel(), "the Remark import");
}

/// D3: the Settings keymap lists the keys of the exams folder, Ctrl+O and F5, where they work,
/// and the About card speaks of the exams' folders, as the window does everywhere else: each
/// keeps a copy of its scans.
#[test]
fn settings_keymap_lists_the_folder_keys() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    click(ui, &tab(ui, "Settings"));
    one(ui, "Exams: open folder · refresh");
    let note = ui.global::<App>().get_data_note().to_string();
    assert!(
        note.contains("a copy of its scans") && !note.contains("workspace"),
        "{note}"
    );
}

/// D4: a status filter that hides every exam says so and shows them all again in one click.
#[test]
fn filter_hiding_every_row_offers_show_all() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    press(ui, "Released, 0");
    assert!(courses(ui).is_empty());
    one(ui, "No exams with this status");
    press(ui, "Show all exams");
    assert_eq!(courses(ui), ["CS 213"]);
    assert_eq!(ui.global::<ExamsVM>().get_filter(), 0);
    assert!(by_label(ui, "No exams with this status").is_empty());
}

/// Every control for folders and settings sits inside the smallest window, in both themes.
#[test]
fn folder_and_settings_controls_fit_the_smallest_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    // a long folder name: Settings shows it on two lines
    let long = dir
        .path()
        .join("Final exams of the fall term, Computer Science");
    let ws = exams_folder(&long, &[&QUIZ_1]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    ui.window().set_size(slint::PhysicalSize::new(1280, 800));
    let inside = |label: &str, what: &str| {
        let e = one(ui, label);
        let (p, sz) = (e.absolute_position(), e.size());
        assert!(
            p.x >= 0.0 && p.y >= 0.0 && p.x + sz.width <= 1280.5 && p.y + sz.height <= 800.5,
            "{what}: {label:?} at ({}, {}) size {}x{} is outside the window",
            p.x,
            p.y,
            sz.width,
            sz.height
        );
    };
    for dark in [false, true] {
        ui.global::<Theme>().set_dark(dark);
        let what = format!("dark {dark}");
        click(ui, &tab(ui, "Exams"));
        for l in [
            "Open folder…",
            "Refresh the exams list (F5)",
            "New exam",
            "Open exam folder",
            "Scan and recognise",
        ] {
            inside(l, &what);
        }
        click(ui, &tab(ui, "Results"));
        // release is blocked (the key is inferred): the long reason never widens the screen
        assert!(ui.global::<ResultsVM>().get_release_blocked());
        let toggle = if dark { "Light theme" } else { "Dark theme" };
        for l in ["Release results…", toggle] {
            inside(l, &what);
        }
        press(ui, "Export…");
        for l in ["Write all exports", "Open exports folder", "Close"] {
            inside(l, &what);
        }
        press(ui, "Close");
        click(ui, &tab(ui, "Settings"));
        let reveal = ui.global::<App>().get_reveal_label().to_string();
        for l in [
            "Your name in the audit trail",
            "Save your name",
            "Change the exams folder…",
            reveal.as_str(),
            "Show blank-bubble overlays",
            "Write exports after grading",
        ] {
            inside(l, &what);
        }
        for bar in ElementHandle::find_by_element_type_name(ui, "StatusBar") {
            let (p, sz) = (bar.absolute_position(), bar.size());
            assert!(
                p.y + sz.height <= 800.5,
                "{what}: Settings' status bar ends at {} past the window",
                p.y + sz.height
            );
        }
    }
}

// ------------------------------------------------------------------ settings (D9)

/// Clicks into the field labelled `label`, selects what it holds and types `text` over it.
fn retype(ui: &AppWindow, label: &str, text: &str) {
    click(ui, &one(ui, label));
    chord(ui, Key::Control, "a");
    special(ui, Key::Backspace);
    type_text(ui, text);
}

/// D9: the name given in Settings is recorded on the next decision (in the exam open now and
/// in exams opened later) and kept for the next start.
#[test]
fn operator_name_is_recorded_on_the_next_decision() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let other = exams_folder(&dir.path().join("other"), &[&QUIZ_9]);
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    let app = ui.global::<App>();
    assert_eq!(app.get_operator_name(), "a11", "the name recorded now");
    retype(ui, "Your name in the audit trail", "  Huda   A ");
    press(ui, "Save your name");
    let msg = message(ui);
    assert!(
        msg.contains("Huda A") && msg.contains("from now on"),
        "{msg}"
    );
    assert_eq!(app.get_user_name(), "Huda A");
    assert_eq!(app.get_user_initials(), "HA");
    assert_eq!(app.get_operator_name(), "Huda A", "as recorded");
    assert_eq!(last_saved(&host).operator.as_deref(), Some("Huda A"));

    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    assert_eq!(last_actor(&h, &h.exam), "principal:Huda A");

    // an exam opened after the change records it too; Enter in the field saves as well
    host.will_pick(&[&other]);
    click(ui, &tab(ui, "Exams"));
    press(ui, "Open folder…");
    let exam = h.app.borrow().default_exam().expect("an exam");
    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    assert_eq!(last_actor(&h, &exam), "principal:Huda A");
    click(ui, &tab(ui, "Settings"));
    retype(ui, "Your name in the audit trail", "هدى");
    special(ui, Key::Return);
    assert_eq!(app.get_user_name(), "هدى");
    assert_eq!(last_saved(&host).operator.as_deref(), Some("هدى"));
}

/// D9: a name typed but never saved is not shown as the name recorded: the field says so while
/// it differs, decisions keep the name saved, and Settings shown again shows that name.
#[test]
fn an_unsaved_name_is_not_shown_as_recorded() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    let app = ui.global::<App>();
    click(ui, &tab(ui, "Settings"));
    retype(ui, "Your name in the audit trail", "Huda Alharbi");
    one(
        ui,
        "Not saved yet: press Save or Enter. Until then decisions are recorded as a11",
    );
    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    assert_eq!(last_actor(&h, &h.exam), "principal:a11");
    assert!(host.saved.borrow().is_empty(), "nothing saved");
    click(ui, &tab(ui, "Settings"));
    assert_eq!(app.get_operator_name(), "a11");
    assert_eq!(
        one(ui, "Your name in the audit trail")
            .accessible_value()
            .as_deref(),
        Some("a11")
    );
    one(ui, "Your name, recorded on every decision from now on");
}

/// D9: a name that is empty, too long or holds a colon is refused and changes nothing.
#[test]
fn bad_operator_names_are_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    for (name, why) in [
        ("Huda: A", "colon"),
        ("   ", "type the name"),
        (&"x".repeat(65), "at most 64 characters"),
    ] {
        retype(ui, "Your name in the audit trail", name);
        press(ui, "Save your name");
        let msg = message(ui);
        assert!(
            msg.starts_with("Your name: ") && msg.contains(why),
            "{name:?}: {msg}"
        );
        assert_eq!(
            ui.global::<App>().get_message_tone(),
            shell_slint::ui::Tone::Warning
        );
        assert_eq!(ui.global::<App>().get_user_name(), "a11", "{name:?}");
    }
    assert!(host.saved.borrow().is_empty(), "nothing saved");
    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    assert_eq!(last_actor(&h, &h.exam), "principal:a11");
}

/// D9: the theme, reduced motion, one-key review and the blank-bubble overlays are saved as
/// they are changed, and the next start applies them.
#[test]
fn theme_choice_is_saved() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let theme = ui.global::<Theme>();
    let app = ui.global::<App>();
    click(ui, &tab(ui, "Settings"));
    press(ui, "Dark theme setting");
    assert!(theme.get_dark());
    assert_eq!(last_saved(&host).theme.as_deref(), Some("dark"));
    // the top bar's switch saves too
    press(ui, "Light theme");
    assert!(!theme.get_dark());
    assert_eq!(last_saved(&host).theme.as_deref(), Some("light"));
    press(ui, "Dark theme");
    assert_eq!(last_saved(&host).theme.as_deref(), Some("dark"));

    assert!(theme.get_reduce_motion(), "the harness reduces motion");
    press(ui, "Reduce motion");
    assert!(!theme.get_reduce_motion());
    assert!(!last_saved(&host).reduce_motion);
    press(ui, "Reduce motion");
    assert!(last_saved(&host).reduce_motion);
    press(ui, "Single-key shortcuts");
    assert!(!app.get_single_key());
    assert!(!last_saved(&host).single_key);
    press(ui, "Show blank-bubble overlays");
    assert!(app.get_show_all_default());
    let saved = last_saved(&host);
    assert!(saved.show_all_default);
    assert_eq!(
        (
            saved.theme.as_deref(),
            saved.reduce_motion,
            saved.single_key
        ),
        (Some("dark"), true, false)
    );

    // the next start: the window as it opens, given these preferences
    theme.set_dark(false);
    theme.set_reduce_motion(false);
    app.set_single_key(true);
    app.set_show_all_default(false);
    w.h.shell.set_host(FakeHost::new().host(saved));
    assert!(theme.get_dark() && theme.get_reduce_motion());
    assert!(!app.get_single_key() && app.get_show_all_default());
    w.h.shell.set_host(FakeHost::new().host(Prefs::default()));
    assert!(theme.get_dark(), "no theme saved: the window keeps its own");
    assert!(app.get_single_key());
}

/// D9: a save of the settings that fails is said, with why: the change applies until Mizan is
/// closed. It is said once while saves fail (what is said after it stays), again once a save
/// has worked, and last when the change says its own words first (a name, an exams folder).
#[test]
fn a_settings_save_that_fails_is_said() {
    const UNSAVED: &str =
        "Your settings could not be saved (the disk is full): they apply until you close Mizan.";
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    let other = dir.path().join("other");
    for d in [&ws, &other] {
        std::fs::create_dir_all(d).expect("exams folder");
    }
    let h = harness_in(AppBackend::workspace(&ws, "principal:a11"));
    let ui = &h.ui;
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    let app = ui.global::<App>();
    let full = || *host.fails.borrow_mut() = Some("the disk is full".into());
    let works = || *host.fails.borrow_mut() = None;
    click(ui, &tab(ui, "Settings"));

    full();
    press(ui, "Dark theme setting");
    assert!(ui.global::<Theme>().get_dark(), "the theme applies");
    assert_eq!(last_saved(&host).theme.as_deref(), Some("dark"));
    assert_eq!(message(ui), UNSAVED);
    assert_eq!(app.get_message_tone(), shell_slint::ui::Tone::Warning);
    // said once: the name saved next says its own words
    retype(ui, "Your name in the audit trail", "Huda A");
    press(ui, "Save your name");
    assert_eq!(app.get_user_name(), "Huda A", "the name applies");
    assert_eq!(last_saved(&host).operator.as_deref(), Some("Huda A"));
    let msg = message(ui);
    assert!(
        msg.contains("Huda A") && msg.contains("from now on"),
        "{msg}"
    );

    // a save that works ends it: the next that fails is said, after the name's own words
    works();
    press(ui, "Light theme setting");
    assert_eq!(last_saved(&host).theme.as_deref(), Some("light"));
    full();
    retype(ui, "Your name in the audit trail", "Huda Alharbi");
    press(ui, "Save your name");
    assert_eq!(app.get_user_name(), "Huda Alharbi");
    assert_eq!(message(ui), UNSAVED);

    // and after the words of another exams folder, opened
    works();
    press(ui, "Dark theme setting");
    full();
    host.will_pick(&[&other]);
    press(ui, "Change the exams folder…");
    assert!(app.get_workspace().ends_with("other"), "the folder opens");
    assert_eq!(
        last_saved(&host).workspace.as_deref(),
        Some(other.as_path())
    );
    assert_eq!(message(ui), UNSAVED);
}

/// The window says which build it is. Settings' About card names its version; a test build,
/// one the university has not signed, also says so in the window's title and with a mark in the
/// rail, on every screen. A build from source has neither, and the demo keeps its own mark
/// alone. The version takes the engine's row, so the About card keeps its height.
#[test]
fn the_window_says_which_build_it_is() {
    use omr_app::build::Build;
    const MARK: &str = "Test build: not signed by the university";
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    assert_eq!(
        app.get_build(),
        omr_app::build::current().line(),
        "the window starts with this program's build"
    );
    let source = Build {
        version: "0.1.0",
        commit: None,
        test: false,
    };
    let test = Build {
        version: "0.1.0-preview.5",
        commit: Some("8fca75d"),
        test: true,
    };
    // the height of the card titled "About"
    let about = || {
        let p = one(ui, "About").absolute_position();
        ElementHandle::find_by_element_type_name(ui, "Card")
            .find(|c| {
                let (q, sz) = (c.absolute_position(), c.size());
                (q.x..q.x + sz.width).contains(&p.x) && (q.y..q.y + sz.height).contains(&p.y)
            })
            .expect("the About card")
            .size()
            .height
    };
    smallest_window(ui);
    w.h.shell.set_build(&source);
    click(ui, &tab(ui, "Settings"));
    one(ui, "Version");
    fits(ui, "0.1.0 · built from source");
    assert_eq!(app.get_window_title(), "Mizan");
    assert!(
        by_label(ui, MARK).is_empty(),
        "a build from source has no mark"
    );
    let tall = about();

    w.h.shell.set_build(&test);
    fits(ui, "0.1.0-preview.5 · test build · 8fca75d");
    assert_eq!(app.get_window_title(), "Mizan (test build)");
    assert_eq!(about(), tall, "the About card keeps its height");
    for screen in [
        "Exams", "Setup", "Scan", "Review", "Results", "Outcomes", "Settings",
    ] {
        click(ui, &tab(ui, screen));
        fits(ui, MARK);
    }

    // the demo's own mark says its data is invented; a second mark would only crowd the rail
    let demo_ui = AppWindow::new().expect("window");
    let demo: std::rc::Rc<std::cell::RefCell<dyn Backend>> = std::rc::Rc::new(
        std::cell::RefCell::new(shell_slint::demo::DemoBackend::new()),
    );
    let shell = shell_slint::bind::Shell::bind(&demo_ui, demo);
    demo_ui.show().expect("show");
    shell.set_build(&test);
    assert_eq!(
        with_prefix(&demo_ui, "Demo data: ").len(),
        1,
        "the demo's mark"
    );
    assert!(
        by_label(&demo_ui, MARK).is_empty(),
        "no test-build mark in the demo"
    );
    assert_eq!(
        demo_ui.global::<App>().get_window_title(),
        "Mizan (test build)"
    );
}

// ------------------------------------------------------------------ the New-exam card (D5)

/// The value of the card's row `label` ("Questions: 30 — the sheets (…)"), as read aloud (a
/// question or note on the field starts the same, without the source).
fn card_row(ui: &AppWindow, label: &str) -> String {
    let rows: Vec<String> = with_prefix(ui, &format!("{label}: "))
        .into_iter()
        .map(|(l, _)| l)
        .filter(|l| l.contains(" — "))
        .collect();
    assert_eq!(rows.len(), 1, "one card row {label}: {rows:?}");
    rows[0].clone()
}

/// The card's row `label` as it reads, from what the card shows: a row scrolled out of the
/// card's view (below open options, or with a run's notice on show) is not in the tree.
fn card_value(ui: &AppWindow, label: &str) -> String {
    let rows = ui.global::<ExamsVM>().get_card_values();
    let row = rows.iter().find(|v| v.label == label);
    row.map(|v| v.a11y.to_string()).unwrap_or_default()
}

/// True when the button labelled `label` can be pressed.
fn enabled(ui: &AppWindow, label: &str) -> bool {
    one(ui, label).accessible_enabled() != Some(false)
}

/// D5: the scans picked are checked at once in the background, with progress and a way to stop;
/// when the check ends every value of the card shows its source and evidence, the question
/// that stops grading carries its one-click answers, and the notes stay folded until asked for.
#[test]
fn the_survey_runs_at_once_and_fills_the_card() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    assert!(!enabled(ui, "Grade exam"), "nothing to grade yet");
    host.will_pick(&[&w.scans]);
    press(ui, "Choose a folder for Scan files or folders");
    // checking: no pause needed, a picked folder is checked at once
    assert!(w.h.app.borrow().surveying());
    assert_eq!(ex.get_survey_state(), 1);
    one(ui, "Stop checking");
    assert!(!enabled(ui, "Grade exam"));
    let why = one(ui, "Grade exam")
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(why.starts_with("Checking the scans"), "{why}");
    assert!(
        card_row(ui, "Scans").contains("not checked yet"),
        "{}",
        card_row(ui, "Scans")
    );

    run_survey(&w.h, &w.held);
    assert_eq!(ex.get_survey_state(), 2);
    assert!(by_label(ui, "Stop checking").is_empty());
    assert!(
        ex.get_survey_text().starts_with("Checked 6 pages in "),
        "{}",
        ex.get_survey_text()
    );
    for (label, value) in [
        ("Scans", "Scans: 6 files — typed (6 student sheets)"),
        ("Questions", "Questions: 30 — the sheets (sheets: rows 1–30"),
        ("Options", "Options: 5 — the sheet"),
        ("Cancel mode", "Cancel mode: Erase to change — the sheet"),
        ("Student ID", "Student ID: IAU student number — the sheet"),
        ("Answer key", "Answer key: none — default"),
    ] {
        let row = card_row(ui, label);
        assert!(row.starts_with(value), "{row}");
    }
    // the blank fields show what they will grade
    assert_eq!(ex.get_h_questions().proposed, "30 · the sheets");
    // the open question, its answers, and Grade exam waiting with it
    let asks = ex.get_card_asks();
    assert_eq!(asks.row_count(), 1);
    let ask = asks.row_data(0).unwrap();
    assert_eq!(ask.label, "Answer key");
    for choice in [
        "Choose a key file…",
        "Import from Remark…",
        "Key sheets…",
        PROVISIONAL,
    ] {
        one(ui, choice);
    }
    assert!(!enabled(ui, "Grade exam"));
    // the field's label says what is missing, once
    let block = ex.get_new_block().to_string();
    assert!(
        block.starts_with("Answer key: choose the key file"),
        "{block}"
    );
    assert!(!block.contains("key: no answer key"), "{block}");
    assert!(
        block.ends_with("(the results cannot be released until the real key replaces it)"),
        "{block}"
    );
    // a row is read with the marker shown beside it: the question, a note
    let key = card_row(ui, "Answer key");
    assert!(key.ends_with(", question"), "{key}");
    let noted = ex
        .get_card_values()
        .iter()
        .find(|v| v.state == 1)
        .expect("a value with a note");
    assert!(noted.a11y.ends_with(", note"), "{}", noted.a11y);
    assert!(
        card_row(ui, "Options").ends_with("printed)"),
        "nothing to say"
    );
    // the notes, folded: the toggle is read as it shows, with the count
    let n = ex.get_card_notes().row_count();
    assert!(n > 0);
    assert!(by_label(ui, "Notes").is_empty(), "named as shown");
    let notes = one(ui, &format!("Show notes ({n})"));
    assert_eq!(notes.accessible_expanded(), Some(false));
    let note = ex.get_card_notes().row_data(0).unwrap();
    let note_text = format!("{}: {}", note.label, note.text);
    assert!(by_label(ui, &note_text).is_empty(), "folded");
    click(ui, &notes);
    assert_eq!(
        one(ui, &format!("Hide notes ({n})")).accessible_expanded(),
        Some(true)
    );
    one(ui, &note_text);
}

/// D5: a question blocks Grade exam (clicked or not, nothing is graded); its one-click answer
/// unblocks it. A provisional key is used only after that explicit choice, and the choice is
/// not carried to other scans.
#[test]
fn an_ask_blocks_grade_and_a_choice_unblocks_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert!(w.held.borrow().is_empty(), "the survey ran");
    assert!(!enabled(ui, "Grade exam"));
    press(ui, "Grade exam");
    assert!(!w.h.app.borrow().grading_in_progress());
    assert!(
        w.held.borrow().is_empty(),
        "nothing graded while a question is open"
    );
    assert!(card_row(ui, "Answer key").starts_with("Answer key: none — default"));

    press(ui, PROVISIONAL);
    assert_eq!(ex.get_card_asks().row_count(), 0);
    assert_eq!(ex.get_new_block(), "");
    assert!(enabled(ui, "Grade exam"));
    let key = card_row(ui, "Answer key");
    assert!(
        key.starts_with("Answer key: provisional (inferred from the answers) — your answer"),
        "{key}"
    );

    // other scans: a new survey, and the answer given for the old ones is gone
    let other = synth::write_scans(
        &synth::Spec {
            sheets: 4,
            ..synth::BARE
        },
        &dir.path().join("other scans"),
    );
    click(ui, &one(ui, "Scan files or folders"));
    chord(ui, Key::Control, "a");
    type_text(ui, other.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert!(card_row(ui, "Scans").starts_with("Scans: 4 files — typed (4 student sheets"));
    assert!(card_row(ui, "Answer key").starts_with("Answer key: none — default"));
    assert!(!enabled(ui, "Grade exam"), "asked again for these scans");

    press(ui, PROVISIONAL);
    press(ui, "Grade exam");
    assert!(
        message(ui).contains("Grading 4 scan files"),
        "{}",
        message(ui)
    );
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let key =
        w.h.app
            .borrow()
            .with_project(&exam, |p| p.session.definition.key.clone())
            .expect("project");
    assert_eq!(key, omr_app::exam::KeySource::Inferred);
}

/// D5, the contract: the definition graded is the one the proposal's inputs define, typed
/// values included (one of them under Advanced options), and it records where each value came
/// from.
#[test]
fn the_graded_definition_equals_the_proposals_inputs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    press(ui, "Advanced options");
    for (label, text) in [
        ("Scan files or folders", w.scans.to_str().unwrap()),
        ("Exam title", "Quiz 7"),
        ("Course code", "CS 213"),
    ] {
        type_into(ui, label, text);
    }
    // the field, not the exams table's column of the same name
    let versions = by_label(ui, "Versions")
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
        .expect("the Versions field");
    click(ui, &versions);
    type_text(ui, "A, B");
    type_into(ui, "Term", "1447-2");
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    let folder = card_row(ui, "Folder");
    press(ui, "Grade exam");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);

    // the same proposal made by the core alone
    let mut given = Given::new(
        Sheet::Template("iau-ccsit-v1".into()),
        vec![w.scans.clone()],
    );
    given.typed.title = Some("Quiz 7".into());
    given.typed.course = Some("CS 213".into());
    given.typed.forms = Some("A, B".into());
    given.typed.term = Some("1447-2".into());
    given.answers = vec![Answer::InferKeyProvisionally];
    let survey = omr_app::survey::survey(&given.survey_request(1), &|_| {}).expect("survey");
    // (the exams folder now holds the new exam: the proposal is made as it was before)
    let p = propose(&given, Some(&survey), &Context::new(&w.ws));
    let inputs = p.inputs.expect("no question open");
    let (expected, _) = omr_app::define::define(&inputs).expect("define");
    assert!(folder.contains("cs-213-quiz-7 —"), "{folder}");
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    assert_eq!(
        w.h.app.borrow().exam_folder(&exam),
        Some(w.ws.join("cs-213-quiz-7")),
        "graded into the card's folder"
    );
    let graded =
        w.h.app
            .borrow()
            .with_project(&exam, |p| p.session.definition.clone())
            .expect("project");
    assert_eq!(graded, expected);
    assert_eq!(graded.term, "1447-2");
    assert_eq!(graded.forms, ["A", "B"]);
    let source = |field: &str| {
        graded
            .provenance
            .iter()
            .find(|f| f.field == field)
            .map(|f| (f.value.clone(), f.source.clone()))
    };
    assert_eq!(
        source("questions"),
        Some(("30".into(), "the sheets".into()))
    );
    assert_eq!(source("versions"), Some(("A, B".into(), "typed".into())));
    assert_eq!(source("term"), Some(("1447-2".into(), "typed".into())));
}

/// D5: editing a value proposes the card again once typing pauses, without reading the scans
/// again; other scans start a new survey, and the survey of the old scans is discarded even if
/// it ends after the new one started.
#[test]
fn editing_the_scans_discards_the_old_survey() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert!(card_row(ui, "Scans").starts_with("Scans: 6 files"));

    // a typed title: shown once typing pauses, the scans are not read again
    type_into(ui, "Exam title", "Quiz 7");
    assert!(
        !card_row(ui, "Title").starts_with("Title: Quiz 7"),
        "not on every key"
    );
    support::harness::pause_typing();
    assert!(card_row(ui, "Title").starts_with("Title: Quiz 7 — typed"));
    assert!(!w.h.app.borrow().surveying());
    assert!(w.held.borrow().is_empty(), "no survey started");

    // other scans: their survey starts; the first scans' survey (started again by another
    // change, then left behind) never reaches the card
    let four = synth::write_scans(
        &synth::Spec {
            sheets: 4,
            ..synth::BARE
        },
        &dir.path().join("four"),
    );
    let five = synth::write_scans(
        &synth::Spec {
            sheets: 5,
            ..synth::BARE
        },
        &dir.path().join("five"),
    );
    click(ui, &one(ui, "Scan files or folders"));
    chord(ui, Key::Control, "a");
    type_text(ui, four.to_str().unwrap());
    support::harness::pause_typing();
    assert_eq!(w.held.borrow().len(), 1);
    click(ui, &one(ui, "Scan files or folders"));
    chord(ui, Key::Control, "a");
    type_text(ui, five.to_str().unwrap());
    support::harness::pause_typing();
    assert_eq!(w.held.borrow().len(), 2, "a survey for each stack");
    // the survey of the four sheets ends: dropped
    let stale = w.held.borrow_mut().remove(0);
    std::thread::spawn(stale).join().expect("stale survey");
    w.h.shell.pump();
    assert!(w.h.app.borrow().surveying(), "still checking the five");
    assert_eq!(ex.get_survey_state(), 1);
    assert!(card_row(ui, "Scans").contains("not checked yet"));
    run_survey(&w.h, &w.held);
    assert!(card_row(ui, "Scans").starts_with("Scans: 5 files — typed (5 student sheets"));
    assert!(card_row(ui, "Title").starts_with("Title: Quiz 7 — typed"));
}

/// D5: Advanced options are collapsed, and their fields do not exist, until clicked; the IAU
/// sheet's cancel mode is shown locked with the value it grades, in plain words; second review
/// is chosen from its choices (never typed), and the high-stakes switch reads its state first.
#[test]
fn advanced_options_are_collapsed_until_clicked() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    let fields = [
        "Sheet template or spec file",
        "Output folder",
        "Term",
        "Student ID scheme",
        "Cancel mode",
        "Second review",
        "High-stakes exam",
    ];
    let advanced = one(ui, "Advanced options");
    assert_eq!(advanced.accessible_expanded(), Some(false));
    for f in fields {
        assert!(
            by_label(ui, f).is_empty(),
            "{f} exists before Advanced options"
        );
    }
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    press(ui, "Advanced options");
    assert_eq!(
        one(ui, "Advanced options").accessible_expanded(),
        Some(true)
    );
    for f in fields {
        one(ui, f);
    }
    let cancel = one(ui, "Cancel mode");
    assert_eq!(
        cancel.accessible_enabled(),
        Some(false),
        "the sheet fixes it"
    );
    assert_eq!(
        cancel.accessible_placeholder_text().unwrap_or_default(),
        "Erase to change · the sheet"
    );
    let second = one(ui, "Second review");
    let said = second.accessible_description().unwrap_or_default();
    assert!(
        said.starts_with(
            "No second review · default — confident double marks are scored as wrong without \
             review"
        ),
        "{said}"
    );
    let choices: Vec<(String, Option<bool>)> =
        ["No second review", "Always", "On high-stakes exams"]
            .into_iter()
            .map(|l| {
                let e = one(ui, l);
                assert_eq!(
                    e.accessible_role(),
                    Some(AccessibleRole::RadioButton),
                    "{l}"
                );
                (l.to_string(), e.accessible_checked())
            })
            .collect();
    assert_eq!(
        choices.iter().map(|c| c.1).collect::<Vec<_>>(),
        [Some(true), Some(false), Some(false)],
        "{choices:?}"
    );
    let high = one(ui, "High-stakes exam")
        .accessible_description()
        .unwrap_or_default();
    assert!(
        high.starts_with("off · default — when on, stricter margins"),
        "{high}"
    );
    // a choice clicked is the value graded, as typed, and grading waits on nothing else
    press(ui, "On high-stakes exams");
    assert_eq!(
        one(ui, "On high-stakes exams").accessible_checked(),
        Some(true)
    );
    support::harness::pause_typing();
    // (the row is below the open options, scrolled out of the card's view)
    let row = card_value(ui, "Second review");
    assert!(
        row.starts_with("Second review: On high-stakes exams — typed"),
        "{row}"
    );
    press(ui, PROVISIONAL);
    let block = ui.global::<ExamsVM>().get_new_block();
    assert_eq!(block, "", "nothing asked of the sheet");
    press(ui, "Advanced options");
    for f in fields {
        assert!(by_label(ui, f).is_empty(), "{f} gone once folded");
    }
}

/// D5: a sheet that prints its cancel mode fixes it, whether it is the IAU template or an own
/// sheet's spec file: the field is shown locked with the spec's mode in plain words, as the core
/// says, never left open to type a mode the sheet does not print.
#[test]
fn a_spec_file_that_prints_its_cancel_mode_fixes_the_field() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let spec = omr_forms::TemplateSpec::standard(
        omr_model::ExamId::new_v7(),
        30,
        5,
        omr_model::CancelMode::CrossCancels,
    );
    let json = serde_json::json!({"template": spec, "exam_key_hex": "6c".repeat(32)});
    let file = dir.path().join("own-sheet.json");
    std::fs::write(&file, serde_json::to_vec(&json).expect("json")).expect("spec file");
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    press(ui, "Advanced options");
    click(ui, &one(ui, "Sheet template or spec file"));
    chord(ui, Key::Control, "a");
    type_text(ui, file.to_str().unwrap());
    settle_card(&w.h, &w.held);
    let cancel = one(ui, "Cancel mode");
    assert_eq!(
        cancel.accessible_enabled(),
        Some(false),
        "the spec fixes it"
    );
    assert_eq!(
        cancel.accessible_placeholder_text().unwrap_or_default(),
        "Cross out to cancel · spec file"
    );
    let row = card_row(ui, "Cancel mode");
    assert!(
        row.starts_with("Cancel mode: Cross out to cancel — spec file"),
        "{row}"
    );
}

/// D5: a one-click answer that gives a field's value holds only while the field keeps the value
/// it was given for: typed again, the field's new value is graded (and checked afresh), never
/// the earlier answer.
#[test]
fn an_answer_holds_only_while_its_field_keeps_its_value() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    // options: 9 is asked, 5 answered, then 4 typed
    type_into(ui, "Options per question", "9");
    support::harness::pause_typing();
    press(ui, "Use 5");
    assert!(card_row(ui, "Options").starts_with("Options: 5 — your answer"));
    click(ui, &one(ui, "Options per question"));
    chord(ui, Key::Control, "a");
    type_text(ui, "4");
    support::harness::pause_typing();
    let row = card_row(ui, "Options");
    assert!(row.starts_with("Options: 4 — typed"), "{row}");
    assert_eq!(ex.get_new_block(), "", "4 options graded, nothing asked");
    // the count: 25 is asked (the students answer 30 rows), 30 answered, then 20 typed
    type_into(ui, "Number of questions", "25");
    support::harness::pause_typing();
    let use30 = with_prefix(ui, "Use 30");
    let labels: Vec<&String> = use30.iter().map(|(l, _)| l).collect();
    assert_eq!(use30.len(), 1, "{labels:?}");
    click(ui, &use30[0].1);
    assert!(card_row(ui, "Questions").starts_with("Questions: 30 — your answer"));
    click(ui, &one(ui, "Number of questions"));
    chord(ui, Key::Control, "a");
    type_text(ui, "20");
    support::harness::pause_typing();
    let row = card_row(ui, "Questions");
    assert!(row.starts_with("Questions: 20 — typed"), "{row}");
    let asked: Vec<String> = ex
        .get_card_asks()
        .iter()
        .map(|a| a.label.to_string())
        .collect();
    assert_eq!(asked, ["Questions"], "the rows beyond 20 are asked again");
}

/// D5: an exam folder typed as a name (not a whole path) is a folder in the exams folder: the
/// card shows where, the exam is graded there, and it is listed when the folder is read again.
#[test]
fn a_typed_folder_name_grades_into_the_exams_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    press(ui, "Advanced options");
    type_into(ui, "Output folder", "quiz-rel");
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    let row = card_row(ui, "Folder");
    let want = w.ws.join("quiz-rel");
    // written as the window writes a folder: `~` when it lies in the home folder (as the
    // temporary folder does on some systems)
    assert!(
        row.starts_with(&format!(
            "Folder: {} — typed",
            shell_slint::bind::home_path(&want)
        )),
        "{row}"
    );
    press(ui, "Grade exam");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    assert!(want.join("project.omrproj").is_dir(), "in the exams folder");
    special(ui, Key::F5);
    assert_eq!(ui.global::<ExamsVM>().get_rows().row_count(), 1, "listed");
}

/// D5: the answers given for scans are dropped once those scans are taken away, so other scans
/// are asked afresh; answers given before any scans stay when the scans are given.
#[test]
fn emptying_the_scans_drops_the_answers_given_for_them() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    // an answer given before any scans: it stays once they are given
    type_into(ui, "Options per question", "9");
    support::harness::pause_typing();
    press(ui, "Use 5");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert!(card_row(ui, "Options").starts_with("Options: 5 — your answer"));
    // the provisional key chosen for these scans
    press(ui, PROVISIONAL);
    assert!(card_row(ui, "Answer key").contains("— your answer"));
    // the scans taken away, then others given
    click(ui, &one(ui, "Scan files or folders"));
    chord(ui, Key::Control, "a");
    special(ui, Key::Backspace);
    settle_card(&w.h, &w.held);
    let other = synth::write_scans(
        &synth::Spec {
            sheets: 4,
            ..synth::BARE
        },
        &dir.path().join("other scans"),
    );
    type_text(ui, other.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert!(card_row(ui, "Scans").starts_with("Scans: 4 files"));
    let key = card_row(ui, "Answer key");
    assert!(key.starts_with("Answer key: none — default"), "{key}");
    one(ui, PROVISIONAL);
    assert!(!enabled(ui, "Grade exam"), "asked again for these scans");
}

/// D5: the card opens while another exam is graded; Grade exam waits and says why, and is
/// available once the run has ended.
#[test]
fn the_card_opens_during_a_run_and_says_why_grade_waits() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            ("Exam title", "Quiz 1"),
            ("Course code", "CS 213"),
        ],
    );
    assert!(w.h.app.borrow().grading_in_progress());
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    assert!(ex.get_new_open(), "the card opens during the run");
    assert!(!message(ui).contains("not in the desktop shell"));
    let block = ex.get_new_block().to_string();
    assert!(
        block.starts_with("CS 213 Quiz 1 is being graded") && block.contains("when it finishes"),
        "{block}"
    );
    // the scans are checked meanwhile; Grade still waits for the run
    for (label, text) in [
        ("Scan files or folders", w.scans.to_str().unwrap()),
        ("Exam title", "Quiz 1"),
        ("Course code", "CS 213"),
    ] {
        type_into(ui, label, text);
    }
    settle_card(&w.h, &w.held);
    assert_eq!(ex.get_survey_state(), 2);
    press(ui, PROVISIONAL);
    assert!(!enabled(ui, "Grade exam"));
    assert!(ex.get_new_block().contains("is being graded"));
    // the run ends: Grade exam is available, into another folder than the first exam's
    run_held(&w.h, &w.held);
    assert_eq!(ex.get_new_block(), "", "{}", ex.get_new_block());
    assert!(enabled(ui, "Grade exam"));
    // (the run's notice takes room: the last row is scrolled out of the card's view)
    let folder = card_value(ui, "Folder");
    assert!(folder.contains("cs-213-quiz-1-2 —"), "{folder}");
}

/// D5: the check of the scans can be stopped: nothing is graded until they are checked again,
/// which the card offers as a question; a stopped survey that ends later changes nothing.
#[test]
fn stopping_the_survey_holds_grade_until_checked_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    support::harness::pause_typing();
    assert!(w.h.app.borrow().surveying());
    press(ui, "Stop checking");
    assert!(!w.h.app.borrow().surveying());
    assert_eq!(ex.get_survey_state(), 3);
    assert!(
        message(ui).starts_with("Stopped checking the scans"),
        "{}",
        message(ui)
    );
    let ask = ex.get_card_asks().row_data(0).expect("a question");
    assert!(
        ask.text.starts_with("You stopped checking the scans"),
        "{}",
        ask.text
    );
    assert!(!enabled(ui, "Grade exam"));
    assert!(
        ex.get_new_block()
            .starts_with("Scans: You stopped checking"),
        "{}",
        ex.get_new_block()
    );
    // the stopped survey's worker ends: nothing changes
    let stopped = w.held.borrow_mut().pop().expect("the survey");
    std::thread::spawn(stopped).join().expect("stopped survey");
    w.h.shell.pump();
    assert_eq!(ex.get_survey_state(), 3);

    press(ui, "Check the scans again");
    assert!(w.h.app.borrow().surveying());
    run_survey(&w.h, &w.held);
    assert_eq!(ex.get_survey_state(), 2);
    assert!(card_row(ui, "Scans").starts_with("Scans: 6 files — typed (6 student sheets"));
    assert!(
        ex.get_new_block().starts_with("Answer key"),
        "{}",
        ex.get_new_block()
    );
}

/// D5: a value typed that is no value of the field is a question on that field, said under
/// it, and Grade exam waits; fixed, the question goes.
#[test]
fn an_invalid_value_is_marked_on_its_field() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    type_into(ui, "Number of questions", "thirty");
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    let why = one(ui, "Number of questions")
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(why.contains("not a question count"), "{why}");
    assert!(
        ex.get_new_block().starts_with("Questions:"),
        "{}",
        ex.get_new_block()
    );
    assert!(!enabled(ui, "Grade exam"));
    // the question's own answer puts the keyboard in the field
    press(ui, "Type the count");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1));
    chord(ui, Key::Control, "a");
    type_text(ui, "30");
    support::harness::pause_typing();
    assert_eq!(ex.get_new_questions(), "30");
    assert_eq!(ex.get_h_questions().error, "");
    assert!(enabled(ui, "Grade exam"));
    assert!(card_row(ui, "Questions").starts_with("Questions: 30 — typed"));
}

/// D5: a roster the exam cannot use is asked on its field in the window's words: the question
/// names no kind of error, and the line beside Grade exam, which is also the button's
/// description, quotes no code.
#[test]
fn a_roster_the_exam_cannot_use_is_asked_in_plain_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    // a list of names without the students' numbers
    let roster = dir.path().join("names.csv");
    std::fs::write(&roster, "name,section\nTest One,101\nTest Two,101\n").expect("roster");
    press(ui, "New exam");
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    type_into(ui, "Roster file", roster.to_str().unwrap());
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    let ask = ex
        .get_card_asks()
        .iter()
        .find(|a| a.label == "Roster")
        .expect("the roster is asked");
    assert!(
        ask.text.contains("no column titled Student ID"),
        "{}",
        ask.text
    );
    assert!(!ask.text.contains("input:"), "{}", ask.text);
    let block = ex.get_new_block().to_string();
    assert!(block.starts_with("Roster: "), "{block}");
    assert!(!block.contains("input:"), "{block}");
    assert_eq!(shell_slint::words::technical(&block), None, "{block}");
    let why = one(ui, "Grade exam")
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert_eq!(why, block);
    assert!(!enabled(ui, "Grade exam"));
}

// ------------------------------------------------------- after a run: exports, the notice (D6)

/// The New-exam card's fields for CS 213 Quiz 1 graded from `scans`.
fn quiz_1(scans: &Path) -> [(&'static str, &str); 3] {
    [
        ("Scan files or folders", scans.to_str().unwrap()),
        ("Exam title", "Quiz 1"),
        ("Course code", "CS 213"),
    ]
}

/// The completion notice as shown: its title, its text and its buttons, in order.
fn notice(ui: &AppWindow) -> (String, String, Vec<String>) {
    let app = ui.global::<App>();
    assert!(app.get_notice_open(), "the notice is on show");
    let group = one(ui, &app.get_notice_title());
    assert_eq!(
        group.accessible_description().unwrap_or_default(),
        app.get_notice_text()
    );
    // it appears without the keyboard: announced as it appears, at once when the run failed
    let live = if format!("{:?}", app.get_notice_tone()) == "Error" {
        AccessibleLiveness::Assertive
    } else {
        AccessibleLiveness::Polite
    };
    assert_eq!(group.accessible_live_region(), Some(live), "announced");
    let steps = app
        .get_notice_steps()
        .iter()
        .map(|s| s.to_string())
        .collect();
    (
        app.get_notice_title().to_string(),
        app.get_notice_text().to_string(),
        steps,
    )
}

/// Makes the window the smallest it may be (1280 × 800).
fn smallest_window(ui: &AppWindow) {
    window_size(ui, 1280, 800);
}

/// Resizes the window. The screens follow the size on the next event, so the pointer is moved
/// once (over the rail's logo).
fn window_size(ui: &AppWindow, width: u32, height: u32) {
    ui.window()
        .set_size(slint::PhysicalSize::new(width, height));
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(4.0, 4.0),
        });
}

/// Asserts that the control labelled `label` lies inside the smallest window (1280 × 800).
fn fits(ui: &AppWindow, label: &str) {
    for e in by_label(ui, label) {
        let (p, sz) = (e.absolute_position(), e.size());
        assert!(
            p.x >= 0.0 && p.y >= 0.0 && p.x + sz.width <= 1280.5 && p.y + sz.height <= 800.5,
            "{label:?} at ({}, {}) size {}x{} is outside the window",
            p.x,
            p.y,
            sz.width,
            sz.height
        );
    }
    assert!(!by_label(ui, label).is_empty(), "{label:?} is on show");
}

/// The files in `dir`, sorted.
fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("folder")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// The instructor's key file of the synthetic exam `spec`: one column per version.
fn key_file(spec: &synth::Spec, path: &Path) {
    let mut csv = "question,A,B\n".to_string();
    for q in 0..synth::QUESTIONS {
        csv.push_str(&(q + 1).to_string());
        for f in 0..2 {
            csv.push(',');
            csv.push(char::from(b'A' + synth::key(spec, f, q)));
        }
        csv.push('\n');
    }
    std::fs::write(path, csv).expect("key file");
}

/// The open review items of `exam`, as the rail counts them.
fn review_open(h: &Harness, exam: &ExamId) -> u32 {
    let q = h
        .app
        .borrow()
        .review_queue(exam, shell_slint::backend::Lane::Marks);
    q.lanes.iter().map(|l| l.open).sum()
}

/// D6: grading writes the exports on the worker, as `omr grade` does (the same files beside
/// the package), and the notice says where; with an inferred key its next step is replacing
/// the key in Setup, which it opens.
#[test]
fn grading_writes_the_exports_like_omr_grade() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    assert!(
        !ui.global::<App>().get_notice_open(),
        "no notice while it runs"
    );
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let folder = w.h.app.borrow().exam_folder(&exam).expect("its folder");
    let written = files_in(&folder);
    for f in [
        "results-INFERRED.csv",
        "report-INFERRED.html",
        "project.omrproj",
    ] {
        assert!(written.contains(&f.to_string()), "{f} in {written:?}");
    }
    // `omr grade` of the same definition and scans writes the same files
    let def =
        w.h.app
            .borrow()
            .with_project(&exam, |p| p.session.definition.clone())
            .expect("project");
    let cli = dir.path().join("cli");
    let opts = omr_app::GradeOptions {
        threads: 2,
        project_dir: Some(cli.join("project.omrproj")),
        snapshot_utc: None,
        operator: "principal:a11".into(),
        max_pages: None,
        cancel: Default::default(),
    };
    let mut p =
        ExamProject::grade(&def, std::slice::from_ref(&w.scans), &opts, &|_| {}).expect("grading");
    p.export(&cli).expect("exports");
    p.close().expect("close");
    assert_eq!(written, files_in(&cli), "the files `omr grade` writes");

    let (title, text, steps) = notice(ui);
    assert_eq!(title, "CS 213 Quiz 1 is graded");
    assert!(text.starts_with("6 booklets · "), "{text}");
    // the folder, its last folders when the path is long
    let sep = std::path::MAIN_SEPARATOR;
    assert!(
        text.contains("exports in ") && text.contains(&format!("exams{sep}cs-213-quiz-1 · ")),
        "{text}"
    );
    assert!(
        text.contains("provisional until you replace the key"),
        "{text}"
    );
    let n = review_open(&w.h, &exam);
    let mut expected = Vec::new();
    if n > 0 {
        expected.push(format!("Review {n} items"));
    }
    expected.extend(texts(&["Replace the key in Setup", "Open exports folder"]));
    assert_eq!(steps, expected);
    // the notice is on every screen until a step leads elsewhere
    click(ui, &tab(ui, "Settings"));
    assert!(ui.global::<App>().get_notice_open());
    press(ui, "Replace the key in Setup");
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Setup);
    assert!(ui.global::<SetupVM>().get_key_open(), "the key bar is open");
    assert!(!ui.global::<App>().get_notice_open(), "the notice went");
}

/// D6: the Scan log names the project a run saved by its last folders, as the status bar does,
/// not by a path longer than the log's column.
#[test]
fn the_scan_log_names_the_saved_project_by_its_last_folders() {
    let dir = tempfile::tempdir().expect("temp dir");
    let deep = dir
        .path()
        .join("exams of the first term 1448, computer science department");
    let w = workspace(&deep);
    let ui = &w.h.ui;
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let batch = w.h.app.borrow().batch_progress(&exam).expect("its batch");
    let saved = batch
        .activity
        .iter()
        .find(|l| l.contains(" · saved "))
        .expect("the saved line")
        .clone();
    let sep = std::path::MAIN_SEPARATOR;
    assert!(
        saved.ends_with(&format!(
            "saved …{sep}exams{sep}cs-213-quiz-1{sep}project.omrproj"
        )),
        "{saved}"
    );
}

/// The Scan log gives the whole run's time one name, in the run's own line and in the line the
/// exam keeps, which comes right under the kept log's header: graded in, from reading the files
/// to the results saved, the exports left out.
#[test]
fn the_scan_log_gives_the_runs_total_one_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    let log: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|l| l.to_string())
        .collect();
    let total = |l: &str| l.ends_with(" ms (files read to results saved; exports left out)");
    let run = log
        .iter()
        .find(|l| l.contains(" · graded in "))
        .expect("the run's line");
    assert!(total(run), "{log:?}");
    let header = log
        .iter()
        .position(|l| l.contains(" pages · ") && l.ends_with(" workers"))
        .expect("the kept log's header");
    let kept = &log[header + 1];
    assert!(kept.starts_with("graded in ") && total(kept), "{log:?}");
    assert!(
        !log.iter()
            .any(|l| l.contains("recognised in") || l.starts_with("total ")),
        "{log:?}"
    );
}

/// The Scan log as shown, newest line first after the lines it keeps on top.
fn scan_log(ui: &AppWindow) -> Vec<String> {
    settle();
    ui.global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|l| l.to_string())
        .collect()
}

/// What the Scan log says of a note left beside the scans: it is no scan, so it is left out.
const NOTE_LEFT_OUT: &str = " · 1 file left out (not PDF, JPEG, PNG or TIFF): notes.txt";

/// Asserts that the Scan log opens with the note left out, above the run's own lines, among
/// them the one that ends with `run`.
fn note_said_on_top(ui: &AppWindow, run: &str) {
    let log = scan_log(ui);
    assert!(
        log.first().is_some_and(|l| l.ends_with(NOTE_LEFT_OUT))
            && log.iter().any(|l| l.ends_with(run)),
        "{log:?}"
    );
}

/// A new exam graded from a folder that holds a note beside its scans: the Scan log names the
/// note, left out, above the run's own lines, while the run waits and once it is graded; the
/// status line counts the scan files only.
#[test]
fn the_scan_log_names_the_files_a_new_exam_leaves_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    std::fs::write(w.scans.join("notes.txt"), "room 12").expect("a note beside the scans");
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    let msg = message(ui);
    assert!(msg.contains("Grading 6 scan files"), "{msg}");
    note_said_on_top(ui, " · queued for grading");
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    note_said_on_top(ui, " · queued for grading");
}

/// A new exam graded with a roster whose number on line 3 has a digit too many: the Scan log
/// says the roster's warnings as it says those of a roster added after grading, while the run
/// waits and once it is graded: the one that names the file's line as it is, never "roster:
/// roster", the one that names no line as the roster's, the number masked.
#[test]
fn the_scan_log_says_a_new_exams_roster_warnings_as_the_rosters() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let students = synth::roster(&QUIZ_1);
    let row = |r: &omr_app::exam::RosterStudent| format!("{},{},{}\n", r.id, r.name, r.section);
    let mut csv = format!("student_id,name,section\n{}", row(&students[0]));
    csv.push_str("92000004321,Lama Al-Harbi,171\n");
    for r in &students[1..] {
        csv.push_str(&row(r));
    }
    let roster = dir.path().join("roster.csv");
    std::fs::write(&roster, csv).expect("roster file");
    press(ui, "New exam");
    let mut fields = quiz_1(&w.scans).to_vec();
    fields.push(("Roster file", roster.to_str().unwrap()));
    grade_with_card(&w.h, &w.held, &fields);
    let said_as_the_rosters = || {
        let log = scan_log(ui);
        for said in [
            " · roster line 3: the ID does not fit the ",
            " · roster: IDs of different lengths: ",
        ] {
            assert!(log.iter().any(|l| l.contains(said)), "{said}: {log:?}");
        }
        for never in ["roster: roster", "92000004321"] {
            assert!(!log.iter().any(|l| l.contains(never)), "{never}: {log:?}");
        }
    };
    said_as_the_rosters();
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    said_as_the_rosters();
}

/// Scans added from a folder that holds a note beside them: the Scan log names the note, left
/// out, above the run's own lines, while the batch is added and once it is.
#[test]
fn the_scan_log_names_the_files_an_added_batch_leaves_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let day2 = synth::write_scans(
        &synth::Spec {
            sheets: 2,
            seed: 20_261_210,
            ..QUIZ_1
        },
        &dir.path().join("day 2"),
    );
    std::fs::write(day2.join("notes.txt"), "room 12").expect("a note beside the scans");
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Scan"));
    press(ui, "Add scans…");
    type_into(ui, "Scan files or folders to add", day2.to_str().unwrap());
    press(ui, "Add and regrade");
    assert!(h.app.borrow().grading_in_progress());
    let adding = " · batch-2 · adding day 2; every page is graded again";
    note_said_on_top(ui, adding);
    run_held(&h, &held);
    let (title, _, _) = notice(ui);
    assert_eq!(title, "Scans added to CS 213 Quiz 1");
    note_said_on_top(ui, adding);
}

/// A new exam graded from a folder that holds a folder Mizan may not open (its access taken
/// away: all permissions on Unix, a deny entry on Windows; skipped where it can be read even
/// so): the status line counts the scan files it can read, and the Scan log names that folder
/// by its place, says why in words and that any scans in it are left out, above the run's own
/// lines, while the run waits and once it is graded.
#[test]
fn the_scan_log_names_a_folder_of_scans_it_cannot_read() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let late = w.scans.join("late");
    std::fs::create_dir_all(&late).expect("a folder beside the scans");
    std::fs::copy(w.scans.join("scan-000.jpg"), late.join("scan-100.jpg")).expect("a scan in it");
    let Some(_locked) = Locked::new(&late) else {
        eprintln!("skipped: this user lists a folder without the right to (root)");
        return;
    };
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    let msg = message(ui);
    assert!(msg.contains("Grading 6 scan files"), "{msg}");
    let said = " · late could not be read (Mizan is not allowed to use it): any scans in it are \
                left out";
    let said_on_top = |ui: &AppWindow| {
        let log = scan_log(ui);
        assert!(
            log.first().is_some_and(|l| l.ends_with(said))
                && log.iter().any(|l| l.ends_with(" · queued for grading")),
            "{log:?}"
        );
    };
    said_on_top(ui);
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    said_on_top(ui);
}

/// What the Scan log says of a note left beside the key sheets: it is no key sheet, so it is
/// left out.
const KEY_NOTE_LEFT_OUT: &str =
    " · key sheets: 1 file left out (not PDF, JPEG, PNG or TIFF): notes.txt";

/// A new exam whose key sheets are given as a folder that holds a note beside them: the Scan
/// log names the note, left out of the key sheets, above the run's own lines, while the run
/// waits and once it is read.
#[test]
fn the_scan_log_names_the_files_a_new_exams_key_sheets_leave_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let keys = dir.path().join("keys");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    synth::write_key_sheets(&spec, &keys, false);
    std::fs::write(keys.join("notes.txt"), "room 12").expect("a note beside the key sheets");
    press(ui, "New exam");
    for (label, text) in quiz_1(&w.scans) {
        type_into(ui, label, text);
    }
    type_into(ui, "Key sheets", keys.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert_eq!(ui.global::<ExamsVM>().get_new_block(), "");
    press(ui, "Grade exam");
    let said_on_top = |ui: &AppWindow| {
        let log = scan_log(ui);
        let note = log.iter().position(|l| l.ends_with(KEY_NOTE_LEFT_OUT));
        let run = log
            .iter()
            .position(|l| l.ends_with(" · queued for grading"));
        assert!(
            note.zip(run).is_some_and(|(note, run)| note < run),
            "{log:?}"
        );
    };
    said_on_top(ui);
    run_held(&w.h, &w.held);
    assert_eq!(w.h.app.borrow().grading_error(), None);
    said_on_top(ui);
}

/// Key sheets read in Setup from a folder that holds a note beside them: the status line names
/// the note, left out of the key sheets, after what the key sheets give.
#[test]
fn the_key_sheets_read_in_setup_name_the_files_they_leave_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let keys = dir.path().join("keys");
    synth::write_key_sheets(&QUIZ_1, &keys, false);
    std::fs::write(keys.join("notes.txt"), "room 12").expect("a note beside the key sheets");
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", keys.to_str().unwrap());
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(
        msg.starts_with("Read the key of version A and B from keys: ")
            && msg.ends_with(
                "; nothing changes until you confirm. Key sheets: 1 file left out (not PDF, \
                 JPEG, PNG or TIFF): notes.txt"
            ),
        "{msg}"
    );
}

/// Key sheets read in Setup from a folder that holds a note and no key sheet: the status line
/// says that no scan was found, then names the note, left out of the key sheets.
#[test]
fn key_sheets_read_in_setup_from_a_folder_of_no_scan_name_what_it_leaves_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&keys).expect("a folder for the key sheets");
    std::fs::write(keys.join("notes.txt"), "room 12").expect("a note and no key sheet");
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", keys.to_str().unwrap());
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(
        msg.ends_with(". Key sheets: 1 file left out (not PDF, JPEG, PNG or TIFF): notes.txt"),
        "{msg}"
    );
    assert_eq!(ui.global::<SetupVM>().get_ks_error(), msg.as_str());
}

/// A key sheet that cannot be read at all (an empty file, as a copy cut short leaves it): Setup
/// says why, naming the file, and what to do, in words.
#[test]
fn a_key_sheet_that_cannot_be_read_says_why_in_setup() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let empty = dir.path().join("key-A.png");
    std::fs::write(&empty, b"").expect("an empty file");
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", empty.to_str().unwrap());
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(
        msg.starts_with(
            "No page of key-A.png could be read as a key sheet: key-A.png: empty (zero-byte) \
             file; "
        ),
        "{msg}"
    );
    assert_eq!(ui.global::<SetupVM>().get_ks_error(), msg.as_str());
    assert_eq!(shell_slint::words::technical(&msg), None, "{msg}");
}

/// D6: a keyed exam's notice leads to its review items and its results, and shows the exports
/// folder (the notice stays for that one); × dismisses it.
#[test]
fn notice_offers_review_results_and_the_exports_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let key = dir.path().join("key.csv");
    key_file(
        &synth::Spec {
            sheets: 6,
            ..synth::BARE
        },
        &key,
    );
    press(ui, "New exam");
    for (label, text) in quiz_1(&w.scans) {
        type_into(ui, label, text);
    }
    type_into(ui, "Answer key file", key.to_str().unwrap());
    settle_card(&w.h, &w.held);
    assert_eq!(ui.global::<ExamsVM>().get_new_block(), "");
    press(ui, "Grade exam");
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let folder = w.h.app.borrow().exam_folder(&exam).expect("its folder");
    assert!(
        folder.join("results.csv").is_file(),
        "{:?}",
        files_in(&folder)
    );
    let n = review_open(&w.h, &exam);
    assert!(n > 0, "the synthetic sheets leave items to review");
    let (title, text, steps) = notice(ui);
    assert_eq!(title, "CS 213 Quiz 1 is graded");
    assert!(text.contains(&format!("{n} items to review")), "{text}");
    assert!(!text.contains("provisional"), "{text}");
    assert_eq!(
        steps,
        [
            format!("Review {n} items"),
            "Open results".into(),
            "Open exports folder".into()
        ]
    );
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
    // the notice and its buttons fit the smallest window, above the status bar
    smallest_window(ui);
    for l in steps
        .iter()
        .map(String::as_str)
        .chain(["Dismiss the notice"])
    {
        fits(ui, l);
    }
    let group = one(ui, "CS 213 Quiz 1 is graded");
    assert!(group.absolute_position().y + group.size().height <= 800.0 - 28.0);

    // the folder is shown, and the notice stays
    click(
        ui,
        &by_label(ui, "Open exports folder")
            .into_iter()
            .next()
            .expect("the notice's button"),
    );
    assert_eq!(host.revealed.borrow().clone(), vec![folder.clone()]);
    assert!(ui.global::<App>().get_notice_open());
    press(ui, &format!("Review {n} items"));
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Review);
    assert!(!ui.global::<App>().get_notice_open());

    // another run's notice, dismissed with ×
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            ("Exam title", "Quiz 2"),
            ("Course code", "CS 213"),
        ],
    );
    run_held(&w.h, &w.held);
    let (title, ..) = notice(ui);
    assert_eq!(title, "CS 213 Quiz 2 is graded");
    press(ui, "Dismiss the notice");
    assert!(!ui.global::<App>().get_notice_open());
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
}

/// D6: a key read from key sheets waits for the instructor's confirmation: nothing is exported
/// yet, the notice and the log say why, and its one step is confirming the key in Setup.
#[test]
fn held_key_notice_points_to_setup() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
    press(ui, "New exam");
    for (label, text) in quiz_1(&w.scans) {
        type_into(ui, label, text);
    }
    type_into(
        ui,
        "Key sheets",
        &format!("{};{}", keys[0].display(), keys[1].display()),
    );
    settle_card(&w.h, &w.held);
    assert_eq!(ui.global::<ExamsVM>().get_new_block(), "");
    press(ui, "Grade exam");
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let folder = w.h.app.borrow().exam_folder(&exam).expect("its folder");
    assert_eq!(files_in(&folder), ["project.omrproj"], "nothing exported");
    let (title, text, steps) = notice(ui);
    assert_eq!(title, "CS 213 Quiz 1 is read");
    assert!(
        text.contains("waits for your confirmation in Setup")
            && text.contains("the exports wait for it too"),
        "{text}"
    );
    assert_eq!(steps, ["Confirm the key in Setup"]);
    let log: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|l| l.to_string())
        .collect();
    assert!(
        log.iter()
            .any(|l| l.contains("Exports wait for the key confirmation in Setup")),
        "{log:?}"
    );
    press(ui, "Confirm the key in Setup");
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Setup);
    assert!(ui.global::<SetupVM>().get_ks_open(), "on the key summary");
    one(ui, "Confirm every version");
}

/// D6: with "Write exports after grading" switched off in Settings (saved), a run writes no
/// export and its notice offers no exports folder.
#[test]
fn auto_export_off_writes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    click(ui, &tab(ui, "Settings"));
    let switch = one(ui, "Write exports after grading");
    assert_eq!(switch.accessible_checked(), Some(true), "on by default");
    click(ui, &switch);
    assert_eq!(
        one(ui, "Write exports after grading").accessible_checked(),
        Some(false)
    );
    assert!(!last_saved(&host).auto_export, "saved for the next start");
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the new exam");
    let folder = w.h.app.borrow().exam_folder(&exam).expect("its folder");
    assert_eq!(files_in(&folder), ["project.omrproj"]);
    let (_, text, steps) = notice(ui);
    assert!(!text.contains("exports"), "{text}");
    assert!(
        !steps.contains(&"Open exports folder".to_string()),
        "{steps:?}"
    );

    // the next start, with the switch saved off: the window as it opens writes none either
    let saved = last_saved(&host);
    w.h.shell.set_host(FakeHost::new().host(Prefs::default()));
    assert!(ui.global::<App>().get_auto_export());
    w.h.shell.set_host(FakeHost::new().host(saved));
    assert!(!ui.global::<App>().get_auto_export());
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            ("Exam title", "Quiz 2"),
            ("Course code", "CS 213"),
        ],
    );
    run_held(&w.h, &w.held);
    let exam = w.h.app.borrow().default_exam().expect("the second exam");
    let folder = w.h.app.borrow().exam_folder(&exam).expect("its folder");
    assert!(folder.ends_with("cs-213-quiz-2"), "{}", folder.display());
    assert_eq!(files_in(&folder), ["project.omrproj"]);
}

/// D6: opening New exam takes down the last run's notice: at 1280 × 800 it lies over the
/// card's Grade exam, which a click would then miss.
#[test]
fn opening_new_exam_takes_down_the_last_runs_notice() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    smallest_window(ui);
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    assert!(app.get_notice_open());
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    assert!(!app.get_notice_open(), "the card has the window's foot");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            ("Exam title", "Quiz 2"),
            ("Course code", "CS 213"),
        ],
    );
    assert!(message(ui).starts_with("Grading"), "{}", message(ui));
    assert!(w.h.app.borrow().grading_in_progress());
}

/// True when the two elements share no point (one lies over the other otherwise).
fn apart(a: &ElementHandle, b: &ElementHandle) -> bool {
    let (pa, sa, pb, sb) = (
        a.absolute_position(),
        a.size(),
        b.absolute_position(),
        b.size(),
    );
    pa.x + sa.width <= pb.x
        || pb.x + sb.width <= pa.x
        || pa.y + sa.height <= pb.y
        || pb.y + sb.height <= pa.y
}

/// D6: the notice lies over no control: every screen gives up its height (the exams drawer's
/// buttons, a card opened while a run went on), and grading from that card takes the earlier
/// run's notice down (its Edit and grade again would fill the card of this run).
#[test]
fn the_notice_lies_over_no_control() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    smallest_window(ui);
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    // the next exam's card, opened while Quiz 1 is graded
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    for (label, text) in [
        ("Scan files or folders", w.scans.to_str().unwrap()),
        ("Exam title", "Quiz 2"),
        ("Course code", "CS 213"),
    ] {
        type_into(ui, label, text);
    }
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    run_held(&w.h, &w.held);
    assert!(app.get_notice_open(), "Quiz 1 is graded");
    let over = one(ui, &app.get_notice_title());
    assert!(
        apart(&one(ui, "Grade exam"), &over),
        "Grade exam is under the notice"
    );
    let grade = one(ui, "Grade exam");
    let (p, s) = (grade.absolute_position(), grade.size());
    let before = under(ui, p.x + s.width / 2.0, p.y + s.height / 2.0);
    click(ui, &grade);
    let ex = ui.global::<ExamsVM>();
    assert!(
        message(ui).starts_with("Grading"),
        "message {:?}; Grade exam waits for {:?}; asks {:?}; grading error {:?}; card open {}; \
         {before}",
        message(ui),
        ex.get_new_block(),
        ex.get_card_asks()
            .iter()
            .map(|a| a.label.to_string())
            .collect::<Vec<_>>(),
        w.h.app.borrow().grading_error(),
        ex.get_new_open(),
    );
    assert!(
        !app.get_notice_open(),
        "the earlier run's notice is done with"
    );
    run_held(&w.h, &w.held);
    // the drawer of the exam graded, with the notice of its run
    click(ui, &tab(ui, "Exams"));
    assert!(ui.global::<ExamsVM>().get_drawer_open());
    let over = one(ui, &app.get_notice_title());
    for l in ["Scan and recognise", "Open results"] {
        assert!(apart(&one(ui, l), &over), "{l} is under the notice");
    }
}

/// D6: in the smallest window the Exams drawer's actions stay clear of a run's notice however
/// many lines the notice takes (a long title, a long exports folder, larger system fonts): the
/// drawer's details scroll above them instead of pushing them under the notice.
#[test]
fn the_drawers_actions_stay_clear_of_a_tall_notice() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    smallest_window(ui);
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            (
                "Exam title",
                "Quiz 1 on trees, heaps, hashing, sorting and the graph algorithms of the first \
                 nine weeks, with the lab questions",
            ),
            ("Course code", "CS 213"),
        ],
    );
    run_held(&w.h, &w.held);
    click(ui, &tab(ui, "Exams"));
    assert!(ui.global::<ExamsVM>().get_drawer_open());
    let over = one(ui, &app.get_notice_title());
    for l in ["Open results", "Exam setup", "Scan and recognise"] {
        assert!(
            apart(&one(ui, l), &over),
            "{l} is under the notice at {:?} {:?}; {}",
            over.absolute_position(),
            over.size(),
            near(ui, "Open results Exam setup Scan and recognise")
        );
    }
}

/// D6: the notice from the keyboard: Escape dismisses it, and once it is dismissed with a click
/// on × the screen keys still work (the button that had the keyboard went with it).
#[test]
fn the_notice_is_dismissed_with_escape_and_the_keys_keep_working() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    assert!(app.get_notice_open());
    assert_eq!(app.get_page(), shell_slint::ui::Page::Scan);
    special(ui, Key::Escape);
    assert!(!app.get_notice_open(), "Escape dismisses it");
    chord(ui, Key::Control, "5");
    assert_eq!(app.get_page(), shell_slint::ui::Page::Results);
    // another run, its notice dismissed with the mouse
    click(ui, &tab(ui, "Exams"));
    press(ui, "New exam");
    grade_with_card(
        &w.h,
        &w.held,
        &[
            ("Scan files or folders", w.scans.to_str().unwrap()),
            ("Exam title", "Quiz 2"),
            ("Course code", "CS 213"),
        ],
    );
    run_held(&w.h, &w.held);
    assert_eq!(app.get_page(), shell_slint::ui::Page::Scan);
    press(ui, "Dismiss the notice");
    assert!(!app.get_notice_open());
    chord(ui, Key::Control, "5");
    assert_eq!(
        app.get_page(),
        shell_slint::ui::Page::Results,
        "the keys still work"
    );
}

/// D6: Review opens on a lane with open items: a lane that has none while others do (cleared,
/// or chosen) offers the lanes where the items are, and Review shown again from another screen
/// (the rail, the notice's Review N items) opens a lane with items, never "Nothing to review".
#[test]
fn review_opens_on_a_lane_with_items() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    click(ui, &tab_of(ui, "Review"));
    let empty = rv
        .get_lanes()
        .iter()
        .find(|l| l.count == 0)
        .expect("a lane with nothing open");
    press(ui, &format!("{}, 0", empty.label));
    assert_eq!(rv.get_queue().row_count(), 0);
    // the canvas offers the lanes that have items
    let other = rv
        .get_lanes()
        .iter()
        .find(|l| l.count > 0)
        .expect("a lane with items");
    one(ui, &format!("{} · {}", other.label, other.count));
    click(ui, &tab(ui, "Results"));
    click(ui, &tab_of(ui, "Review"));
    let shown = rv
        .get_lanes()
        .iter()
        .find(|l| l.selected)
        .expect("a lane shown");
    assert!(shown.count > 0, "{} has items", shown.label);
    assert!(rv.get_queue().row_count() > 0);
    assert!(by_label(ui, "Nothing to review").is_empty());
}

/// A real exam records no duplicate: its identity items offer no Duplicate chip, which could
/// only be refused once accepted, and D leaves the choice as it was. The candidates' keys and
/// Not on roster work as before.
#[test]
fn a_real_identity_item_offers_no_duplicate() {
    use shell_slint::backend::Decision;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "cs211-identity",
        ..MIDTERM
    };
    let ws = exams_folder(&dir.path().join("exams"), &[&spec]);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    click(ui, &tab_of(ui, "Review"));
    let identity = rv
        .get_lanes()
        .iter()
        .find(|l| l.label == "Identity")
        .expect("the Identity lane");
    assert!(identity.count > 0, "an identity to review");
    press(ui, &format!("Identity, {}", identity.count));
    settle();
    assert_eq!(rv.get_kind(), 2, "an identity item is on show");
    let decisions = h.app.borrow().review_history(&h.exam).len();
    let offered = |label: &str| {
        by_label(ui, label).len() + by_label(ui, &format!("{label}, suggested")).len()
    };
    assert_eq!(offered("Not on roster"), 1);
    assert_eq!(offered("Duplicate"), 0, "a real exam offers Duplicate");
    // the keys reach the item: a candidate is chosen, D leaves it chosen, N replaces it
    type_text(ui, "1");
    assert_eq!(h.shell.pending(), Some(Decision::Candidate(0)));
    type_text(ui, "d");
    assert_eq!(
        h.shell.pending(),
        Some(Decision::Candidate(0)),
        "D changed the choice"
    );
    assert!(!message(ui).contains("Duplicate"), "{}", message(ui));
    type_text(ui, "n");
    assert_eq!(h.shell.pending(), Some(Decision::NotOnRoster));
    assert_eq!(h.app.borrow().review_history(&h.exam).len(), decisions);
}

/// D6: exports written before a change are said to be older than the exam: once a decision
/// follows the run that wrote them, its notice and Results' Export… say so, until Write all
/// exports writes them again.
#[test]
fn exports_older_than_a_later_decision_are_said_to_be() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    // a run that writes the exports: the roster, added from Setup
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    run_held(&h, &held);
    let (_, text, steps) = notice(ui);
    assert!(
        steps.contains(&"Open exports folder".to_string()),
        "{steps:?}"
    );
    assert!(!text.contains("written before"), "{text}");
    // a decision after them, the notice on show
    click(ui, &tab_of(ui, "Review"));
    accept_suggestion(ui);
    let (_, text, _) = notice(ui);
    assert!(
        text.ends_with(
            "these exports were written before your latest changes: Write all exports in \
             Results updates them"
        ),
        "{text}"
    );
    click(ui, &tab(ui, "Results"));
    press(ui, "Export…");
    let note = "These exports were written before your latest changes: Write all exports in \
                Results updates them";
    one(ui, note);
    // the bar's button says it too (the notice has its own)
    let said: Vec<String> = by_label(ui, "Open exports folder")
        .iter()
        .filter_map(|e| e.accessible_description())
        .map(|d| d.to_string())
        .filter(|d| !d.is_empty())
        .collect();
    assert_eq!(said, [note]);
    press(ui, "Write all exports");
    assert!(by_label(ui, note).is_empty(), "written again: current");
    let (_, text, _) = notice(ui);
    assert!(!text.contains("written before"), "{text}");
}

/// D5: answering a question of the card keeps the keyboard working: the answer (and the button
/// that had the keyboard) goes, and Grade exam takes the keyboard once nothing waits, so Escape
/// closes the card, Return grades and the shortcuts work, as before the answer.
#[test]
fn answering_on_the_card_keeps_the_keyboard() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    let app = ui.global::<App>();
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let files = synth::write_exam_files(&synth::NEXT, &dir.path().join("files"));
    chord(ui, Key::Control, "n");
    type_into(ui, "Scan files or folders", files.scans.to_str().unwrap());
    settle_card(&w.h, &w.held);
    // the key file's dialog answers the question
    host.will_pick(&[&files.key]);
    press(ui, "Choose a key file…");
    settle_card(&w.h, &w.held);
    assert_eq!(ex.get_card_asks().row_count(), 0, "answered");
    special(ui, Key::Escape);
    assert!(!ex.get_new_open(), "Escape still closes the card");
    chord(ui, Key::Control, "4");
    assert_eq!(
        app.get_page(),
        shell_slint::ui::Page::Review,
        "the keys work"
    );
    // a one-click answer, for other scans without a key: Return grades
    click(ui, &tab(ui, "Exams"));
    chord(ui, Key::Control, "n");
    assert!(ex.get_new_open());
    for (label, text) in [
        ("Answer key file", ""),
        ("Scan files or folders", w.scans.to_str().unwrap()),
    ] {
        click(ui, &one(ui, label));
        chord(ui, Key::Control, "a");
        special(ui, Key::Backspace);
        type_text(ui, text);
    }
    settle_card(&w.h, &w.held);
    press(ui, PROVISIONAL);
    assert_eq!(ex.get_new_block(), "", "nothing waits");
    special(ui, Key::Return);
    assert!(
        w.h.app.borrow().grading_in_progress(),
        "Return on Grade exam: {}",
        message(ui)
    );
}

// ------------------------------------------------------------------ cancelling a run (D7)

/// D7: a new exam being graded is cancelled from the Scan screen after a confirmation: nothing
/// is saved (no exam folder is left, so the next run takes the same name), the scans are
/// untouched, the notice says so and offers the card again, filled as it was.
#[test]
fn cancel_grading_from_the_scan_screen_leaves_no_project() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let scans_before = files_in(&w.scans);
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
    assert!(by_label(ui, "Cancel grading").is_empty(), "asked first");
    // the confirmation, and keeping it running (in the smallest window)
    smallest_window(ui);
    fits(ui, "Cancel grading…");
    press(ui, "Cancel grading…");
    for l in ["Keep grading", "Cancel grading"] {
        fits(ui, l);
    }
    window_size(ui, 1440, 900);
    press(ui, "Keep grading");
    assert!(by_label(ui, "Cancel grading").is_empty());
    assert!(w.h.app.borrow().grading_in_progress());
    // cancelled
    press(ui, "Cancel grading…");
    press(ui, "Cancel grading");
    assert!(message(ui).starts_with("Cancelling"), "{}", message(ui));
    assert!(by_label(ui, "Cancel grading").is_empty(), "the bar closed");
    run_held(&w.h, &w.held);
    let (title, text, steps) = notice(ui);
    assert_eq!(
        format!("{title}. {text}"),
        "Grading cancelled. Nothing was saved; your scan files are unchanged."
    );
    assert_eq!(steps, ["Edit and grade again"]);
    assert!(!w.ws.join("cs-213-quiz-1").exists(), "no folder is left");
    assert_eq!(files_in(&w.ws), Vec::<String>::new());
    assert_eq!(files_in(&w.scans), scans_before, "the scans are untouched");
    assert!(w.h.app.borrow().dashboard().exams.is_empty(), "not listed");
    assert!(w.h.app.borrow().can_create_exam());
    assert_eq!(w.h.app.borrow().create_exam_blocker(), None);
    assert!(by_label(ui, "Cancel grading…").is_empty());

    // Edit and grade again: the card as it was, its answers included, checked again, graded
    // into the same folder
    press(ui, "Edit and grade again");
    assert!(!ui.global::<App>().get_notice_open());
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Exams);
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_new_open());
    assert_eq!(ex.get_new_scans(), w.scans.to_str().unwrap());
    assert_eq!(ex.get_new_title(), "Quiz 1");
    settle_card(&w.h, &w.held);
    assert!(by_label(ui, PROVISIONAL).is_empty(), "answered as before");
    let key = card_row(ui, "Answer key");
    assert!(key.contains("— your answer"), "{key}");
    assert!(enabled(ui, "Grade exam"), "{}", ex.get_new_block());
    assert!(card_row(ui, "Folder").contains("cs-213-quiz-1 —"));
    press(ui, "Grade exam");
    run_held(&w.h, &w.held);
    assert!(w.ws.join("cs-213-quiz-1/project.omrproj").is_dir());
}

/// D7: closing the window while an exam is being graded asks first; kept, the run goes on;
/// cancelled, the window waits for it to stop, then closes, and nothing half-saved is left.
#[test]
fn closing_the_window_while_grading_asks_and_cancels() {
    use slint::platform::WindowEvent;
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    // nothing runs: the window closes at once
    assert!(w.h.shell.close_requested());
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible(), "the window stays");
    assert!(app.get_close_open());
    smallest_window(ui);
    for l in ["Close Mizan?", "Keep it running", "Cancel it and close"] {
        fits(ui, l);
    }
    let card = one(ui, "Close Mizan?");
    let why = card
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(
        why.starts_with("CS 213 Quiz 1 is being graded. Closing cancels it"),
        "{why}"
    );
    press(ui, "Keep it running");
    assert!(!app.get_close_open());
    assert!(w.h.app.borrow().grading_in_progress());

    ui.window().dispatch_event(WindowEvent::CloseRequested);
    press(ui, "Cancel it and close");
    assert!(app.get_closing(), "waiting for the run to stop");
    assert!(ui.window().is_visible());
    // asked again while it waits: the window stays until the run has stopped (closed at
    // once, the run would be killed with the process and leave a half-made exam behind)
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible(), "still waiting for the run");
    assert!(app.get_closing() && app.get_close_open());
    assert!(w.h.app.borrow().grading_in_progress());
    run_held(&w.h, &w.held);
    assert!(!ui.window().is_visible(), "closed once the run stopped");
    assert!(!w.ws.join("cs-213-quiz-1").exists(), "nothing half-saved");
}

/// D7: the close dialog is modal for the keyboard too: Tab and Shift+Tab stay on its two
/// buttons, never reaching the screen underneath.
#[test]
fn the_close_dialog_keeps_the_keyboard() {
    use shell_slint::ui::Page;
    use slint::platform::WindowEvent;
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    assert_eq!(app.get_page(), Page::Scan);
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(app.get_close_open());
    for _ in 0..2 {
        special(ui, Key::Backtab);
    }
    special(ui, Key::Tab);
    // three moves from Keep it running, between the two buttons only: on Cancel it and close
    special(ui, Key::Return);
    assert_eq!(app.get_page(), Page::Scan, "nothing underneath was pressed");
    assert!(app.get_closing(), "the dialog's own button");
    assert!(app.get_close_open());
    run_held(&w.h, &w.held);
    assert!(!ui.window().is_visible(), "closed once the run stopped");
}

/// D7: under the close dialog no shortcut reaches the screen; Escape answers Keep it running,
/// and the keyboard works again once the dialog is gone.
#[test]
fn escape_keeps_the_run_and_gives_the_keys_back() {
    use shell_slint::ui::Page;
    use slint::platform::WindowEvent;
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    chord(ui, Key::Control, "4");
    assert_eq!(app.get_page(), Page::Scan, "no shortcut under the dialog");
    assert!(app.get_close_open());
    special(ui, Key::Escape);
    assert!(!app.get_close_open(), "Escape keeps it running");
    assert!(w.h.app.borrow().grading_in_progress());
    chord(ui, Key::Control, "1");
    assert_eq!(app.get_page(), Page::Exams, "the keys work again");
}

/// Runs the held work to its end on a thread without letting the window fold it in: the state
/// of a run that has read its pages and is being saved, as a click finds it then.
fn run_held_unseen(held: &Held) {
    let work = held.borrow_mut().pop().expect("work was started");
    std::thread::spawn(work).join().expect("worker");
}

/// D7: once the pages are read the run is being saved: Cancel grading is too late, says so
/// and never promises that nothing is saved; the exam is graded and kept, as the notice says.
#[test]
fn a_cancel_once_the_run_is_being_saved_is_too_late() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    let exam = w.h.app.borrow().default_exam().expect("the run's exam");
    run_held_unseen(&w.held);
    assert!(w.h.app.borrow().saving(), "being saved, not folded in yet");
    assert!(
        w.h.app.borrow().can_cancel(&exam).is_none(),
        "no Cancel once saving"
    );
    // the Scan screen as last shown still offers it: the click is answered honestly
    press(ui, "Cancel grading…");
    press(ui, "Cancel grading");
    let msg = message(ui);
    assert!(
        msg.starts_with("Too late to cancel: the pages are read and CS 213 Quiz 1 is being saved"),
        "{msg}"
    );
    assert!(!msg.contains("nothing is saved"), "{msg}");
    assert!(
        by_label(ui, "Cancel grading…").is_empty(),
        "the button went"
    );
    let log: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|l| l.to_string())
        .collect();
    assert!(!log.iter().any(|l| l.contains("cancelling")), "{log:?}");
    w.h.shell.pump();
    let (title, text, _) = notice(ui);
    assert_eq!(title, "CS 213 Quiz 1 is graded");
    assert!(!text.contains("Nothing was saved"), "{text}");
    assert!(w.ws.join("cs-213-quiz-1/project.omrproj").is_dir());
}

/// D7: closing the window while the run is being saved: a cancel is too late, so the window
/// says the exam is kept and offers to close once it is saved, never that nothing is kept.
#[test]
fn closing_while_the_run_is_being_saved_waits_and_keeps_it() {
    use slint::platform::WindowEvent;
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held_unseen(&w.held);
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible());
    let why = one(ui, "Close Mizan?")
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(
        why.starts_with("CS 213 Quiz 1 is being graded. Its pages are read")
            && why.contains("so it is kept"),
        "{why}"
    );
    assert!(!why.contains("keeps nothing"), "{why}");
    assert!(by_label(ui, "Cancel it and close").is_empty());
    press(ui, "Close once saved");
    assert!(app.get_closing() && ui.window().is_visible());
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(ui.window().is_visible(), "still waiting");
    w.h.shell.pump();
    assert!(!ui.window().is_visible(), "closed once saved");
    assert!(w.ws.join("cs-213-quiz-1/project.omrproj").is_dir(), "kept");
}

/// D7: should the window's event loop end while a run is still going, the run is cancelled
/// and waited for before the program ends: a new exam leaves nothing half-made behind.
#[test]
fn a_run_still_going_at_exit_is_cancelled_and_waited_for() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    let work = w.held.borrow_mut().pop().expect("the run");
    let worker = std::thread::spawn(work);
    let backend: &std::cell::RefCell<dyn Backend> = &*w.h.app;
    assert!(shell_slint::backend::wind_down(
        backend,
        std::time::Duration::from_secs(300)
    ));
    worker.join().expect("worker");
    assert!(!w.h.app.borrow().grading_in_progress());
    assert!(!w.ws.join("cs-213-quiz-1").exists(), "nothing half-made");
}

// ------------------------------------------------------------------ roster after grading (D8)

/// The roster CSV of the synthetic exam `spec` (`sheets + 2` students, two absent), with a
/// student listed twice when `duplicate`.
fn roster_file(spec: &synth::Spec, path: &Path, duplicate: bool) {
    let mut csv = "student_id,name,section\n".to_string();
    let rows = synth::roster(spec);
    for r in &rows {
        csv.push_str(&format!("{},{},{}\n", r.id, r.name, r.section));
    }
    if duplicate {
        csv.push_str(&format!("{},Someone Else,171\n", rows[0].id));
    }
    std::fs::write(path, csv).expect("roster file");
}

/// D8: an exam graded without a roster has Add roster… in Setup's top bar (beside Replace
/// key…, at 1280 × 800 too); it opens the roster bar, and goes once the roster is added (step 4
/// still replaces it).
#[test]
fn setup_offers_add_roster_while_the_exam_has_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    let su = ui.global::<SetupVM>();
    smallest_window(ui);
    click(ui, &tab(ui, "Setup"));
    for l in ["Add roster…", "Replace key…", "Import from Remark export…"] {
        fits(ui, l);
    }
    let add = one(ui, "Add roster…");
    assert!(
        add.accessible_description()
            .unwrap_or_default()
            .starts_with("No roster"),
        "{:?}",
        add.accessible_description()
    );
    click(ui, &add);
    assert!(su.get_roster_open());
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    run_held(&h, &held);
    click(ui, &tab(ui, "Setup"));
    assert!(su.get_has_roster());
    assert!(by_label(ui, "Add roster…").is_empty(), "the exam has one");
    one(ui, "4 Roster, done");
}

/// D8: Setup's step 4 Roster opens the roster bar; the roster chosen in the dialog is checked,
/// then every booklet is matched again in the background, as a run on the Scan screen; when it
/// ends the exam has its roster, the step is done and the notice says what was matched.
#[test]
fn setup_roster_step_adds_a_roster_in_the_background() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    let (h, held, host) = window_on(&ws);
    let ui = &h.ui;
    let su = ui.global::<SetupVM>();
    click(ui, &tab(ui, "Setup"));
    assert!(!su.get_has_roster());
    let step = one(ui, "4 Roster, warnings");
    assert!(
        step.accessible_description()
            .unwrap_or_default()
            .starts_with("No roster"),
        "{:?}",
        step.accessible_description()
    );
    click(ui, &step);
    assert!(su.get_roster_open());
    smallest_window(ui);
    for l in [
        "4 Roster, warnings",
        "Roster file",
        "Browse for Roster file",
        "Add roster and match students",
        "Replace key…",
    ] {
        fits(ui, l);
    }
    host.will_pick(&[&roster]);
    press(ui, "Browse for Roster file");
    let req = host.last_request();
    assert_eq!(
        (req.target, req.kind),
        (PickTarget::SetupRoster, PickKind::File)
    );
    assert_eq!(
        req.filters[0],
        ("Roster".to_string(), texts(&["csv", "xlsx"]))
    );
    assert_eq!(su.get_roster_path(), roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    assert!(
        message(ui).starts_with("Adding the roster (8 students)"),
        "{}",
        message(ui)
    );
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
    assert!(h.app.borrow().grading_in_progress());
    assert!(
        ui.global::<ScanVM>()
            .get_batch_label()
            .ends_with("matching students to the roster"),
        "{}",
        ui.global::<ScanVM>().get_batch_label()
    );
    assert!(
        by_label(ui, "Cancel grading…").is_empty(),
        "a graded exam's run"
    );
    run_held(&h, &held);

    let exam = h.app.borrow().default_exam().expect("the exam");
    let (students, matched) = h
        .app
        .borrow()
        .with_project(&exam, |p| {
            (
                p.session.definition.roster.as_ref().map_or(0, Vec::len),
                p.session
                    .booklets
                    .iter()
                    .filter(|b| b.student().is_some())
                    .count(),
            )
        })
        .expect("reopened");
    assert_eq!(students, 8);
    assert!(matched >= 4, "{matched} booklets matched");
    let (title, text, steps) = notice(ui);
    assert_eq!(title, "Roster added to CS 213 Quiz 1");
    assert!(
        text.starts_with(&format!(
            "8 students on the roster · {matched} booklets matched · "
        )),
        "{text}"
    );
    assert!(text.contains("exports in "), "{text}");
    assert!(steps.contains(&"Open results".to_string()), "{steps:?}");
    // the step is done
    click(ui, &tab(ui, "Setup"));
    assert!(su.get_has_roster());
    let step = one(ui, "4 Roster, done");
    assert!(
        step.accessible_description()
            .unwrap_or_default()
            .starts_with("Roster: 8 students"),
        "{:?}",
        step.accessible_description()
    );
}

/// D8: a roster being matched is stopped from the Scan screen after a confirmation (in the
/// smallest window too): kept, the run goes on; stopped, the roster is not added, the exam keeps
/// the roster it had (none here), and the Scan screen reads as cancelled.
#[test]
fn a_roster_match_is_stopped_from_the_scan_screen() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
    assert!(by_label(ui, "Cancel grading…").is_empty(), "no new exam");
    assert!(by_label(ui, "Stop matching").is_empty(), "asked first");
    smallest_window(ui);
    fits(ui, "Stop matching…");
    press(ui, "Stop matching…");
    for l in ["Keep matching", "Stop matching"] {
        fits(ui, l);
    }
    window_size(ui, 1440, 900);
    press(ui, "Keep matching");
    assert!(by_label(ui, "Stop matching").is_empty());
    assert!(h.app.borrow().grading_in_progress());
    press(ui, "Stop matching…");
    press(ui, "Stop matching");
    let msg = message(ui);
    assert!(
        msg.starts_with("Cancelling") && msg.ends_with("the exam keeps the roster it had"),
        "{msg}"
    );
    run_held(&h, &held);
    let (title, text, _) = notice(ui);
    assert_eq!(
        format!("{title}. {text}"),
        "The roster of CS 213 Quiz 1 was not added. Cancelled: the exam keeps the roster it had."
    );
    one(ui, "Cancelled");
    assert_eq!(
        ui.global::<ScanVM>().get_remaining_caption(),
        "the run was cancelled"
    );
    assert!(by_label(ui, "Stop matching…").is_empty(), "nothing runs");
    click(ui, &tab(ui, "Setup"));
    assert!(!ui.global::<SetupVM>().get_has_roster(), "still none");
}

/// D8: while a roster is matched, a change elsewhere is refused naming that run as the Scan
/// screen names it: the exam's name (never its ID), and no scans said to be added.
#[test]
fn a_change_during_the_roster_run_names_that_run() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    assert!(h.app.borrow().grading_in_progress());
    click(ui, &tab_of(ui, "Review"));
    chord(ui, Key::Control, "z");
    let msg = message(ui);
    assert!(
        msg.starts_with(
            "The roster of CS 213 Quiz 1 is being matched: nothing can change until the Scan \
             screen says it is complete"
        ),
        "{msg}"
    );
    assert!(!msg.contains(&h.exam.0), "{msg}");
    run_held(&h, &held);
}

/// D7: scans added from a mistyped folder fail: the notice and the Scan log say what went
/// wrong and what to do in this window, with no command line, exit code, error kind or
/// package path. While they are added nothing offers to stop them (closing the window does);
/// once failed, the Scan screen reads as failed.
#[test]
fn a_failed_run_says_what_to_do_in_this_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Scan"));
    press(ui, "Add scans…");
    let typo = dir.path().join("day 2 scnas");
    type_into(ui, "Scan files or folders to add", typo.to_str().unwrap());
    press(ui, "Add and regrade");
    assert!(h.app.borrow().grading_in_progress());
    for stop in ["Cancel grading…", "Stop matching…"] {
        assert!(by_label(ui, stop).is_empty(), "an added batch: {stop}");
    }
    run_held(&h, &held);
    let (title, text, steps) = notice(ui);
    assert_eq!(title, "Adding scans to CS 213 Quiz 1 failed");
    assert_eq!(
        format!("{:?}", ui.global::<App>().get_notice_tone()),
        "Error",
        "announced at once"
    );
    assert!(
        text.contains("day 2 scnas: no such file or folder")
            && text.contains("Nothing was added; the exam is as it was")
            && text.contains("Add scans…"),
        "{text}"
    );
    assert_eq!(steps, ["Show the Scan log"]);
    let log = ui
        .global::<ScanVM>()
        .get_activity()
        .row_data(0)
        .expect("the Scan log")
        .to_string();
    assert!(log.contains("no such file or folder"), "{log}");
    for t in [&text, &log] {
        for bad in ["exit code", "omr ", "--project", ".omrproj", "input:"] {
            assert!(!t.contains(bad), "{bad:?} in {t}");
        }
    }
    one(ui, "Failed");
    assert!(by_label(ui, "Idle").is_empty());
    let sc = ui.global::<ScanVM>();
    assert_eq!(
        sc.get_remaining_caption(),
        "the run failed: the log below says why"
    );
    assert_eq!(sc.get_remaining_value(), "–");
}

/// A new exam whose grading fails reads as failed wherever it is shown: the Scan screen (its
/// status pill and the time left), its drawer (not graded, no sheets) and the screens that need
/// a graded exam (what to do).
#[test]
fn a_failed_grading_reads_as_failed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    // the scans are gone by the time the run reads them
    std::fs::remove_dir_all(&w.scans).expect("scans removed");
    run_held(&w.h, &w.held);
    let (title, _, _) = notice(ui);
    assert_eq!(title, "Grading CS 213 Quiz 1 failed");
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Scan);
    one(ui, "Failed");
    assert_eq!(
        ui.global::<ScanVM>().get_remaining_caption(),
        "the run failed: the log below says why"
    );
    click(ui, &tab(ui, "Setup"));
    let why = ui.global::<SetupVM>().get_empty_text().to_string();
    assert_eq!(
        why,
        "Grading did not finish: the activity log on the Scan screen says why. Correct it and \
         grade the exam again with New exam"
    );
    click(ui, &tab(ui, "Exams"));
    let drawer = ui.global::<ExamsVM>().get_drawer();
    assert_eq!(
        (drawer.callout_title.as_str(), drawer.callout_text.as_str()),
        ("Not graded", "No sheets yet.")
    );
}

/// D8: exports a run cannot write (results.csv open in Excel on Windows) are named in the
/// notice with what to do, in plain words; the roster itself is added.
#[test]
fn exports_that_cannot_be_written_are_named_with_what_to_do() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, false);
    // a folder stands in for a results file another program keeps open
    let exam_dir = ws.join(QUIZ_1.folder);
    for name in ["results.csv", "results-INFERRED.csv"] {
        let _ = std::fs::remove_file(exam_dir.join(name));
        std::fs::create_dir(exam_dir.join(name)).expect("stand-in");
    }
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    run_held(&h, &held);
    let (title, text, _) = notice(ui);
    assert_eq!(title, "Roster added to CS 213 Quiz 1");
    // the system's own reason sits in the brackets ("Is a directory" on Linux, "Access is
    // denied" on Windows); what to do follows it
    assert!(
        text.contains("The exports were not written: results")
            && text.contains(".csv could not be written (")
            && text.contains(
                "); if it is open in another program, such as Excel, close it. Write them again \
                 with Write all exports in Results"
            ),
        "{text}"
    );
    assert!(
        !text.contains("i/o:") && !text.contains("writes them"),
        "{text}"
    );
}

/// Results' Write all exports names the file it cannot write with the one thing to do about it
/// (the system's error number left out), as a failure: in the error tone, announced at once,
/// and whole in the Exports bar, which stays open to write them again.
#[test]
fn results_name_an_export_they_cannot_write_with_what_to_do() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    // a folder stands in for a results file another program keeps open
    let exam_dir = ws.join(QUIZ_1.folder);
    for name in ["results.csv", "results-INFERRED.csv"] {
        let _ = std::fs::remove_file(exam_dir.join(name));
        std::fs::create_dir(exam_dir.join(name)).expect("stand-in");
    }
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    press(ui, "Export…");
    press(ui, "Write all exports");
    let text = message(ui);
    assert!(
        text.starts_with("The exports were not written: results")
            && text.contains(".csv could not be written (")
            && text.ends_with(
                "); if it is open in another program, such as Excel, close it, then press Write \
                 all exports again"
            ),
        "{text}"
    );
    assert!(
        !text.contains("(os error") && !text.contains("Check that the exam's folder"),
        "{text}"
    );
    assert_eq!(
        format!("{:?}", ui.global::<App>().get_message_tone()),
        "Error"
    );
    said_in_bar(ui, &text);
    assert!(ui.global::<ResultsVM>().get_export_open());
}

/// Asserts that `list` ("a, b, c and 10 more") names three of `gone`, the files an export took
/// away, then how many more it took away.
fn names_three_and_counts_the_rest(list: &str, gone: &[String]) {
    let more = format!(" and {} more", gone.len() - 3);
    let shown = list
        .strip_suffix(&more)
        .unwrap_or_else(|| panic!("{list:?} ends with {more:?}"));
    let shown: Vec<&str> = shown.split(", ").collect();
    assert_eq!(shown.len(), 3, "{list}");
    for f in shown {
        assert!(
            gone.iter().any(|g| g == f),
            "{f} was not taken away: {gone:?}"
        );
    }
}

/// Write all exports after the instructor's key replaced the inferred one names the files of
/// the earlier export it took away, those of the inferred key: three of them and how many more,
/// in the status line and in the Exports bar. An export that took nothing away says nothing of
/// it.
#[test]
fn results_name_the_earlier_files_an_export_removed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let key = dir.path().join("key.csv");
    key_file(&QUIZ_1, &key);
    let exam_dir = ws.join(QUIZ_1.folder);
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    press(ui, "Export…");
    press(ui, "Write all exports");
    let said = message(ui);
    assert!(
        said.starts_with("Wrote ") && !said.contains("Removed"),
        "{said}"
    );
    let before = files_in(&exam_dir);
    assert!(
        before.contains(&"results-INFERRED.csv".to_string()),
        "{before:?}"
    );
    // the instructor's key replaces the inferred one
    click(ui, &tab(ui, "Setup"));
    press(ui, "Replace key…");
    type_into(ui, "Key file", key.to_str().unwrap());
    press(ui, "Replace and rescore");
    assert!(message(ui).contains("in force"), "{}", message(ui));
    click(ui, &tab(ui, "Results"));
    if !ui.global::<ResultsVM>().get_export_open() {
        press(ui, "Export…");
    }
    press(ui, "Write all exports");
    let said = message(ui);
    let after = files_in(&exam_dir);
    let gone: Vec<String> = before.into_iter().filter(|f| !after.contains(f)).collect();
    assert!(
        gone.len() > 3 && gone.iter().all(|f| f.contains("-INFERRED")),
        "{gone:?}"
    );
    assert!(!after.iter().any(|f| f.contains("-INFERRED")), "{after:?}");
    let list = said
        .split_once(" Removed from the earlier export: ")
        .and_then(|(_, list)| list.strip_suffix('.'))
        .unwrap_or_else(|| panic!("{said}"));
    names_three_and_counts_the_rest(list, &gone);
    said_in_bar(ui, &said);
}

/// The exports a run writes when it ends name, in the Scan log, the files of the earlier export
/// they took away: those of the inferred key that the key sheets read in Setup replaced.
#[test]
fn a_run_names_the_earlier_exports_it_removed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let keys = synth::write_key_sheets(&QUIZ_1, &dir.path().join("keys"), false);
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    let exam_dir = ws.join(QUIZ_1.folder);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    press(ui, "Export…");
    press(ui, "Write all exports");
    assert!(message(ui).starts_with("Wrote "), "{}", message(ui));
    let before = files_in(&exam_dir);
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", &both);
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(msg.ends_with("nothing changes until you confirm"), "{msg}");
    press(ui, "Confirm every version");
    let msg = message(ui);
    assert!(msg.starts_with("Applying the key"), "{msg}");
    run_held(&h, &held);
    let after = files_in(&exam_dir);
    let gone: Vec<String> = before.into_iter().filter(|f| !after.contains(f)).collect();
    assert!(
        gone.len() > 3 && gone.iter().all(|f| f.contains("-INFERRED")),
        "{gone:?}"
    );
    let log: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|l| l.to_string())
        .collect();
    let line = log
        .iter()
        .find(|l| l.contains(" · wrote ") && l.contains(" export files to "))
        .unwrap_or_else(|| panic!("{log:?}"));
    let list = line
        .split_once("; removed from the earlier export: ")
        .map(|(_, list)| list)
        .unwrap_or_else(|| panic!("{line}"));
    names_three_and_counts_the_rest(list, &gone);
}

/// D8: a roster the core refuses (a student number listed twice) is refused at once, in the
/// status line, with nothing started and the exam as it was; the bar stays open to fix it. The
/// refusal names the file's own lines (its titles are line 1) and shows the student number
/// masked.
#[test]
fn a_refused_roster_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let roster = dir.path().join("roster.csv");
    roster_file(&QUIZ_1, &roster, true);
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    let msg = message(ui);
    assert!(
        msg.starts_with("roster refused") && msg.contains("appears 2 times"),
        "{msg}"
    );
    // the first student is on line 2, the copy on the file's last line
    let students = synth::roster(&QUIZ_1);
    let lines = format!("(lines 2 and {})", students.len() + 2);
    assert!(
        msg.contains(&lines) && msg.contains("remove the extra row or correct the number"),
        "{msg}"
    );
    assert!(!msg.contains(&students[0].id), "{msg}");
    assert!(held.borrow().is_empty(), "nothing started");
    assert!(!h.app.borrow().grading_in_progress());
    assert_eq!(ui.global::<App>().get_page(), shell_slint::ui::Page::Setup);
    assert!(
        ui.global::<SetupVM>().get_roster_open(),
        "the bar stays to fix it"
    );
    let exam = h.app.borrow().default_exam().expect("the exam");
    let roster_now = h
        .app
        .borrow()
        .with_project(&exam, |p| p.session.definition.roster.is_some())
        .expect("still open");
    assert!(!roster_now);
}

/// D8: what a roster added after grading is warned for names the student's line in the file
/// (its titles are line 1), as its refusal does, with the student number masked: the Scan log
/// says "roster line 3", never the student's place in the roster or "roster: roster". A warning
/// that names no line says it is the roster's.
#[test]
fn a_roster_added_after_grading_names_its_lines_with_the_numbers_masked() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    // the number on line 3 lost its leading zero in a spreadsheet: the roster is added with the
    // zero restored, and warned for it; the one on line 4 has a digit too many
    let students = synth::roster(&QUIZ_1);
    let row = |r: &omr_app::exam::RosterStudent| format!("{},{},{}\n", r.id, r.name, r.section);
    let mut csv = format!("student_id,name,section\n{}", row(&students[0]));
    csv.push_str("900000017,Reem Al-Ghamdi,171\n");
    csv.push_str("92000004321,Lama Al-Harbi,171\n");
    for r in &students[1..] {
        csv.push_str(&row(r));
    }
    let roster = dir.path().join("roster.csv");
    std::fs::write(&roster, csv).expect("roster file");
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    press(ui, "4 Roster, warnings");
    type_into(ui, "Roster file", roster.to_str().unwrap());
    press(ui, "Add roster and match students");
    run_held(&h, &held);
    let (title, _, _) = notice(ui);
    assert_eq!(title, "Roster added to CS 213 Quiz 1");
    let log = scan_log(ui);
    for said in [
        " · roster line 3: leading zeros restored (••••••017 → •••••••017)",
        " · roster line 4: the ID does not fit the ",
        " · roster: IDs of different lengths: ",
    ] {
        assert!(log.iter().any(|l| l.contains(said)), "{said}: {log:?}");
    }
    for never in ["roster: roster", "roster entry", "900000017", "92000004321"] {
        assert!(!log.iter().any(|l| l.contains(never)), "{never}: {log:?}");
    }
}

// ------------------------------------------------------------- the workflow's screenshots

/// A spawner that starts the work on a thread at once, as the binary's does (a screenshot waits
/// for it with `settle`).
fn thread_spawner() -> shell_slint::app_backend::Spawn {
    Box::new(|work| {
        std::thread::Builder::new()
            .spawn(work)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

/// The New-exam card's screenshots are made from an exam's files, typed as an instructor types
/// them (`~` for the home folder), its scans checked before the capture (never "Checking…"),
/// with the Browse buttons the app shows: with the scans alone the answer key is asked and
/// Grade exam waits; with the key, roster and CLO files beside them nothing is asked, the title
/// and course come from the scans' folder name and the card's folder reads `~` too.
#[test]
fn screenshots_make_the_card_from_an_exams_files() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let dir = tempfile::Builder::new()
        .prefix(".mizan-test-")
        .tempdir_in(&home)
        .expect("temp dir in the home folder");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::NEXT
    };
    let files = synth::write_exam_files(&spec, &dir.path().join("to-grade"));
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("workspace");
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(thread_spawner());
    let h = harness_in(app);
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    let given = screenshot::ShotFiles {
        card: Some(screenshot::CardFiles {
            scans: vec![files.scans.clone()],
            key: files.key.clone(),
            roster: files.roster.clone(),
            clo: files.clo.clone(),
            id_scheme: "digits:10".into(),
        }),
        ..Default::default()
    };
    let shots = screenshot::card_shots();
    let shot = |name: &str| *shots.iter().find(|s| s.name == name).expect(name);
    h.shell.set_host(screenshot::display_host());
    let stage = |shot: &screenshot::Shot| {
        screenshot::stage_with(&h.shell, &*h.app, shot, &given);
        if h.app.borrow_mut().settle() {
            h.shell.refresh_all();
        }
    };
    let sep = std::path::MAIN_SEPARATOR;
    let rel = dir
        .path()
        .strip_prefix(&home)
        .expect("below home")
        .display();

    stage(&shot("exams-new-ask"));
    assert!(ex.get_new_open());
    assert_eq!(ex.get_survey_state(), 2, "{}", ex.get_survey_text());
    assert_eq!(
        ex.get_new_scans(),
        format!("~{sep}{rel}{sep}to-grade{sep}CS213 Quiz 1")
    );
    assert_eq!(ex.get_new_key(), "", "the scans alone");
    let asks: Vec<String> = ex
        .get_card_asks()
        .iter()
        .map(|a| a.label.to_string())
        .collect();
    assert_eq!(asks, ["Answer key"]);
    assert!(!enabled(ui, "Grade exam"));
    assert!(!browse_buttons(ui).is_empty(), "the app's Browse buttons");

    stage(&shot("exams-new-ready"));
    assert_eq!(ex.get_survey_state(), 2, "{}", ex.get_survey_text());
    assert_eq!(
        ex.get_new_roster(),
        format!("~{sep}{rel}{sep}to-grade{sep}roster.csv")
    );
    assert_eq!(ex.get_card_asks().row_count(), 0, "nothing asked");
    assert!(enabled(ui, "Grade exam"));
    // the scheme typed under Advanced options, open: the synthetic numbers fit it
    assert!(ex.get_new_advanced());
    assert!(
        card_row(ui, "Student ID").starts_with("Student ID: 10-digit number — typed"),
        "{}",
        card_row(ui, "Student ID")
    );
    for (label, value) in [
        ("Answer key", "Answer key: key.csv — key file".to_string()),
        ("Title", "Title: Quiz 1 — folder name".into()),
        ("Course", "Course: CS 213 — folder name".into()),
        (
            "Folder",
            format!("Folder: ~{sep}{rel}{sep}exams{sep}cs-213-quiz-1 — "),
        ),
    ] {
        let row = card_row(ui, label);
        assert!(row.starts_with(&value), "{row}");
    }

    // the card as it opens: nothing typed
    stage(&screenshot::Shot {
        card: 0,
        ..shot("exams-new-ready")
    });
    assert_eq!(ex.get_new_scans(), "");
    assert_eq!(ex.get_new_clo(), "");
    assert!(!ex.get_new_advanced(), "folded again");
    assert_eq!(ex.get_survey_state(), 0);
}

/// The notice's screenshot (a `--grade` run) shows the notice of the run that ended on its own
/// shot only: the other shots hide it, and the next theme's shot shows it again.
#[test]
fn screenshots_show_the_notice_on_its_shot_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    // the run ends without the window taking its notice, as a screenshot run waits for it
    let work = w.held.borrow_mut().pop().expect("the run");
    std::thread::spawn(work).join().expect("worker");
    let t0 = std::time::Instant::now();
    while w.h.app.borrow().grading_in_progress() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(60));
        w.h.app.borrow_mut().pump();
    }
    assert!(!app.get_notice_open());
    let scan = screenshot::real_shots(&*w.h.app.borrow())
        .into_iter()
        .find(|s| s.name == "scan")
        .expect("the scan shot");
    let notice = screenshot::notice_shot();
    // light, then dark
    for _ in 0..2 {
        screenshot::stage(&w.h.shell, &*w.h.app, &scan);
        assert!(!app.get_notice_open(), "not on another shot");
        screenshot::stage(&w.h.shell, &*w.h.app, &notice);
        assert!(app.get_notice_open());
        assert_eq!(app.get_notice_title(), "CS 213 Quiz 1 is graded");
        assert_eq!(app.get_page(), shell_slint::ui::Page::Scan);
    }
}

/// An exams folder with no exam has one screenshot, its empty state, with the actions the app
/// shows (Open another folder… needs the folder dialog the screenshots show, See a demo the
/// app's way to start the demo).
#[test]
fn screenshots_of_an_empty_folder_show_its_empty_state() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let shots = screenshot::real_shots(&*w.h.app.borrow());
    let names: Vec<&str> = shots.iter().map(|s| s.name).collect();
    assert_eq!(names, ["exams-empty"]);
    w.h.shell.set_host(screenshot::display_host());
    screenshot::stage(&w.h.shell, &*w.h.app, &shots[0]);
    one(ui, "No exams in this folder yet");
    for action in [
        "New exam…",
        "Open another folder…",
        "Import from Remark export…",
        "See a demo",
    ] {
        one(ui, action);
    }
}

// ------------------------------------------------------- long work off the window's thread

/// The scores of the exam's current results, student by student.
fn scores(p: &ExamProject) -> Vec<String> {
    let run = p
        .scoring
        .as_ref()
        .expect("scored")
        .run
        .as_ref()
        .expect("a score run");
    run.students
        .iter()
        .map(|s| format!("{:?}", s.final_pct))
        .collect()
}

/// The key read in Setup from the instructor's answer sheets was applied on the window's
/// thread: every page was read again while the window froze. Confirmed, the window says at once
/// what started, a second press meanwhile starts nothing more, and the key is applied in the
/// background as a run the Scan screen follows; a change meanwhile is refused naming the run.
/// When it ends the notice says so, once, and the scores are those the same key sheets give
/// applied in place.
#[test]
fn the_key_from_answer_sheets_is_applied_in_the_background() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let keys = synth::write_key_sheets(&QUIZ_1, &dir.path().join("keys"), false);
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    let app = ui.global::<App>();
    let exam = h.app.borrow().default_exam().expect("the exam");
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", &both);
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(msg.ends_with("nothing changes until you confirm"), "{msg}");
    let before = held.borrow().len();
    // pressed twice before the window's next turn: confirmed once
    let confirm = one(ui, "Confirm every version");
    confirm.invoke_accessible_default_action();
    confirm.invoke_accessible_default_action();
    assert!(app.get_busy());
    assert_eq!(app.get_message(), "Confirming the key…");
    assert_eq!(
        message(ui),
        "Applying the key: every page is read again. The Scan screen follows it."
    );
    assert!(
        !app.get_busy(),
        "the window is free while the key is applied"
    );
    assert_eq!(held.borrow().len(), before + 1, "one run");
    assert_eq!(
        h.app.borrow().running().as_deref(),
        Some("The key of CS 213 Quiz 1 is being applied")
    );
    assert_eq!(app.get_page(), shell_slint::ui::Page::Scan);
    let label = ui.global::<ScanVM>().get_batch_label();
    assert!(label.ends_with("applying the key"), "{label}");
    // a change meanwhile is refused, naming the run
    click(ui, &tab(ui, "Setup"));
    assert!(by_label(ui, "Confirm every version").is_empty());
    let again = h.app.borrow_mut().confirm_key_sheets(&exam, None, &[]);
    assert_eq!(
        again.expect_err("refused").to_string(),
        "The key of CS 213 Quiz 1 is being applied: nothing can change until the Scan screen \
         says it is complete"
    );
    run_held(&h, &held);

    let (title, text, steps) = notice(ui);
    assert_eq!(title, "Key applied to CS 213 Quiz 1");
    assert!(
        text.starts_with("Key version ")
            && text.contains(
                " in force: read from key-sheet-A.jpg, key-sheet-B.jpg (stored with the exam's \
                 scans), confirmed by you"
            )
            && text.contains(" · exports in "),
        "{text}"
    );
    assert!(steps.contains(&"Open results".to_string()), "{steps:?}");
    assert!(!message(ui).starts_with("Applying"), "{}", message(ui));
    press(ui, "Dismiss the notice");
    h.shell.pump();
    assert!(!app.get_notice_open(), "said once");
    let r = h.app.borrow().results(&exam).expect("results");
    assert!(r.key_label.contains("in force"), "{}", r.key_label);
    // the same key sheets applied in place, on the same exam graded again
    let other = exams_folder(&dir.path().join("in-place"), &[&QUIZ_1]);
    let mut here = AppBackend::workspace(&other, "principal:a11");
    let same = here.default_exam().expect("the exam");
    here.read_key_sheets(&same, &keys).expect("read");
    let said = here.confirm_key_sheets(&same, None, &[]).expect("applied");
    assert!(said.contains(" in force: "), "{said}");
    let ours = h
        .app
        .borrow()
        .with_project(&exam, scores)
        .expect("reopened");
    assert_eq!(ours.len(), QUIZ_1.sheets);
    assert_eq!(
        ours,
        here.with_project(&same, scores).expect("open"),
        "the same scores"
    );
}

/// The flag stability of an exam's results ran on the window's thread when no flag asked for
/// it: its resamples (every item's confidence interval) froze the window as Results opened.
/// It runs in the background whatever the flags: asked for again while it runs it is not
/// started twice, and once it has reported it is not asked for again for the same results.
#[test]
fn flag_stability_runs_in_the_background_without_a_flag() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1]);
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let exam = app.default_exam().expect("the exam");
    let flags = app
        .with_project(&exam, |p| {
            let s = p.scoring.as_ref().expect("scored");
            let run = s.run.as_ref().expect("a score run");
            let data = omr_analytics::AnalysisData::from_run(run, &s.prep.matrix);
            omr_analytics::analyze(&data, &omr_analytics::AnalyticsConfig::default()).flags
        })
        .expect("open");
    assert!(
        flags.iter().all(|f| f.rank() > 4),
        "no flag whose stability is assessed: {:?}",
        flags.iter().map(|f| f.rank()).collect::<Vec<_>>()
    );
    assert!(app.results(&exam).is_some());
    assert_eq!(
        held.borrow().len(),
        1,
        "the stability job waits for a thread"
    );
    assert!(app.results(&exam).is_some());
    assert_eq!(held.borrow().len(), 1, "started once");
    let work = held.borrow_mut().pop().expect("the stability job");
    std::thread::spawn(work).join().expect("stability job");
    assert!(app.pump(), "its report is taken in");
    assert!(app.results(&exam).is_some());
    assert!(held.borrow().is_empty(), "known for these results");
}

/// Key sheets read in Setup while another exam's run is going wait for it: confirmed then, they
/// are refused naming that run, nothing starts and they stay read. Confirmed once the run is
/// complete, the key is applied, and the notice no longer calls the results provisional.
#[test]
fn the_key_from_answer_sheets_waits_for_another_exams_run() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = exams_folder(&dir.path().join("exams"), &[&QUIZ_1, &QUIZ_9]);
    let keys = synth::write_key_sheets(&QUIZ_1, &dir.path().join("keys"), false);
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    let more = synth::write_scans(
        &synth::Spec {
            sheets: 2,
            seed: 20_261_208,
            ..QUIZ_9
        },
        &dir.path().join("more"),
    );
    let (h, held, _host) = window_on(&ws);
    let ui = &h.ui;
    let app = ui.global::<App>();
    assert!(
        app.get_course().starts_with("CS 213"),
        "{}",
        app.get_course()
    );
    let quiz_9 = {
        let rows = ui.global::<ExamsVM>().get_rows();
        let row = rows
            .iter()
            .find(|r| r.code == "CS 299")
            .expect("CS 299 listed");
        ExamId(row.id.to_string())
    };
    click(ui, &tab(ui, "Setup"));
    press(ui, "Read key from answer sheet…");
    type_into(ui, "Key-sheet files", &both);
    press(ui, "Read key sheets");
    let msg = message(ui);
    assert!(msg.ends_with("nothing changes until you confirm"), "{msg}");
    h.app
        .borrow_mut()
        .add_scans(&quiz_9, &[more])
        .expect("scans added to the other exam");
    let before = held.borrow().len();
    press(ui, "Confirm every version");
    assert_eq!(
        message(ui),
        "CS 299 Quiz 9 is being graded: confirm the key when the Scan screen says it is complete"
    );
    assert_eq!(held.borrow().len(), before, "nothing started");
    assert_eq!(
        h.app.borrow().running().as_deref(),
        Some("Scans are being added to CS 299 Quiz 9")
    );
    assert!(enabled(ui, "Confirm every version"), "still read");
    run_held(&h, &held);
    press(ui, "Dismiss the notice");
    press(ui, "Confirm every version");
    assert_eq!(
        message(ui),
        "Applying the key: every page is read again. The Scan screen follows it."
    );
    run_held(&h, &held);
    let (title, text, _) = notice(ui);
    assert_eq!(title, "Key applied to CS 213 Quiz 1");
    assert!(
        text.contains(" in force: read from key-sheet-A.jpg, key-sheet-B.jpg")
            && !text.contains("provisional until you replace the key"),
        "{text}"
    );
}

/// Escape pressed in the notice dismisses it, and the keyboard goes back to the window from
/// the notice's button that had it: Shift+Tab from the window reaches the notice's × (its last
/// control), Escape dismisses the notice, and the screen keys still work.
#[test]
fn escape_in_the_notice_gives_the_keys_back() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let app = ui.global::<App>();
    press(ui, "New exam");
    grade_with_card(&w.h, &w.held, &quiz_1(&w.scans));
    run_held(&w.h, &w.held);
    assert!(app.get_notice_open());
    assert_eq!(app.get_page(), shell_slint::ui::Page::Scan);
    special(ui, Key::Backtab);
    special(ui, Key::Escape);
    assert!(!app.get_notice_open(), "Escape dismisses it");
    chord(ui, Key::Control, "5");
    assert_eq!(
        app.get_page(),
        shell_slint::ui::Page::Results,
        "the keys still work"
    );
}

/// An empty exams folder offers the demo when the window can start it: See a demo, a quiet
/// button beside New exam…, starts it in a window of its own, once a click, and the folder stays
/// as it was; a click while the demo is open says so; a demo that cannot start says why. Nothing
/// to start it with, no button.
#[test]
fn an_empty_folder_offers_the_demo() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    one(ui, "No exams in this folder yet");
    assert!(
        by_label(ui, "See a demo").is_empty(),
        "no demo to start, no button"
    );
    let host = FakeHost::new();
    w.h.shell.set_host(host.host(Prefs::default()));
    let demo = one(ui, "See a demo");
    assert_eq!(
        demo.accessible_description().as_deref(),
        Some(
            "Opens a second window with invented exams. Nothing in it is read from or written \
             to your exams folder"
        )
    );
    let quiet = i_slint_backend_testing::ElementQuery::from_root(ui)
        .match_descendants()
        .match_inherits("GhostButton")
        .find_all()
        .into_iter()
        .any(|e| e.accessible_label().as_deref() == Some("See a demo"));
    assert!(quiet, "New exam… stays the only primary button");
    click(ui, &demo);
    assert_eq!(host.demos.get(), 1);
    assert_eq!(message(ui), "Opened the demo in a second window");
    one(ui, "No exams in this folder yet");
    // while the demo started from this window is open, a click opens no other and says so
    w.h.shell.set_host(shell_slint::host::Host {
        demo: Some(std::rc::Rc::new(|| {
            Ok(shell_slint::host::DemoStart::AlreadyOpen)
        })),
        ..host.host(Prefs::default())
    });
    press(ui, "See a demo");
    assert_eq!(message(ui), "The demo is already open in a second window");
    assert_eq!(
        ui.global::<App>().get_message_tone(),
        shell_slint::ui::Tone::Info
    );
    // a demo that cannot start says why
    w.h.shell.set_host(shell_slint::host::Host {
        demo: Some(std::rc::Rc::new(|| Err("no such program".to_string()))),
        ..host.host(Prefs::default())
    });
    press(ui, "See a demo");
    assert_eq!(host.demos.get(), 1);
    assert_eq!(message(ui), "The demo could not be opened: no such program");
}

/// The New-exam card gives the scanner settings where the scans are chosen, while it has
/// no scans and once a check of them was stopped; the check, and then what it found, take their
/// place.
#[test]
fn the_new_exam_card_gives_the_scanner_settings_until_the_scans_are_checked() {
    let dir = tempfile::tempdir().expect("temp dir");
    let w = workspace(dir.path());
    let ui = &w.h.ui;
    let ex = ui.global::<ExamsVM>();
    let given = "From the scanner: PDF or TIFF, greyscale at 200 to 300 dpi or black and white \
                 at 600 dpi, with compact PDF off.";
    let settings = || -> Vec<String> {
        with_prefix(ui, "From the scanner")
            .into_iter()
            .map(|(l, _)| l)
            .collect()
    };
    press(ui, "New exam");
    assert_eq!(ex.get_survey_state(), 0, "no scans yet");
    assert_eq!(settings(), [given]);
    type_into(ui, "Scan files or folders", w.scans.to_str().unwrap());
    support::harness::pause_typing();
    assert_eq!(ex.get_survey_state(), 1, "the scans are being checked");
    assert!(settings().is_empty(), "the check takes their place");
    press(ui, "Stop checking");
    assert_eq!(ex.get_survey_state(), 3);
    assert_eq!(settings(), [given], "a stopped check gives them again");
    press(ui, "Check the scans again");
    run_survey(&w.h, &w.held);
    assert_eq!(ex.get_survey_state(), 2);
    assert!(
        settings().is_empty(),
        "what the check found takes their place"
    );
}

/// A change the exam's folder refuses (a full disk) is said with why, and the next one is saved
/// once there is room: the window opens the exam again itself, as it was last saved. Every later
/// change used to be refused, also after Refresh, until the exams folder was opened again.
#[test]
fn a_refused_change_does_not_hold_up_the_next_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&QUIZ_1, dir.path());
    let sql = |s: &str| {
        let db = omr_store::db::open_writer(&built.project.join("project.db")).unwrap();
        db.execute_batch(s).unwrap();
    };
    let (h, _held, _host) = window_on(dir.path());
    let ui = &h.ui;
    click(ui, &tab_of(ui, "Review"));
    sql(
        "CREATE TRIGGER refused BEFORE INSERT ON events WHEN NEW.type = 'ReviewItemDeferred' \
         BEGIN SELECT RAISE(ABORT, 'no room'); END;",
    );
    press(ui, "Defer");
    assert!(message(ui).contains("no room"), "{}", message(ui));
    sql("DROP TRIGGER refused;");
    press(ui, "Defer");
    assert!(message(ui).starts_with("Deferred "), "{}", message(ui));
}

/// The short form of the recognition configuration `exam` was graded with, as the status bar
/// writes it ("7f3a…b21c").
fn config_of(exam: &synth::Built) -> String {
    let p = ExamProject::open_read_only(&exam.project).expect("the exam opens");
    let h = p.session.manifest.config_sha384;
    format!("{}…{}", &h[..4], &h[h.len() - 4..])
}

/// The status bar names the recognition configuration of the exam on show, not that of
/// the exam the window opened first, and Scan names it once, its workers beside it. Two
/// synthetic exams graded with different configurations: CS 213 reviews every double mark, CS
/// 214 (graded from its key sheets, older) reads a confident one as one mark.
#[test]
fn the_status_bar_names_the_configuration_of_the_exam_on_show() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let quiz = config_of(&synth::build(&QUIZ_1, &ws));
    let final_spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    let fin = config_of(&synth::build_with_key_sheets(&final_spec, &ws));
    assert_ne!(quiz, fin, "two configurations");
    let (h, _held, _host) = window_on(&ws);
    let ui = &h.ui;
    let app = ui.global::<App>();
    assert!(app.get_engine().ends_with(&quiz), "{}", app.get_engine());
    let rows: Vec<ElementHandle> = with_prefix(ui, "CS 214 ")
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .collect();
    assert_eq!(rows.len(), 1, "one row of CS 214 in the Exams table");
    click(ui, &rows[0]);
    assert!(
        app.get_engine().ends_with(&fin),
        "the exam on show: {}",
        app.get_engine()
    );
    click(ui, &tab(ui, "Scan"));
    let shown = all_texts(ui);
    let engine = app.get_engine().to_string();
    let named: std::collections::BTreeSet<&str> = shown
        .iter()
        .map(String::as_str)
        .filter(|t| t.contains(&fin))
        .collect();
    assert_eq!(named, [engine.as_str()].into(), "named once");
    assert!(!shown.iter().any(|t| t.contains(&quiz)), "{shown:?}");
    // "1 worker", "4 workers"
    let workers = |t: &str| {
        t.split_once(' ').is_some_and(|(n, word)| {
            n.parse::<u32>()
                .is_ok_and(|n| word == if n == 1 { "worker" } else { "workers" })
        })
    };
    assert!(shown.iter().any(|t| workers(t)), "{shown:?}");
}
