//! Key sheets on the university's own generated sheets (§10.1, C7): sheets rendered and
//! "scanned" by `omr-sim` (synthetic marks, a synthetic key), a 9-digit student-number grid
//! read under the DIGITS9 scheme. A key sheet named as such is read by the same key-blind
//! recognizer, holds the run, and once confirmed scores the exam exactly as the key file
//! does; the in-stack rule is refused under a scheme that accepts the marker (all 0 is a valid
//! DIGITS9 number), so an unnamed key sheet is graded as a student, and adding it afterwards
//! with `ExamProject::add_key_sheets` is the audited way: its original is stored, the run held,
//! and the confirmation publishes a key version whose source is the key sheet. A key sheet added
//! while this computer cannot keep the exam's checkpoint is saved whole, and the exam opens again
//! with it. Key sheets added while the key read from the exam's key sheets waits for its
//! confirmation are refused before anything is recorded; key sheets whose run the exam's record
//! holds as saved stay in the exam, whatever fails after. The key sheets of two versions are told
//! apart by the version printed on them, whatever number they have. Once a key file has replaced
//! the key sheets, only a scan of one of them stays out of grading.

mod common;

use omr_app::keysheet::read_key_sheets;
use omr_app::model::PageStatus;
use omr_app::{
    AppError, ExamDefinition, ExamProject, FormKey, GradeOptions, IdSchemeChoice, KeySource,
    TemplateChoice,
};
use omr_forms::{ExamKey, Template, TemplateSpec};
use omr_model::{CancelMode, ExamId, Response};
use omr_scoring::AssessmentStatus;
use std::path::{Path, PathBuf};

const QUESTIONS: u16 = 12;
const OPTIONS: u8 = 4;
const SECRET: [u8; 32] = [0x6b; 32];

fn spec(questions: u16) -> TemplateSpec {
    let mut s = TemplateSpec::standard(
        ExamId(uuid::Uuid::from_u128(
            0x0190_4b45_5953_7ee0_8f00_0000_0000_0c07,
        )),
        questions,
        OPTIONS,
        CancelMode::EraseOnly,
    );
    s.forms = 1;
    s.title = "Own-form key sheet".into();
    s
}

/// The synthetic key (0-based options).
fn key() -> Vec<u8> {
    (0..QUESTIONS)
        .map(|q| ((q * 3 + 1) % u16::from(OPTIONS)) as u8)
        .collect()
}

/// What student `k` marks: the key on the questions below `k + 4`, a distractor after.
fn answers(k: u16) -> Vec<u8> {
    key()
        .into_iter()
        .enumerate()
        .map(|(q, a)| {
            if (q as u16) < k + 4 {
                a
            } else {
                (a + 1) % OPTIONS
            }
        })
        .collect()
}

fn student_id(k: u16) -> String {
    format!("4212{:05}", 100 + k * 13)
}

/// One rendered sheet (serial `serial`, number `id`, `marks`) written to `dir/name`.
fn sheet(dir: &Path, name: &str, serial: u32, id: &str, marks: &[u8], seed: u64) -> PathBuf {
    pages(dir, name, serial, id, marks, seed).remove(0)
}

/// Every page of such a sheet, the first written to `dir/name`.
fn pages(dir: &Path, name: &str, serial: u32, id: &str, marks: &[u8], seed: u64) -> Vec<PathBuf> {
    let t = Template::build(spec(marks.len() as u16)).unwrap();
    let secret = ExamKey::from_bytes(SECRET);
    let sim = omr_sim::Simulator::new(&t, &secret, 200);
    let mut rng = <rand_chacha::ChaCha8Rng as rand::SeedableRng>::seed_from_u64(seed);
    let responses: Vec<Response> = marks.iter().map(|&o| Response::Single(o)).collect();
    let script = omr_sim::SheetScript::from_responses(
        &t,
        1,
        serial,
        Some(id.to_string()),
        &responses,
        &omr_sim::MarkRates::clean(),
        &mut rng,
    );
    let rendered = sim
        .simulate(&script, omr_sim::Profile::Standard, &mut rng)
        .unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let save = |(i, page): (usize, omr_sim::SimPage)| {
        let f = dir.join(match i {
            0 => name.to_string(),
            _ => format!("{}-{name}", i + 1),
        });
        page.image.save(&f).unwrap();
        f
    };
    rendered.into_iter().enumerate().map(save).collect()
}

