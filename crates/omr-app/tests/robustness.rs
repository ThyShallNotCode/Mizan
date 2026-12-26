//! Review findings turned into regression tests (synthetic sheets only, no real data): a
//! rescanned sheet (same verified serial, different bytes), forms declared in another order
//! than printed, a sheet of an older template revision, a blank booklet, one blank on two pages, a
//! page scanned at too low a resolution, and review-state and key-editing invariants.

mod common;

use omr_app::model::PageStatus;
use omr_app::store::REALIGNED_EVENT;
use omr_app::{
    Action, Decision, ExamDefinition, ExamProject, FormKey, GradeOptions, IdSchemeChoice, ItemKind,
    ItemState, KeySource, RosterStudent, TemplateChoice,
};
use omr_forms::{ExamKey, Template, TemplateSpec};
use omr_model::{CancelMode, ExamId, TemplateRevision};
use omr_sim::{CorpusConfig, PageTruth};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const QUESTIONS: u16 = 20;
const OPTIONS: u8 = 4;
const KEY: [u8; 32] = [0x3c; 32];

fn spec(revision: u16) -> TemplateSpec {
    let mut s = TemplateSpec::standard(
        ExamId(uuid::Uuid::from_u128(
            0x0190_1234_5678_7abc_8def_0000_0000_0042,
        )),
        QUESTIONS,
        OPTIONS,
        CancelMode::EraseOnly,
    );
    s.forms = 2;
    s.revision = TemplateRevision(revision);
    s.title = "Robustness quiz".into();
    s
}

fn roster_ids() -> Vec<String> {
    (0..12)
        .map(|i| format!("4211{:05}", 300 + i * 11))
        .collect()
}

fn key_letters(form: usize) -> Vec<String> {
    (0..QUESTIONS)
        .map(|q| {
            char::from(b'A' + ((q as usize * 3 + form) % usize::from(OPTIONS)) as u8).to_string()
        })
        .collect()
}

/// A corpus of `sheets` own-form sheets of template revision `revision` (all blank when
/// `blank`).
fn corpus(
    dir: &Path,
    sheets: u32,
    seed: u64,
    revision: u16,
    blank: bool,
) -> (PathBuf, BTreeMap<u32, PageTruth>) {
    corpus_of(spec(revision), dir, sheets, seed, blank)
}

/// The same, on the sheets of `spec`.
fn corpus_of(
    spec: TemplateSpec,
    dir: &Path,
    sheets: u32,
    seed: u64,
    blank: bool,
) -> (PathBuf, BTreeMap<u32, PageTruth>) {
    let t = Template::build(spec).unwrap();
    let mut cfg = CorpusConfig::standard(sheets, seed);
    cfg.roster = roster_ids();
    cfg.threads = 2;
    if blank {
        cfg.rates.blank = 1.0;
        cfg.rates.multi = 0.0;
        cfg.rates.erasure = 0.0;
        cfg.rates.light = 0.0;
        cfg.rates.dot = 0.0;
        cfg.rates.check_or_x = 0.0;
        cfg.rates.crossed_out = 0.0;
        cfg.rates.stray_per_sheet = 0.0;
    }
    omr_sim::corpus::write_corpus(&t, &ExamKey::from_bytes(KEY), &cfg, dir).unwrap();
    let truth = omr_sim::corpus::read_truth(&dir.join("truth.jsonl"))
        .unwrap()
        .into_iter()
        .map(|p| (p.booklet, p))
        .collect();
    (dir.join("images"), truth)
}