fn definition(key: KeySource) -> ExamDefinition {
    definition_of(QUESTIONS, key)
}

fn definition_of(questions: u16, key: KeySource) -> ExamDefinition {
    let mut d = ExamDefinition::new(
        "Own-form quiz",
        TemplateChoice::Generated(Box::new(spec(questions))),
        questions,
        OPTIONS,
        vec!["A".into()],
        CancelMode::EraseOnly,
    );
    d.page_code_key_hex = Some(hex::encode(SECRET));
    d.key = key;
    d.id_scheme = IdSchemeChoice::Digits(9);
    d.exam_id = d.derived_exam_id();
    d.validate().unwrap();
    d
}

fn key_file() -> KeySource {
    KeySource::Provided {
        forms: vec![FormKey {
            form: "A".into(),
            answers: key()
                .into_iter()
                .map(|o| char::from(b'A' + o).to_string())
                .collect(),
        }],
    }
}

fn options(out: &Path) -> GradeOptions {
    common::private_key_dir();
    GradeOptions {
        threads: 2,
        project_dir: Some(out.join("project.omrproj")),
        snapshot_utc: Some("2026-10-17T09:00:00Z".into()),
        operator: "principal:test".into(),
        max_pages: None,
        cancel: Default::default(),
    }
}

/// (student number, raw score) of every scored booklet, sorted.
fn raw_scores(p: &ExamProject) -> Vec<(String, String)> {
    let sc = p.scoring.as_ref().unwrap();
    let run = sc.run.as_ref().unwrap();
    let mut v: Vec<(String, String)> = p
        .session
        .booklets
        .iter()
        .enumerate()
        .filter_map(|(bi, b)| {
            let r = sc.row_of.get(bi).copied().flatten()?;
            let s = &run.students[r];
            assert_eq!(s.status, AssessmentStatus::Scored, "{}", b.label());
            Some((b.identity.student.clone()?, s.raw.to_string()))
        })
        .collect();
    v.sort();
    v
}

/// The pages that are of a key sheet, not of a student's.
fn key_pages(p: &ExamProject) -> usize {
    let pages = p.session.pages.iter();
    pages.filter(|p| p.status == PageStatus::KeySheet).count()
}

struct Stack {
    students: Vec<PathBuf>,
    key_sheet: PathBuf,
}

fn stack(dir: &Path) -> Stack {
    let students = (0..4u16)
        .map(|k| {
            sheet(
                &dir.join("scans"),
                &format!("s{k}.png"),
                10 + u32::from(k),
                &student_id(k),
                &answers(k),
                40 + u64::from(k),
            )
        })
        .collect();
    let key_sheet = sheet(&dir.join("keys"), "key-A.png", 99, "000000000", &key(), 7);
    Stack {
        students,
        key_sheet,
    }
}

#[test]
fn own_form_key_sheet_named_holds_then_scores_like_the_key_file() {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    // The key file: the reference scores.
    let by_file = ExamProject::grade(
        &definition(key_file()),
        &s.students,
        &options(&tmp.path().join("file")),
        &|_| {},
    )
    .unwrap();
    let want = raw_scores(&by_file);
    assert_eq!(want.len(), 4);
    for (k, (id, raw)) in want.iter().enumerate() {
        assert_eq!(*id, student_id(k as u16));
        assert_eq!(*raw, (k + 4).to_string(), "hand count");
    }
    by_file.close().unwrap();
    // The key sheet named: read, held, never graded as a student.
    let mut p = ExamProject::grade_with_key_sheets(
        &definition(KeySource::None),
        &s.students,
        std::slice::from_ref(&s.key_sheet),
        &options(&tmp.path().join("sheet")),
        &|_| {},
    )
    .unwrap();
    let ks = &p.session.key_sheets;
    assert_eq!(ks.sheets.len(), 1);
    assert!(
        ks.sheets[0].declared && ks.sheets[0].usable(),
        "{:?}",
        ks.sheets[0]
    );
    assert!(p.session.key_unconfirmed());
    assert_eq!(p.session.booklets.len(), 4);
    assert!(
        p.scoring.is_none(),
        "nothing scored before the confirmation"
    );
    let sum = p.key_sheet_summary(false).unwrap();
    assert_eq!(sum.versions[0].open, 0, "every row one confident mark");
    let r = p.confirm_key_sheets(None, Vec::new(), None).unwrap();
    assert!(!r.held);
    assert_eq!(raw_scores(&p), want, "the key sheet scores as the key file");
    p.close().unwrap();
}