/// The exam definition, with the forms declared in `forms` order (keys follow the letters).
fn definition(forms: &[&str]) -> ExamDefinition {
    let mut d = ExamDefinition::new(
        "Robustness",
        TemplateChoice::Generated(Box::new(spec(1))),
        QUESTIONS,
        OPTIONS,
        forms.iter().map(|f| (*f).to_string()).collect(),
        CancelMode::EraseOnly,
    );
    d.page_code_key_hex = Some(hex::encode(KEY));
    d.key = KeySource::Provided {
        forms: forms
            .iter()
            .map(|f| FormKey {
                form: (*f).into(),
                answers: key_letters(usize::from(f.as_bytes()[0] - b'A')),
            })
            .collect(),
    };
    d.roster = Some(
        roster_ids()
            .into_iter()
            .enumerate()
            .map(|(i, id)| RosterStudent {
                id,
                name: format!("Student {i}"),
                name_ar: String::new(),
                section: "101".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    d.id_scheme = IdSchemeChoice::Digits(9);
    d.exam_id = d.derived_exam_id();
    d.validate().unwrap();
    d
}

fn grade(def: &ExamDefinition, inputs: &[PathBuf], out: &Path) -> ExamProject {
    common::private_key_dir();
    let opts = GradeOptions {
        threads: 2,
        project_dir: Some(out.join("project.omrproj")),
        snapshot_utc: Some("2026-10-17T09:00:00Z".into()),
        operator: "principal:test".into(),
        max_pages: None,
        cancel: Default::default(),
    };
    let mut p = ExamProject::grade(def, inputs, &opts, &|_| {}).unwrap();
    p.export(out).unwrap();
    p
}

fn files_of(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    v.sort();
    v
}

#[test]
fn forms_declared_in_another_order_map_by_the_printed_letter() {
    let dir = tempfile::tempdir().unwrap();
    let (images, truth) = corpus(&dir.path().join("corpus"), 6, 11, 1, false);
    // The key file listed form B first: the definition's order is B, A.
    let def = definition(&["B", "A"]);
    let p = grade(&def, &[images], &dir.path().join("out"));
    let s = &p.session;
    assert_eq!(s.booklets.len(), 6);
    for b in &s.booklets {
        let printed = char::from(b'A' + (truth[&b.serial].form - 1) as u8).to_string();
        let f = b.form.expect("form from the verified page code");
        assert_eq!(s.definition.forms[f], printed, "booklet {}", b.serial);
    }
}

/// §7.4: a second copy of a sheet (same verified serial and page, other bytes) is a rescan.
/// When its marks agree with the first it is COL-003 (INFO): kept and linked, not graded, not
/// queued. When they differ it is COL-004 (ERROR), held out and queued. Either way it never
/// overwrites the graded copy or becomes a second booklet with the same serial.
#[test]
fn a_rescanned_sheet_is_col003_when_marks_agree_and_col004_when_they_differ() {
    let dir = tempfile::tempdir().unwrap();
    let (images, _) = corpus(&dir.path().join("corpus"), 3, 12, 1, false);
    let files = files_of(&images);
    // Re-encode one scan: same pixels (same verified serial and marks), different bytes.
    let extra = dir.path().join("rescan");
    std::fs::create_dir_all(&extra).unwrap();
    let img = image::open(&files[0]).unwrap();
    img.save(extra.join("rescan.png")).unwrap();
    let def = definition(&["A", "B"]);
    let p = grade(
        &def,
        &[images.clone(), extra.clone()],
        &dir.path().join("out"),
    );
    let s = &p.session;
    let mut serials: Vec<u32> = s.booklets.iter().map(|b| b.serial).collect();
    serials.sort_unstable();
    serials.dedup();
    assert_eq!(serials.len(), s.booklets.len());
    assert_eq!(s.booklets.len(), 3);
    let rescans: Vec<_> = s
        .pages
        .iter()
        .filter(|pg| pg.refusal.as_ref().is_some_and(|e| e.code == "COL-003"))
        .collect();
    assert_eq!(rescans.len(), 1);
    assert_eq!(rescans[0].status, PageStatus::Duplicate);
    assert_eq!(rescans[0].booklet, None);
    assert!(p.queue(None).iter().all(|i| !i.code.starts_with("COL")));
    assert!(
        s.pages
            .iter()
            .all(|pg| pg.status != PageStatus::Unattributed)
    );

    // The same serial with other marks (a different sheet printed with that serial).
    let serial = s.booklets[0].serial;
    let form = s.booklets[0].form.unwrap() as u16 + 1;
    let other = dir.path().join("other");
    printed(&other.join("same-serial-other-marks.png"), form, serial);
    let p = grade(&def, &[images, other], &dir.path().join("out2"));
    let s = &p.session;
    assert_eq!(s.booklets.len(), 3);
    assert!(
        p.queue(None)
            .iter()
            .any(|i| i.code == "COL-004" && i.sub_reason.as_deref() == Some("marks_differ")),
        "COL-004 queued"
    );
    assert!(s.release_blocked().is_some());
    let held = s
        .pages
        .iter()
        .filter(|pg| pg.status == PageStatus::Unattributed)
        .count();
    assert_eq!(held, 1);
}

/// Scans the sheet printed for version `form` (1 = A) with number `serial`, filled in.
fn printed(path: &Path, form: u16, serial: u32) {
    let t = Template::build(spec(1)).unwrap();
    let key = ExamKey::from_bytes(KEY);
    let sim = omr_sim::Simulator::new(&t, &key, 200);
    let mut rng = <rand_chacha::ChaCha8Rng as rand::SeedableRng>::seed_from_u64(7);
    let answers: Vec<omr_model::Response> = (0..QUESTIONS)
        .map(|q| omr_model::Response::Single((q % u16::from(OPTIONS)) as u8))
        .collect();
    let script = omr_sim::SheetScript::from_responses(
        &t,
        form,
        serial,
        Some(roster_ids()[0].clone()),
        &answers,
        &omr_sim::MarkRates::clean(),
        &mut rng,
    );
    let page = sim
        .simulate(&script, omr_sim::Profile::Standard, &mut rng)
        .unwrap()
        .remove(0);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    page.image.save(path).unwrap();
}

/// Older builds printed the sheets of two versions with the same numbers. Two such sheets are two
/// students' and never copies of one sheet, also when every mark agrees: the one held out says so
/// and what to do, which is not to acknowledge it. Without a number they are two sheets as well.
#[test]
fn sheets_of_two_versions_with_one_number_are_never_copies_of_one_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    printed(&scans.join("a.png"), 1, 3);
    printed(&scans.join("b.png"), 2, 3);
    let p = grade(&definition(&["A", "B"]), &[scans], &dir.path().join("out"));
    assert_eq!(p.session.booklets.len(), 1);
    let queue = p.queue(None);
    let held = queue.iter().find(|i| i.code == "COL-004").expect("asked");
    for said in [
        "sheet 3 of version A",
        "sheet 3 of version B",
        "grade the scans again, those of each version as an exam of its own",
    ] {
        assert!(held.detail.contains(said), "{}", held.detail);
    }
    assert!(!held.detail.contains("cknowledge"), "{}", held.detail);
    let reason = held.sub_reason.as_deref();
    assert_eq!(
        (reason, &held.suggestion),
        (Some("tracker_collision"), &None)
    );
    let scans = dir.path().join("no-number");
    printed(&scans.join("a.png"), 1, 0);
    printed(&scans.join("b.png"), 2, 0);
    let p = grade(&definition(&["A", "B"]), &[scans], &dir.path().join("out2"));
    assert_eq!(p.session.booklets.len(), 2);
}

#[test]
fn a_sheet_of_another_template_revision_is_queued_not_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (images, _) = corpus(&dir.path().join("corpus"), 2, 13, 1, false);
    let (old, _) = corpus(&dir.path().join("old"), 1, 14, 2, false);
    let def = definition(&["A", "B"]);
    let p = grade(&def, &[images, old], &dir.path().join("out"));
    let s = &p.session;
    assert_eq!(s.pages.len(), 3);
    for (pi, pg) in s.pages.iter().enumerate() {
        if pg.status == PageStatus::Read {
            continue;
        }
        assert!(
            p.session
                .review
                .items
                .iter()
                .any(|i| i.page == Some(pi) && i.severity >= omr_model::Severity::Error),
            "page {pi} ({:?}) has no blocking review item",
            pg.status
        );
    }
    assert!(s.release_blocked().is_some());
}

#[test]
fn a_blank_booklet_is_never_scored_zero_before_review() {
    let dir = tempfile::tempdir().unwrap();
    let (images, _) = corpus(&dir.path().join("corpus"), 2, 15, 1, true);
    let def = definition(&["A", "B"]);
    let mut p = grade(&def, &[images], &dir.path().join("out"));
    let blank: Vec<u64> = p
        .queue(None)
        .iter()
        .filter(|i| i.code == "MRK-015")
        .map(|i| i.id)
        .collect();
    assert!(!blank.is_empty(), "MRK-015 queued");
    let status = |p: &ExamProject, bi: usize| {
        let sc = p.scoring.as_ref().unwrap();
        let row = sc.row_of[bi].unwrap();
        sc.run.as_ref().unwrap().students[row].status
    };
    let bi = p.session.review.item(blank[0]).unwrap().booklet.unwrap();
    assert_eq!(
        status(&p, bi),
        omr_scoring::AssessmentStatus::Provisional,
        "an open MRK-015 holds the booklet's score"
    );
    // what acknowledging it does, as Review says it before the click
    let notice = p.review_item_vm(blank[0]).unwrap().notice.unwrap();
    assert_eq!(notice.consequence, "The booklet is scored as marked");
    p.apply(
        blank[0],
        Action::Resolve {
            decision: Decision::Acknowledge,
            accepted_suggestion: true,
            note: String::new(),
        },
    )
    .unwrap();
    assert_eq!(status(&p, bi), omr_scoring::AssessmentStatus::Scored);
    p.undo().unwrap();
    assert_eq!(status(&p, bi), omr_scoring::AssessmentStatus::Provisional);
}

/// A booklet blank on both its pages is one notice: acknowledged, the exam opens again with nothing
/// to take back, the decision can be undone, and scans can be added. It was a notice a page, on the
/// same stored rows: opening the exam reopened them, undo was refused for good, and so were later
/// scans.
#[test]
fn a_booklet_blank_on_both_pages_is_one_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (def, files) = two_blank_sheets(dir.path());
    let (first, late) = files.split_at(2);
    let out = dir.path().join("out");
    let mut p = grade(&def, first, &out);
    assert_eq!(p.session.booklets[0].pages.len(), 2);
    let blank = p.session.booklets[0].booklet_id.clone();
    // The notices of the first sheet, and of the sheets added later.
    let notices = |p: &ExamProject| -> [Vec<(u64, ItemState)>; 2] {
        let of = |first: bool| {
            let items = p.session.review.items.iter();
            items
                .filter(|i| i.code == "MRK-015")
                .filter(|i| (p.session.booklets[i.booklet.unwrap()].booklet_id == blank) == first)
                .map(|i| (i.id, i.state))
                .collect()
        };
        [of(true), of(false)]
    };
    let [(id, ItemState::Open)] = notices(&p)[0][..] else {
        panic!("one notice, not {:?}", notices(&p));
    };
    acknowledge(&mut p, id);
    p.close().unwrap();
    let mut p = ExamProject::open(&out.join("project.omrproj"), "principal:test").unwrap();
    let log = p.store().unwrap().events().unwrap();
    assert!(
        log.iter().all(|e| e.event_type != REALIGNED_EVENT),
        "nothing to take back"
    );
    p.undo().unwrap();
    acknowledge(&mut p, id);
    p.add_scans(late, &common::options(&out, 2), &|_| {})
        .unwrap();
    let states = notices(&p).map(|n| n.into_iter().map(|(_, s)| s).collect::<Vec<_>>());
    assert_eq!(states, [[ItemState::Resolved], [ItemState::Open]]);
}