/// Older builds printed the sheets of two versions with the same numbers, so both key sheets can be
/// sheet 1. The pages of each are read together, from one file or from a file a page. When a page
/// was scanned twice, only an answer that differs waits for a decision. Regression: the second
/// version's pages went to the first's key sheet.
#[test]
fn key_sheets_of_two_versions_with_one_number_are_read_apart() {
    let mut spec = spec(QUESTIONS);
    (spec.questions, spec.forms) = (150, 2);
    let t = Template::build(spec.clone()).unwrap();
    let key = |v: u16| (0..150).map(move |q| ((q * 3 + v) % u16::from(OPTIONS)) as u8);
    let scan = |v: u16, fifth: u8, seed: u64| {
        let mut rng = <rand_chacha::ChaCha8Rng as rand::SeedableRng>::seed_from_u64(seed);
        let mut marks: Vec<_> = key(v).map(Response::Single).collect();
        marks[4] = Response::Single(fifth);
        let clean = omr_sim::MarkRates::clean();
        let id = Some("000000000".into());
        let script =
            omr_sim::SheetScript::from_responses(&t, v + 1, 1, id, &marks, &clean, &mut rng);
        let pages = omr_sim::Simulator::new(&t, &ExamKey::from_bytes(SECRET), 200)
            .simulate(&script, omr_sim::Profile::Standard, &mut rng)
            .unwrap();
        let gray = |p: &omr_sim::SimPage| {
            let (w, h) = (p.image.width() as usize, p.image.height() as usize);
            omr_imaging::GrayImage::from_raw(w, h, p.image.as_raw().clone()).unwrap()
        };
        pages.iter().map(gray).collect::<Vec<_>>()
    };
    let (a, b, again) = (scan(0, 0, 1), scan(1, 1, 2), scan(0, 2, 3));
    let pages = [&a[0], &a[1], &b[0], &b[1], &again[0]];
    let mut def = ExamDefinition::new(
        "Two versions",
        TemplateChoice::Generated(Box::new(spec)),
        150,
        OPTIONS,
        vec!["A".into(), "B".into()],
        CancelMode::EraseOnly,
    );
    def.page_code_key_hex = Some(hex::encode(SECRET));
    let tmp = tempfile::tempdir().unwrap();
    let images = pages.map(|p| common::PdfImage::jpeg(p, 200.0));
    let one = common::write(tmp.path(), "keys.pdf", &common::pdf(&images));
    let each = pages.iter().enumerate().map(|(i, p)| {
        let name = format!("{i}.png");
        common::write(&tmp.path().join("each"), &name, &common::png(p))
    });
    for files in [vec![one], each.collect()] {
        let read = read_key_sheets(&def, &files, 2).unwrap();
        let sum = read.key_sheet_summary(false).unwrap();
        assert_eq!((sum.versions.len(), sum.unusable.len()), (2, 0));
        for (v, version) in sum.versions.iter().enumerate() {
            let answers: Vec<_> = version.rows.iter().map(|r| r.answer.clone()).collect();
            let mut want: Vec<_> = key(v as u16)
                .map(|o| char::from(b'A' + o).to_string())
                .collect();
            let open = usize::from(v == 0);
            if open == 1 {
                want[4].clear();
            }
            assert_eq!((version.open, answers), (open, want), "{files:?}");
        }
    }
}

#[test]
fn the_in_stack_rule_is_refused_under_digits_and_add_key_sheets_is_the_audited_way() {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let mut all = s.students.clone();
    all.push(s.key_sheet.clone());
    let out = tmp.path().join("exam");
    let mut p =
        ExamProject::grade(&definition(KeySource::None), &all, &options(&out), &|_| {}).unwrap();
    // All 0 is a valid DIGITS9 number: the marker is not used in the stack (said so), and
    // the unnamed key sheet is graded as a student.
    let ks = &p.session.key_sheets;
    assert!(ks.sheets.is_empty());
    assert!(
        ks.notes.iter().any(|n| n.contains("not used in the stack")),
        "{:?}",
        ks.notes
    );
    assert_eq!(p.session.booklets.len(), 5);
    // Added afterwards as a key sheet (the desktop's "Read key from answer sheet…"): its
    // original is the stored one, the page is now a key sheet, the run is held.
    let r = p
        .add_key_sheets(std::slice::from_ref(&s.key_sheet), &options(&out), &|_| {})
        .unwrap();
    assert_eq!(r.duplicates, 1, "the file was already stored");
    assert_eq!(p.session.booklets.len(), 4, "no longer graded as a student");
    let ks = &p.session.key_sheets;
    assert_eq!(ks.sheets.len(), 1);
    assert!(ks.sheets[0].declared);
    assert_eq!(
        p.session
            .pages
            .iter()
            .filter(|pg| pg.status == PageStatus::KeySheet)
            .count(),
        1
    );
    assert!(p.session.key_unconfirmed());
    assert!(
        p.session
            .release_blocked()
            .unwrap()
            .contains("not confirmed")
    );
    let r = p.confirm_key_sheets(None, Vec::new(), None).unwrap();
    let v = r.key_version.expect("published");
    assert!(!r.held);
    // The published key version names the key sheet as its source, with the scan's SHA-384.
    let sha = omr_store::jcs::sha384_hex(&std::fs::read(&s.key_sheet).unwrap());
    let ev: Vec<_> = p
        .store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .filter(|e| e.event_type == "KeyVersionPublished" && e.payload["source"] == "key_sheet")
        .collect();
    assert_eq!(ev.len(), 1, "key version {v}");
    assert!(
        ev[0].payload["scans"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["sha384"] == sha.as_str()),
        "{}",
        ev[0].payload
    );
    let want: Vec<(String, String)> = (0..4u16)
        .map(|k| (student_id(k), (k + 4).to_string()))
        .collect();
    assert_eq!(raw_scores(&p), want);
    p.close().unwrap();
}

/// A key sheet added while this computer cannot keep the exam's checkpoint outside the exam
/// folder: the run is saved whole before the checkpoint is kept, and the failure says so. Closed
/// as the window closes it and opened again, the exam holds the key sheet, its run held for the
/// confirmation, and shows what its store holds; confirmed, the key scores the students.
#[test]
fn key_sheets_added_when_the_checkpoint_cannot_be_kept_are_saved_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let out = tmp.path().join("exam");
    let pkg = out.join("project.omrproj");
    ExamProject::grade(
        &definition(KeySource::None),
        &s.students,
        &options(&out),
        &|_| {},
    )
    .unwrap()
    .close()
    .unwrap();
    let mut p = ExamProject::open(&pkg, "principal:test").unwrap();
    let blocked = common::block_checkpoint(&pkg);
    let e = p
        .add_key_sheets(std::slice::from_ref(&s.key_sheet), &options(&out), &|_| {})
        .unwrap_err();
    let _ = p.close();
    drop(blocked);
    let mut p = ExamProject::open(&pkg, "principal:test").unwrap();
    common::assert_as_stored(&p);
    let sha = omr_store::jcs::sha384_hex(&std::fs::read(&s.key_sheet).unwrap());
    assert_eq!(p.session.definition.key_sheets.declared, [sha]);
    let ks = &p.session.key_sheets;
    assert!(
        ks.sheets.len() == 1 && ks.sheets[0].declared,
        "{:?}",
        ks.sheets
    );
    assert!(p.session.key_unconfirmed());
    assert!(
        e.to_string().starts_with(
            "project store: the key sheets were added and saved, but this computer's copy of the \
             exam's checkpoint was not kept: cannot keep the checkpoint in "
        ),
        "{e}"
    );
    let r = p.confirm_key_sheets(None, Vec::new(), None).unwrap();
    assert!(!r.held);
    let want: Vec<(String, String)> = (0..4u16)
        .map(|k| (student_id(k), (k + 4).to_string()))
        .collect();
    assert_eq!(raw_scores(&p), want);
    p.close().unwrap();
}