/// An exam of 150 questions on two pages, without a key, and the four scans of two blank sheets.
fn two_blank_sheets(dir: &Path) -> (ExamDefinition, Vec<PathBuf>) {
    let mut two_pages = spec(1);
    two_pages.questions = 150;
    let (images, _) = corpus_of(two_pages.clone(), &dir.join("corpus"), 2, 21, true);
    let mut def = definition(&["A", "B"]);
    def.questions = two_pages.questions;
    def.template = TemplateChoice::Generated(Box::new(two_pages));
    def.key = KeySource::None;
    def.exam_id = def.derived_exam_id();
    (def, files_of(&images))
}

fn acknowledge(p: &mut ExamProject, id: u64) {
    let action = Action::Resolve {
        decision: Decision::Acknowledge,
        accepted_suggestion: true,
        note: String::new(),
    };
    p.apply(id, action).unwrap();
}

/// Accepting that one page of a sheet is blank says nothing about its other page. Regression: when
/// that page came later and was blank too, the student got 0 and nobody was asked.
#[test]
fn a_page_that_comes_later_blank_is_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let (def, files) = two_blank_sheets(dir.path());
    let out = dir.path().join("out");
    let notice = |p: &ExamProject| {
        let [b] = &p.session.booklets[..] else {
            panic!("one sheet");
        };
        let mut items = p.session.review.items.iter();
        let i = items.find(|i| i.code == "MRK-015").unwrap();
        (i.id, i.state, b.hold.is_some())
    };
    let mut p = grade(&def, &files[..1], &out);
    let id = notice(&p).0;
    acknowledge(&mut p, id);
    // The same pages again are no new question; the other page is.
    for (scans, want) in [
        (&files[..1], (ItemState::Resolved, false)),
        (&files[1..2], (ItemState::Open, true)),
    ] {
        p.add_scans(scans, &common::options(&out, 2), &|_| {})
            .unwrap();
        let (_, state, held) = notice(&p);
        assert_eq!((state, held), want);
    }
}