/// The key sheet scanned again and added while the key read from it waits for its confirmation:
/// refused, as scans are, before anything is recorded. The exam's audit log and the exam stay as
/// they were, and it opens again as it was saved, its key still waiting.
#[test]
fn key_sheets_added_while_the_key_waits_for_its_confirmation_change_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let out = tmp.path().join("exam");
    let mut p = ExamProject::grade_with_key_sheets(
        &definition(KeySource::None),
        &s.students,
        std::slice::from_ref(&s.key_sheet),
        &options(&out),
        &|_| {},
    )
    .unwrap();
    assert!(p.session.key_unconfirmed());
    let again = sheet(
        &tmp.path().join("keys"),
        "key-A-again.png",
        98,
        "000000000",
        &key(),
        8,
    );
    let head = p.store().unwrap().head();
    let session = serde_json::to_value(&p.session).unwrap();
    let e = p
        .add_key_sheets(std::slice::from_ref(&again), &options(&out), &|_| {})
        .unwrap_err();
    assert!(
        matches!(&e, AppError::Review(m)
            if m.starts_with("the key read from the key sheets is not confirmed")),
        "{e}"
    );
    let events = p.store().unwrap().events().unwrap();
    assert!(
        !events.iter().any(|e| e.event_type == "KeySheetsAdded"),
        "an event for key sheets that were not added"
    );
    assert_eq!(p.store().unwrap().head(), head, "nothing recorded");
    assert_eq!(serde_json::to_value(&p.session).unwrap(), session);
    p.close().unwrap();
    let p = ExamProject::open(&out.join("project.omrproj"), "principal:test").unwrap();
    common::assert_as_stored(&p);
    let sha = omr_store::jcs::sha384_hex(&std::fs::read(&s.key_sheet).unwrap());
    assert_eq!(p.session.definition.key_sheets.declared, [sha]);
    assert!(p.session.key_unconfirmed());
    p.close().unwrap();
}

/// Key sheets added whose save stops. Before the audit log holds the saved state (a folder stands
/// where it writes the exam's header first) nothing of their run is kept: no key sheet is declared
/// or recorded, and the same file is added once the folder is gone. After it (one stands where it
/// puts that header) the run is saved, and closing the exam as the window does, once the folder is
/// gone, puts the header there. Either way the exam opens again with them, its key waiting, and
/// confirmed, the key scores the students. A run stopped before its save (cancelled) leaves the
/// declared key sheets as they were, and no record of any added.
#[test]
fn key_sheets_are_added_whole_or_not_at_all_when_their_save_stops() {
    for (in_the_way, recorded) in [("session.json", true), ("session.json.tmp", false)] {
        key_sheets_whose_save_stops(in_the_way, recorded);
    }
}

fn key_sheets_whose_save_stops(in_the_way: &str, recorded: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let out = tmp.path().join("exam");
    let pkg = out.join("project.omrproj");
    ExamProject::grade(
        &definition(KeySource::None),
        &s.students,
        &options(&out),
        &|_| {},
    )
    .unwrap()
    .close()
    .unwrap();
    let mut p = ExamProject::open(&pkg, "principal:test").unwrap();
    let saved_at = |p: &ExamProject| {
        p.store()
            .unwrap()
            .snapshot_binding()
            .unwrap()
            .expect("a saved snapshot")
            .seq
    };
    let cancelled = options(&out);
    assert!(cancelled.cancel.cancel());
    assert!(matches!(
        p.add_key_sheets(std::slice::from_ref(&s.key_sheet), &cancelled, &|_| {}),
        Err(AppError::Cancelled)
    ));
    assert!(p.session.definition.key_sheets.declared.is_empty());
    let added = |p: &ExamProject| {
        let events = p.store().unwrap().events().unwrap();
        events
            .iter()
            .filter(|e| e.event_type == "KeySheetsAdded")
            .count()
    };
    assert_eq!(added(&p), 0, "key sheets that were not added are recorded");
    let before = saved_at(&p);
    let header = pkg.join("cache").join(in_the_way);
    let _ = std::fs::remove_file(&header);
    std::fs::create_dir(&header).unwrap();
    std::fs::write(header.join("in-the-way"), b"x").unwrap();
    let e = p
        .add_key_sheets(std::slice::from_ref(&s.key_sheet), &options(&out), &|_| {})
        .unwrap_err();
    assert!(e.to_string().contains("session.json"), "{e}");
    assert_eq!(saved_at(&p) > before, recorded, "{in_the_way}");
    assert_eq!(added(&p), usize::from(recorded), "{in_the_way}");
    std::fs::remove_dir_all(&header).unwrap();
    if !recorded {
        assert!(p.session.definition.key_sheets.declared.is_empty());
        common::assert_as_stored(&p);
        p.add_key_sheets(std::slice::from_ref(&s.key_sheet), &options(&out), &|_| {})
            .unwrap();
    }
    let sha = omr_store::jcs::sha384_hex(&std::fs::read(&s.key_sheet).unwrap());
    assert_eq!(
        p.session.definition.key_sheets.declared,
        std::slice::from_ref(&sha)
    );
    p.close().unwrap();
    let mut p = ExamProject::open(&pkg, "principal:test").unwrap();
    common::assert_as_stored(&p);
    assert_eq!(p.session.definition.key_sheets.declared, [sha]);
    assert!(p.session.key_unconfirmed());
    let r = p.confirm_key_sheets(None, Vec::new(), None).unwrap();
    assert!(!r.held);
    let want: Vec<(String, String)> = (0..4u16)
        .map(|k| (student_id(k), (k + 4).to_string()))
        .collect();
    assert_eq!(raw_scores(&p), want);
    p.close().unwrap();
}

/// Key sheets added to an exam graded with a key file wait for their confirmation, and a key file
/// given instead replaces them, as the refusal of more scans says to do: its key takes the number
/// after the published one, and the exam opens again with it. It took the published key's own
/// number, was refused for that, and left an exam that nothing could score again. Key sheets
/// given after it are refused and nothing is recorded: they were added and never used.
#[test]
fn a_key_file_replaces_the_key_sheets_that_wait_in_an_exam_with_a_published_key() {
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let out = tmp.path().join("exam");
    let by_file = definition(key_file());
    let mut p = ExamProject::grade(&by_file, &s.students, &options(&out), &|_| {}).unwrap();
    let want = raw_scores(&p);
    let add = |p: &mut ExamProject| {
        p.add_key_sheets(std::slice::from_ref(&s.key_sheet), &options(&out), &|_| {})
    };
    add(&mut p).unwrap();
    assert!(p.session.key_unconfirmed());
    let KeySource::Provided { forms } = key_file() else {
        unreachable!("a key file")
    };
    p.replace_key(forms, None, None).unwrap();
    assert_eq!(p.session.key.as_ref().unwrap().version, 2);
    assert_eq!(raw_scores(&p), want);
    p.close().unwrap();
    let mut p = ExamProject::open(&out.join("project.omrproj"), "principal:test").unwrap();
    common::assert_as_stored(&p);
    assert_eq!(raw_scores(&p), want);
    let head = p.store().unwrap().head();
    let e = add(&mut p).unwrap_err();
    assert!(
        matches!(&e, AppError::Review(m) if m.starts_with("a key file replaced")),
        "{e}"
    );
    assert_eq!(p.store().unwrap().head(), head, "nothing recorded");
    p.close().unwrap();
}

/// Once a key file has replaced the key sheets, a sheet that comes later with only 0 as its number
/// is a student's, also when it reads just as the key sheet does: another number is printed on it.
/// The key sheet scanned again stays out, also with a mark corrected, whether it was named or in
/// the stack. Photocopies all have one number printed, and number 0 is none: there only a sheet
/// that reads as the key sheet does stays out.
#[test]
fn after_a_key_file_only_the_key_sheet_itself_stays_out() {
    let mut def = definition(KeySource::None);
    def.id_scheme = IdSchemeChoice::Pnu;
    let KeySource::Provided { forms } = key_file() else {
        unreachable!("a key file")
    };
    let mut corrected = key();
    corrected[4] = (corrected[4] + 1) % OPTIONS;
    let (nobody, somebody) = ("000000000", student_id(9));
    let late = [
        (99, nobody, corrected, 2),
        (99, nobody, key(), 3),
        (98, nobody, key(), 3),
        (99, &somebody, answers(1), 3),
        (99, nobody, answers(2), 3),
    ];
    for named in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = stack(tmp.path());
        let mut keys = vec![s.key_sheet];
        if !named {
            s.students.append(&mut keys);
        }
        let o = options(&tmp.path().join("exam"));
        let mut p =
            ExamProject::grade_with_key_sheets(&def, &s.students, &keys, &o, &|_| {}).unwrap();
        assert_eq!(key_pages(&p), 1);
        p.replace_key(forms.clone(), None, None).unwrap();
        for (n, (serial, id, marks, of_key)) in (1..).zip(&late) {
            let dir = tmp.path().join(n.to_string());
            let scan = sheet(&dir, "late.png", *serial, id, marks, 8);
            p.add_scans(&[scan], &o, &|_| {}).unwrap();
            assert_eq!(key_pages(&p), *of_key, "named: {named}, later scan {n}");
        }
        p.close().unwrap();
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut students = stack(tmp.path()).students;
    students.push(sheet(tmp.path(), "key.png", 0, nobody, &key(), 7));
    let o = options(&tmp.path().join("exam"));
    let mut p = ExamProject::grade(&def, &students, &o, &|_| {}).unwrap();
    p.replace_key(forms, None, None).unwrap();
    for (name, marks, of_key) in [("late.png", answers(2), 1), ("again.png", key(), 2)] {
        let scan = sheet(tmp.path(), name, 0, nobody, &marks, 8);
        p.add_scans(&[scan], &o, &|_| {}).unwrap();
        assert_eq!(key_pages(&p), of_key, "number 0, {name}");
    }
}