/// §8.9 CAP-002: a page scanned at too low a resolution gives the scanner settings that read
/// well, where it is refused (below 100 dpi, held in Review) and where it is read with a warning
/// (up to 150 dpi).
#[test]
fn a_page_scanned_at_too_low_a_resolution_gives_the_scanner_settings() {
    const SETTINGS: &str = "200 to 300 dpi in greyscale, or 600 dpi in black and white";
    let dir = tempfile::tempdir().unwrap();
    let (images, _) = corpus(&dir.path().join("corpus"), 2, 18, 1, false);
    let files = files_of(&images);
    // The corpus is drawn at 200 dpi: its two sheets again, at 75 dpi and at 125 dpi.
    let low = dir.path().join("low");
    for (file, num, name) in [
        (&files[0], 3, "sheet-75dpi.png"),
        (&files[1], 5, "sheet-125dpi.png"),
    ] {
        let img = image::open(file).unwrap().into_luma8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let gray = omr_imaging::GrayImage::from_raw(w, h, img.into_raw()).unwrap();
        common::write(&low, name, &common::png(&common::rescale(&gray, num, 8)));
    }
    let p = grade(&definition(&["A", "B"]), &[low], &dir.path().join("out"));
    let s = &p.session;
    let page = |name: &str| {
        s.pages
            .iter()
            .find(|pg| s.sources[pg.source].name == name)
            .unwrap_or_else(|| panic!("no page from {name}"))
    };
    // Below 100 dpi the page is not graded: Review holds it and says how to scan it again.
    assert_eq!(page("sheet-75dpi.png").status, PageStatus::Refused);
    let held: Vec<_> = p
        .queue(None)
        .into_iter()
        .filter(|i| i.code == "CAP-002")
        .collect();
    assert_eq!(held.len(), 1);
    let shown = &held[0].detail;
    assert!(shown.starts_with("sheet-75dpi.png page 1: "), "{shown}");
    assert!(
        shown.ends_with(&format!("; rescan it at {SETTINGS}")),
        "{shown}"
    );
    assert!(!shown.contains("200–300"), "{shown}");
    // Up to 150 dpi the page is read, with a warning that gives the same settings.
    let warned = page("sheet-125dpi.png")
        .read
        .as_ref()
        .and_then(|r| r.exceptions.iter().find(|e| e.code == "CAP-002"))
        .expect("a CAP-002 warning");
    assert_eq!(warned.severity, omr_model::Severity::Warn);
    assert!(
        warned.detail.ends_with(&format!("; scan at {SETTINGS}")),
        "{}",
        warned.detail
    );
    assert!(!warned.detail.contains("200–300"), "{}", warned.detail);
}

#[test]
fn review_state_and_key_editing_invariants() {
    let dir = tempfile::tempdir().unwrap();
    let (images, _) = corpus(&dir.path().join("corpus"), 4, 16, 1, false);
    // Identical keys on both forms: shared master items.
    let mut def = definition(&["A", "B"]);
    def.key = KeySource::Provided {
        forms: ["A", "B"]
            .iter()
            .map(|f| FormKey {
                form: (*f).into(),
                answers: key_letters(0),
            })
            .collect(),
    };
    def.validate().unwrap();
    let mut p = grade(&def, &[images], &dir.path().join("out"));
    assert!(p.session.key.as_ref().unwrap().shared_items);
    // Key edits use 1-based question numbers (like the mapping and the shell) and keep every
    // form's copy of a shared key in step.
    p.set_key(1, 1, "D").unwrap();
    let k = p.session.key.as_ref().unwrap();
    assert_eq!(k.forms[0][0], omr_app::model::KeyCell::Options(vec![3]));
    assert_eq!(k.forms[1][0], omr_app::model::KeyCell::Options(vec![3]));
    assert!(p.set_key(0, 0, "A").is_err());
    assert!(p.set_key(0, u32::from(QUESTIONS) + 1, "A").is_err());
    // A resolved item stays resolved: defer and rescan are refused (only undo re-opens it).
    // Blank booklets always leave an MRK-015 notice to resolve.
    let (blank, _) = corpus(&dir.path().join("blank"), 1, 17, 1, true);
    let mut p = grade(&def, &[blank], &dir.path().join("out-blank"));
    let first = p
        .queue(None)
        .first()
        .map(|i| (i.id, i.kind))
        .expect("an MRK-015 notice");
    assert_eq!(first.1, ItemKind::Notice);
    p.apply(
        first.0,
        Action::Resolve {
            decision: Decision::Acknowledge,
            accepted_suggestion: false,
            note: String::new(),
        },
    )
    .unwrap();
    assert!(p.apply(first.0, Action::Defer).is_err());
    assert!(p.apply(first.0, Action::AddToRescan).is_err());
    assert!(!p.session.review.item(first.0).unwrap().is_open());
    assert_eq!(p.undo().unwrap(), Some(first.0));
    assert!(p.session.review.item(first.0).unwrap().is_open());
    p.apply(first.0, Action::Defer).unwrap();
}