/// A key sheet's second page has no student number on it. The number printed on the sheet tells
/// whose page it is, so the whole key is read. Regression: it was graded as a student's, and its
/// half of the key was left to type. Photocopies all have one number printed, which tells nothing.
#[test]
fn every_page_of_a_key_sheet_in_the_stack_is_read_as_the_key() {
    let key: Vec<u8> = (0..150u16)
        .map(|q| ((q * 3 + 1) % u16::from(OPTIONS)) as u8)
        .collect();
    let mut marks = key.clone();
    marks[..9].fill(0);
    for (photocopied, pages_read, to_type) in [(false, 2, 0), (true, 1, 75)] {
        let tmp = tempfile::tempdir().unwrap();
        let scan = |name: &str, serial: u32, id: &str, marks: &[u8], seed: u64| {
            let serial = if photocopied { 99 } else { serial };
            pages(&tmp.path().join("scans"), name, serial, id, marks, seed)
        };
        let mut stack = scan("key.png", 99, "000000000", &key, 7);
        assert_eq!(stack.len(), 2);
        for k in 0..2 {
            let name = format!("s{k}.png");
            stack.extend(scan(&name, 10 + k, &student_id(k as u16), &marks, 40));
        }
        let mut def = definition_of(150, KeySource::None);
        def.id_scheme = IdSchemeChoice::Pnu;
        let out = tmp.path().join("exam");
        let mut p = ExamProject::grade(&def, &stack, &options(&out), &|_| {}).unwrap();
        assert_eq!(key_pages(&p), pages_read);
        let summary = p.key_sheet_summary(false).unwrap();
        assert_eq!(summary.versions[0].open, to_type);
        if photocopied {
            continue;
        }
        assert_eq!(p.session.booklets.len(), 2);
        // Scanned again once a key file has replaced it, both its pages stay out.
        let answers = key.iter().map(|&o| char::from(b'A' + o).to_string());
        let form = FormKey {
            form: "A".into(),
            answers: answers.collect(),
        };
        p.replace_key(vec![form], None, None).unwrap();
        let again = scan("again.png", 99, "000000000", &key, 8);
        p.add_scans(&again, &options(&out), &|_| {}).unwrap();
        assert_eq!((key_pages(&p), p.session.booklets.len()), (4, 2));
        p.close().unwrap();
    }
}

/// A key sheet that cannot be read, saved under a student's number (an invented one), is named
/// with the number masked to its last three digits: given as the exam is graded, and added later.
/// On Windows, where a file another program holds open cannot be read.
#[cfg(windows)]
#[test]
fn a_key_sheet_that_cannot_be_read_is_named_without_its_student_number() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let s = stack(tmp.path());
    let keys = tmp.path().join("unreadable");
    std::fs::create_dir(&keys).unwrap();
    let _held = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(keys.join("9301234567.png"))
        .unwrap();
    let def = definition(KeySource::None);
    let (out, other) = (tmp.path().join("exam"), tmp.path().join("other"));
    let given = std::slice::from_ref(&keys);
    let graded =
        ExamProject::grade_with_key_sheets(&def, &s.students, given, &options(&other), &|_| {});
    let mut p = ExamProject::grade(&def, &s.students, &options(&out), &|_| {}).unwrap();
    let added = p.add_key_sheets(given, &options(&out), &|_| {});
    for e in [graded.unwrap_err(), added.unwrap_err()] {
        let text = e.to_string();
        assert!(
            text.contains("•••••••567.png: ") && !text.contains("9301234567"),
            "{text}"
        );
    }
    p.close().unwrap();
}
