//! Instructor actions on a graded IAU exam, proven on synthetic sheets only (the committed
//! blank form with synthetic pencil marks):
//! - C5 answer keys: the real key replaces an inferred one (the SCO-003 `inferred_key` blocker
//!   clears) and a mis-keyed entry is corrected, each an audited new key version with its
//!   reason and a full rescore;
//! - C7 override reasons (§13.4, §14.4): overriding the engine's proposal needs a canonical
//!   reason (and a note for `OTHER`), recorded on the audit events and in the history;
//! - C8 the Blackboard Learn grade-center upload: Username and score only, final results only,
//!   never for an inferred key or a rosterless exam; an upload that fails leaves no folder
//!   behind;
//! - the test summary and the report of an exam whose versions have their own keys name the
//!   version each reliability figure describes;
//! - the exports of a key since replaced do not stay beside the current ones, and every export
//!   names the program that wrote it.

mod common;

use common::*;
use omr_app::exam::read_key_file;
use omr_app::review::{ReviewReason, reasons_for};
use omr_app::store::StoreWriter;
use omr_app::{
    Action, AppError, Decision, ExamDefinition, ExamProject, ItemKind, KeySource, Lane,
    RosterStudent,
};
use omr_forms::legacy::LegacyField;
use omr_scoring::AssessmentStatus;
use std::path::Path;

const N: u16 = 29;
const SHEETS: u16 = 6;

fn key(v: u16, q: u16) -> u8 {
    ((q * 3 + v) % 5) as u8
}

fn answer(k: u16, q: u16) -> Option<u8> {
    let v = k % 2;
    if (q + k) % 11 == 7 {
        None
    } else if q.is_multiple_of(k + 2) {
        Some((key(v, q) + 1) % 5)
    } else {
        Some(key(v, q))
    }
}

fn student(k: u16) -> String {
    format!("22103456{k:02}")
}

fn key_csv(wrong_q3_on_a: bool) -> String {
    let mut s = String::from("question,A,B\r\n");
    for q in 0..N {
        let mut a = key(0, q);
        if wrong_q3_on_a && q == 2 {
            a = (a + 2) % 5;
        }
        s.push_str(&format!(
            "{},{},{}\r\n",
            q + 1,
            char::from(b'a' + a),
            char::from(b'a' + key(1, q))
        ));
    }
    s
}

fn roster() -> Vec<RosterStudent> {
    (0..SHEETS)
        .map(|k| RosterStudent {
            id: student(k),
            name: format!("Student {k}"),
            name_ar: format!("طالب {k}"),
            section: "101".into(),
            numeric_cell: false,
        })
        .collect()
}

/// Six sheets; sheet 2 carries a faint second mark on question 4 (a review item).
fn scans(dir: &Path) -> std::path::PathBuf {
    let e = iau();
    let out = dir.join("scans");
    for k in 0..SHEETS {
        let answers: Vec<Option<u8>> = (0..N).map(|q| answer(k, q)).collect();
        let mut m = Marks::new(&answers, &student(k), Some((k % 2) as u8));
        if k == 2 {
            let o = (answer(k, 3).unwrap() + 2) % 5;
            m.light.push(bubble(&e, LegacyField::Answers, 3, o));
        }
        write(
            &out,
            &format!("sheet-{k:02}.png"),
            &png(&sheet(&e, &m, 90 + u64::from(k))),
        );
    }
    out
}

fn definition(key: KeySource, with_roster: bool) -> ExamDefinition {
    let mut d = legacy_def("Final", N, &["A", "B"], key);
    d.course_code = "CS 522".into();
    if with_roster {
        d.roster = Some(roster());
    }
    d.exam_id = d.derived_exam_id();
    d.validate().unwrap();
    d
}

fn provided(wrong: bool) -> KeySource {
    let forms = vec!["A".to_string(), "B".to_string()];
    let (k, _) = read_key_file(key_csv(wrong).as_bytes(), &forms, N, 5).unwrap();
    KeySource::Provided { forms: k }
}

fn sheet_no(p: &ExamProject, bi: usize) -> u16 {
    source_of(p, bi)[6..8].parse().unwrap()
}

/// Resolves every open item with the truth (reasons where it overrides the engine).
fn resolve_all(p: &mut ExamProject) {
    let open: Vec<(u64, ItemKind, Option<usize>, Option<u16>)> = p
        .queue(None)
        .iter()
        .map(|i| (i.id, i.kind, i.booklet, i.question))
        .collect();
    for (id, kind, b, q) in open {
        let d = match kind {
            ItemKind::Mark => answer(sheet_no(p, b.unwrap()), q.unwrap())
                .map_or(Decision::Blank, Decision::Option),
            ItemKind::Identity => Decision::Student(student(sheet_no(p, b.unwrap()))),
            ItemKind::Form => Decision::Form((sheet_no(p, b.unwrap()) % 2) as u8),
            ItemKind::Notice => Decision::Acknowledge,
        };
        let reason = p
            .overrides_engine(id, &d)
            .then(|| ReviewReason::code("AMBIGUOUS_MARK"));
        p.apply_with_reason(
            id,
            Action::Resolve {
                decision: d,
                accepted_suggestion: false,
                note: String::new(),
            },
            reason,
        )
        .unwrap();
    }
}

fn hand(k: u16, key_of: &dyn Fn(u16, u16) -> u8) -> String {
    (0..N)
        .filter(|&q| answer(k, q) == Some(key_of(k % 2, q)))
        .count()
        .to_string()
}

fn raw_of(p: &ExamProject, bi: usize) -> (AssessmentStatus, String) {
    let sc = p.scoring.as_ref().unwrap();
    let r = &sc.run.as_ref().unwrap().students[sc.row_of[bi].unwrap()];
    (r.status, r.raw.to_string())
}

fn events(p: &ExamProject) -> Vec<(String, Option<String>, Option<String>)> {
    p.store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .map(|e| (e.event_type, e.reason_code, e.reason_note_ref))
        .collect()
}

/// Scans added to an exam whose key is inferred infer it again, as the version after those its
/// store holds: a key an older build left there (its exam was not saved) refused each such run.
#[test]
fn a_key_inferred_again_takes_the_number_after_the_stored_ones() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let input = scans(dir.path());
    let p = grade(&definition(KeySource::Inferred, false), &[input], &out, 2);
    p.close().unwrap();
    let package = out.join("project.omrproj");
    let mut st = StoreWriter::open(&package, "principal:test").unwrap();
    let mut left = st.reader().key_version(&st.exam(), 1).unwrap();
    left.version = 2;
    left.entries.swap(0, 1);
    st.put_key_version(&left, &omr_store::Reason::code("KEY_ERROR"))
        .unwrap();
    st.keep().unwrap();
    st.close().unwrap();
    // Four more sheets of version A agree on another answer to question 6.
    let more = dir.path().join("more");
    for k in 6..10 {
        let mut answers: Vec<Option<u8>> = (0..N).map(|q| Some(key(0, q))).collect();
        answers[5] = Some((key(0, 5) + 2) % 5);
        let m = Marks::new(&answers, &student(k), Some(0));
        let s = sheet(&iau(), &m, 90 + u64::from(k));
        write(&more, &format!("sheet-{k:02}.png"), &png(&s));
    }
    let mut p = ExamProject::open(&package, "principal:test").unwrap();
    p.add_scans(&[more], &options(&out, 2), &|_| {}).unwrap();
    let k = p.session.key.as_ref().unwrap();
    assert!(k.inferred);
    assert_eq!(k.version, 3);
}

#[test]
fn c5_the_real_key_replaces_an_inferred_key_and_the_blocker_clears() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(KeySource::Inferred, true), &[input], &out, 2);
    // the block and the notice name the remedy: an inferred key is replaceable, never final
    let blocked = p.session.release_blocked().unwrap();
    assert!(blocked.contains("INFERRED"), "{blocked}");
    assert!(
        blocked.contains("Replace key") && !blocked.contains("never"),
        "{blocked}"
    );
    let detail = p
        .session
        .exam_exceptions
        .iter()
        .find(|e| e.sub_reason.as_deref() == Some("inferred_key"))
        .map(|e| e.detail.clone())
        .expect("the inferred-key notice");
    assert!(
        detail.contains("Replace key") && !detail.contains("never"),
        "{detail}"
    );
    assert!(out.join("results-INFERRED.csv").exists());
    let sco003 = p
        .queue(Some(Lane::Scoring))
        .iter()
        .find(|i| i.code == "SCO-003")
        .map(|i| i.id)
        .expect("SCO-003 inferred_key queued");
    // The instructor brings the key file (lowercase letters, CRLF).
    let def = &p.session.definition;
    let (forms, points) = read_key_file(
        key_csv(false).as_bytes(),
        &def.forms,
        def.questions,
        def.options,
    )
    .unwrap();
    p.replace_key(forms, points, None).unwrap();
    let k = p.session.key.as_ref().unwrap();
    assert!(!k.inferred);
    assert_eq!(k.version, 2);
    assert!(!p.session.review.item(sco003).unwrap().is_open());
    assert!(
        p.session
            .exam_exceptions
            .iter()
            .all(|e| e.code != "SCO-003")
    );
    resolve_all(&mut p);
    p.judge_flags().unwrap();
    assert_eq!(p.session.release_blocked(), None, "nothing blocks any more");
    for bi in 0..p.session.booklets.len() {
        let k = sheet_no(&p, bi);
        assert_eq!(
            raw_of(&p, bi),
            (AssessmentStatus::Scored, hand(k, &key)),
            "sheet {k}"
        );
    }
    let ev = events(&p);
    assert!(
        ev.iter()
            .any(|e| e.0 == "KeyReplaced" && e.1.as_deref() == Some("KEY_ERROR"))
    );
    assert!(
        ev.iter()
            .any(|e| e.0 == "KeyVersionPublished" && e.1.as_deref() == Some("KEY_ERROR"))
    );
    // The outputs are no longer marked INFERRED.
    p.export(&out).unwrap();
    assert!(out.join("results.csv").exists());
    let csv = std::fs::read_to_string(out.join("results.csv")).unwrap();
    assert!(!csv.contains("INFERRED"));
    p.store().unwrap().verify().unwrap();
}

#[test]
fn c5_a_mis_keyed_answer_is_corrected_with_an_audited_regrade() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(provided(true), true), &[input], &out, 2);
    resolve_all(&mut p);
    let wrong = |v: u16, q: u16| {
        if v == 0 && q == 2 {
            (key(0, 2) + 2) % 5
        } else {
            key(v, q)
        }
    };
    for bi in 0..p.session.booklets.len() {
        let k = sheet_no(&p, bi);
        assert_eq!(raw_of(&p, bi).1, hand(k, &wrong), "sheet {k} before");
    }
    // Item analysis would flag it; the instructor corrects form A question 3.
    let right = char::from(b'A' + key(0, 2)).to_string();
    p.set_key_with_reason(
        0,
        3,
        &right,
        Some(ReviewReason::with_note("KEY_ERROR", "typo")),
    )
    .unwrap();
    assert_eq!(p.session.key.as_ref().unwrap().version, 2);
    for bi in 0..p.session.booklets.len() {
        let k = sheet_no(&p, bi);
        assert_eq!(
            raw_of(&p, bi),
            (AssessmentStatus::Scored, hand(k, &key)),
            "sheet {k} after"
        );
    }
    let ev = events(&p);
    let change = ev.iter().find(|e| e.0 == "KeyEntryChanged").unwrap();
    assert_eq!(change.1.as_deref(), Some("KEY_ERROR"));
    // The note never enters the chain in plain text, only a reference to it.
    assert!(change.2.as_deref().unwrap().starts_with("note:"));
    assert!(ev.iter().any(|e| e.0 == "KeyVersionPublished"));
    p.store().unwrap().verify().unwrap();
}

/// A key entry the exam does not have is refused in the words the instructor uses: the question
/// and the version it was asked of by their names, or the versions there are, never a version
/// counted from 0.
#[test]
fn a_key_entry_the_exam_does_not_have_is_refused_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(provided(false), false), &[input], &out, 2);
    let refused = |r: Result<(), AppError>| match r {
        Err(AppError::NotFound(m)) => m,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        refused(p.set_key(0, 99, "B")),
        "no question 99 in version A"
    );
    assert_eq!(refused(p.set_key(1, 0, "B")), "no question 0 in version B");
    assert_eq!(
        refused(p.set_key(2, 3, "B")),
        "no version 3 in this exam: its versions are A, B"
    );
    assert_eq!(
        p.session.key.as_ref().unwrap().version,
        1,
        "nothing changed"
    );
}

#[test]
fn c7_overriding_the_engine_needs_a_canonical_reason() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let mut p = grade(
        &definition(provided(false), true),
        &[input],
        &dir.path().join("out"),
        2,
    );
    let item = p
        .queue(Some(Lane::Marks))
        .iter()
        .find(|i| i.question == Some(3))
        .map(|i| (*i).clone())
        .expect("the faint second mark is reviewed");
    let sugg = item.suggestion.clone().expect("a proposal");
    let other = match &sugg {
        Decision::Option(o) => Decision::Option((o + 1) % 5),
        _ => Decision::Option(0),
    };
    let resolve = |d: &Decision| Action::Resolve {
        decision: d.clone(),
        accepted_suggestion: false,
        note: String::new(),
    };
    // No reason: refused, and the message says what to give.
    assert!(p.overrides_engine(item.id, &other));
    let e = p.apply(item.id, resolve(&other)).unwrap_err();
    assert_eq!(e.exit_code(), 6);
    assert!(
        e.to_string().contains("reason") && e.to_string().contains("AMBIGUOUS_MARK"),
        "{e}"
    );
    // Unknown codes and OTHER without a note are refused too.
    let e = p
        .apply_with_reason(item.id, resolve(&other), Some(ReviewReason::code("TYPO")))
        .unwrap_err();
    assert!(e.to_string().contains("not a reason code"), "{e}");
    let e = p
        .apply_with_reason(item.id, resolve(&other), Some(ReviewReason::code("OTHER")))
        .unwrap_err();
    assert!(e.to_string().contains("needs a note"), "{e}");
    assert!(p.session.review.item(item.id).unwrap().is_open());
    // With a reason it is recorded: history, view-model and the audit chain (note by hash).
    p.apply_with_reason(
        item.id,
        resolve(&other),
        Some(ReviewReason::with_note(
            "ERASURE_RESIDUE",
            "second mark rubbed out",
        )),
    )
    .unwrap();
    let rec = p.session.review.history.last().unwrap();
    assert_eq!(rec.reason.as_ref().unwrap().code, "ERASURE_RESIDUE");
    assert!(
        p.history_vm()
            .last()
            .unwrap()
            .action
            .ends_with("(ERASURE_RESIDUE)")
    );
    let ev = events(&p);
    let corr = ev
        .iter()
        .rev()
        .find(|e| e.0 == "ResponseCorrected")
        .unwrap();
    assert_eq!(corr.1.as_deref(), Some("ERASURE_RESIDUE"));
    // SEC-08: the note is kept in the store under a random reference; the event carries the
    // reference and a salted digest, never a hash a dictionary of note texts would reverse.
    let note_ref = corr.2.as_deref().unwrap();
    let (r, digest) = note_ref
        .strip_prefix("note:")
        .and_then(|x| x.split_once("#sha384:"))
        .expect("note:<ref>#sha384:<digest>");
    let unsalted = omr_store::jcs::sha384_hex(b"second mark rubbed out");
    assert_ne!(digest, &unsalted[..32]);
    assert_eq!(
        p.store().unwrap().reader().note(r).unwrap().as_deref(),
        Some("second mark rubbed out")
    );
    assert!(
        ev.iter()
            .all(|e| e.2.as_deref() != Some("second mark rubbed out"))
    );
    // Accepting the proposal needs no reason (the item's default code is recorded).
    p.undo().unwrap();
    p.apply(item.id, resolve(&sugg)).unwrap();
    let ev = events(&p);
    assert_eq!(
        ev.iter()
            .rev()
            .find(|e| e.0 == "ResponseCorrected")
            .unwrap()
            .1
            .as_deref(),
        Some("AMBIGUOUS_MARK")
    );
    // The GUI's reason select: the item's family first.
    let codes = reasons_for(ItemKind::Mark, Lane::Marks);
    assert_eq!(codes[0], "AMBIGUOUS_MARK");
    assert!(codes.contains(&"OTHER"));
    assert_eq!(
        reasons_for(ItemKind::Identity, Lane::Identity)[0],
        "ID_CORRECTION"
    );
    p.store().unwrap().verify().unwrap();
}

#[test]
fn c8_blackboard_grade_center_upload_holds_only_what_it_needs() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(
        &definition(provided(false), true),
        std::slice::from_ref(&input),
        &out,
        2,
    );
    // Nothing is uploaded before the instructor releases (CR-07), and release is refused while
    // an item is open, with the reason and what to do.
    assert!(!p.queue(None).is_empty());
    assert!(!out.join("blackboard_grade_center.csv").exists());
    let e = p.release(None).unwrap_err().to_string();
    assert!(
        e.contains("release refused") && e.contains("omr review list"),
        "{e}"
    );
    assert!(
        p.export_blackboard(&dir.path().join("early.csv"), None)
            .is_err()
    );
    resolve_all(&mut p);
    p.release(None).unwrap();
    assert!(p.session.released());
    let released = p
        .store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .filter(|e| e.event_type == "ResultsReleased")
        .count();
    assert_eq!(released, 1);
    p.export(&out).unwrap();
    let bytes = std::fs::read(out.join("blackboard_grade_center.csv")).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 BOM");
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    let lines: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
    assert_eq!(
        lines[0],
        "\"Username\",\"CS 522 Final [Total Pts: 29 Score]\""
    );
    assert_eq!(lines.len(), 1 + usize::from(SHEETS));
    let mut want: Vec<String> = (0..SHEETS)
        .map(|k| format!("\"{}\",\"{}\"", student(k), hand(k, &key)))
        .collect();
    want.sort();
    assert_eq!(&lines[1..], want.as_slice());
    // Nothing beyond Username and score: no names (Latin or Arabic), no sections.
    assert!(!text.contains("Student") && !text.contains("طالب") && !text.contains("101"));
    // Listed in the SHA-384 manifest, which carries the Restricted label (§16.3).
    let manifest = std::fs::read_to_string(out.join("manifest.json")).unwrap();
    assert!(manifest.contains("blackboard_grade_center.csv"));
    // An existing grade column by its ID; a malformed ID says where to find the right one.
    let f = dir.path().join("bb-col.csv");
    p.export_blackboard(&f, Some("835932")).unwrap();
    let col = std::fs::read_to_string(&f).unwrap();
    assert!(col.contains("\"CS 522 Final [Total Pts: 29 Score] |835932\""));
    let e = p.export_blackboard(&f, Some("83/59")).unwrap_err();
    assert!(e.to_string().contains("Grade Center download"), "{e}");
    // A change after the release supersedes it (§10.8): no upload until released again.
    p.set_key(0, 1, "*").unwrap();
    assert!(!p.session.released());
    assert!(p.export_blackboard(&f, None).is_err());
    // the export removes the upload of the superseded release (and a column upload beside it),
    // so no outdated grades are left to upload
    std::fs::write(
        out.join("blackboard_grade_center-column-835932.csv"),
        b"old",
    )
    .unwrap();
    p.export(&out).unwrap();
    assert!(!out.join("blackboard_grade_center.csv").exists());
    assert!(
        !out.join("blackboard_grade_center-column-835932.csv")
            .exists()
    );
    p.release(None).unwrap();
    p.export(&out).unwrap();
    assert!(out.join("blackboard_grade_center.csv").exists());
    p.close().unwrap();
    // Never for an inferred key, never for a rosterless exam.
    let q = grade(
        &definition(KeySource::Inferred, true),
        std::slice::from_ref(&input),
        &dir.path().join("inf"),
        2,
    );
    assert!(
        !dir.path()
            .join("inf")
            .join("blackboard_grade_center.csv")
            .exists()
    );
    drop(q);
    let mut r = grade(
        &definition(provided(false), false),
        &[input],
        &dir.path().join("nr"),
        2,
    );
    assert!(
        !dir.path()
            .join("nr")
            .join("blackboard_grade_center.csv")
            .exists()
    );
    assert!(
        r.export_blackboard(&dir.path().join("x.csv"), None)
            .is_err()
    );
}

#[test]
fn the_test_summary_and_the_report_name_the_version_of_each_reliability_figure() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let p = grade(&definition(provided(false), true), &[input], &out, 2);
    // One row per version: each version prints its own items, so each is its own item set.
    let csv = std::fs::read_to_string(out.join("test_stats.csv")).unwrap();
    let rows: Vec<&str> = csv.trim_start_matches('\u{feff}').lines().collect();
    assert!(rows[0].starts_with("Version,Items,N,"), "{}", rows[0]);
    let versions: Vec<&str> = rows[1..]
        .iter()
        .map(|r| r.split(',').next().unwrap())
        .collect();
    assert_eq!(versions, ["A", "B"]);
    // The report's α and SEM are version A's, and say so.
    let html = std::fs::read_to_string(out.join("report.html")).unwrap();
    for caption in [
        "<div class=\"s\">version A · Feldt 95 % CI ",
        "<div class=\"s\">version A · raw-score points</div>",
    ] {
        assert!(html.contains(caption), "{caption}");
    }
    p.close().unwrap();
}

#[test]
fn an_export_file_that_cannot_be_written_is_named_with_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(
        &definition(provided(false), true),
        std::slice::from_ref(&input),
        &out,
        2,
    );
    // results.csv held where it cannot be replaced (a folder stands in for a file Excel
    // keeps open on Windows)
    std::fs::remove_file(out.join("results.csv")).unwrap();
    std::fs::create_dir(out.join("results.csv")).unwrap();
    let e = p.export(&out).unwrap_err();
    assert_eq!(e.exit_code(), 8, "still a file error");
    let msg = e.to_string();
    assert!(
        msg.contains("results.csv could not be written")
            && msg.contains("if it is open in another program, such as Excel, close it"),
        "{msg}"
    );
}

/// A Blackboard upload that cannot be written names its file, with what to do: the system's
/// words alone did not say which file they meant.
#[test]
fn a_blackboard_upload_that_cannot_be_written_is_named_with_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(
        &definition(provided(false), true),
        std::slice::from_ref(&input),
        &out,
        2,
    );
    resolve_all(&mut p);
    p.release(None).unwrap();
    // the upload held where it cannot be replaced (a folder stands in for a file Excel keeps
    // open on Windows)
    let upload = dir
        .path()
        .join("upload")
        .join("blackboard_grade_center.csv");
    std::fs::create_dir_all(&upload).unwrap();
    let e = p.export_blackboard(&upload, None).unwrap_err();
    assert_eq!(e.exit_code(), 8, "still a file error");
    let msg = e.to_string();
    assert!(
        msg.contains("blackboard_grade_center.csv could not be written (")
            && msg.contains("if it is open in another program, such as Excel, close it"),
        "{msg}"
    );
    assert!(!msg.contains("(os error"), "{msg}");
}

/// A Blackboard upload that fails leaves no folder behind: refused in a sync folder, it makes no
/// folder there, and one that cannot be written takes away the folders made for it.
#[test]
fn a_blackboard_upload_that_fails_leaves_no_folder_behind() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(provided(false), true), &[input], &out, 2);
    resolve_all(&mut p);
    p.release(None).unwrap();
    // a sync client's marker, as the location check's own tests fake one
    let sync = dir.path().join("sync");
    std::fs::create_dir(&sync).unwrap();
    std::fs::write(sync.join(".sync_1234.db"), b"").unwrap();
    let upload = sync.join("new").join("blackboard_grade_center.csv");
    let e = p.export_blackboard(&upload, None).unwrap_err().to_string();
    assert!(e.contains("SYS-015"), "{e}");
    assert!(
        !sync.join("new").exists(),
        "the refused upload made its folder in the sync folder"
    );
    // a file name longer than any disk takes
    let upload = dir
        .path()
        .join("new")
        .join("upload")
        .join(format!("{}.csv", "x".repeat(300)));
    let e = p.export_blackboard(&upload, None).unwrap_err();
    assert_eq!(e.exit_code(), 8, "{e}");
    assert!(
        !dir.path().join("new").exists(),
        "the upload left the folders it made"
    );
}

/// Exports written before a change are known to be older than the exam: a decision, or a key
/// entry corrected, after they were written makes them older; writing them again makes them
/// current. A folder without exports holds none.
#[test]
fn exports_written_before_a_change_are_known_to_be_older() {
    use omr_app::export::{ExportsState, exports_state};
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(provided(true), true), &[input], &out, 2);
    assert_eq!(exports_state(&p, &out), ExportsState::Current);
    assert_eq!(
        exports_state(&p, &dir.path().join("elsewhere")),
        ExportsState::None
    );
    // one review decision
    let (id, kind, b, q) = p
        .queue(None)
        .iter()
        .find(|i| i.kind == ItemKind::Mark)
        .map(|i| (i.id, i.kind, i.booklet, i.question))
        .expect("a mark to review");
    assert_eq!(kind, ItemKind::Mark);
    let d = answer(sheet_no(&p, b.unwrap()), q.unwrap()).map_or(Decision::Blank, Decision::Option);
    let reason = p
        .overrides_engine(id, &d)
        .then(|| ReviewReason::code("AMBIGUOUS_MARK"));
    p.apply_with_reason(
        id,
        Action::Resolve {
            decision: d,
            accepted_suggestion: false,
            note: String::new(),
        },
        reason,
    )
    .unwrap();
    assert_eq!(exports_state(&p, &out), ExportsState::Older);
    p.export(&out).unwrap();
    assert_eq!(exports_state(&p, &out), ExportsState::Current);
    // a key entry corrected
    let right = char::from(b'A' + key(0, 2)).to_string();
    p.set_key_with_reason(
        0,
        3,
        &right,
        Some(ReviewReason::with_note("KEY_ERROR", "typo")),
    )
    .unwrap();
    assert_eq!(exports_state(&p, &out), ExportsState::Older);
    p.export(&out).unwrap();
    assert_eq!(exports_state(&p, &out), ExportsState::Current);
}

/// The files directly in `dir` (not its folders).
fn file_names(dir: &Path) -> std::collections::BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|f| f.is_file())
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

/// Exports written under a key since replaced do not stay beside the current ones: the export
/// after the real key removes the files the inferred key's export wrote, those that are as it
/// wrote them. A file changed since, or one Mizan did not write, is kept, and the folder holds
/// what its manifest lists.
#[test]
fn exports_of_a_replaced_key_do_not_stay_beside_the_current_ones() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let mut p = grade(&definition(KeySource::Inferred, true), &[input], &out, 2);
    let inferred: std::collections::BTreeSet<String> = file_names(&out)
        .into_iter()
        .filter(|n| n.contains("-INFERRED"))
        .collect();
    assert!(
        inferred.contains("results-INFERRED.xlsx") && inferred.contains("key-INFERRED.csv"),
        "{inferred:?}"
    );
    // the instructor wrote on one of them, and keeps a file of their own beside them
    let changed = "report-INFERRED.html";
    let mut html = std::fs::read_to_string(out.join(changed)).unwrap();
    html.push_str("<!-- checked against the paper sheets -->\n");
    std::fs::write(out.join(changed), html).unwrap();
    std::fs::write(out.join("notes.txt"), "to check: sheet 2").unwrap();
    let def = &p.session.definition;
    let (forms, points) = read_key_file(
        key_csv(false).as_bytes(),
        &def.forms,
        def.questions,
        def.options,
    )
    .unwrap();
    p.replace_key(forms, points, None).unwrap();
    let sum = p.export(&out).unwrap();
    // the inferred key's files are gone, but the one changed since, and the export names them
    let left = file_names(&out);
    let gone: std::collections::BTreeSet<String> =
        inferred.iter().filter(|n| *n != changed).cloned().collect();
    assert!(
        left.is_disjoint(&gone),
        "files of the inferred key left: {:?}",
        left.intersection(&gone).collect::<Vec<_>>()
    );
    assert_eq!(
        sum.removed
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        gone
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("manifest.json")).unwrap()).unwrap();
    let mut listed: std::collections::BTreeSet<String> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_string())
        .collect();
    listed.extend(["manifest.json", changed, "notes.txt"].map(String::from));
    assert_eq!(left, listed);
    // exporting again finds nothing more to remove
    assert!(p.export(&out).unwrap().removed.is_empty());
    assert_eq!(file_names(&out), listed);
    p.close().unwrap();
}

/// Every export names the program that wrote it, as the build names itself: the report in its
/// footer and as its generator, the results workbook on its About sheet.
#[test]
fn the_exports_name_the_program_that_wrote_them() {
    let dir = tempfile::tempdir().unwrap();
    let input = scans(dir.path());
    let out = dir.path().join("out");
    let p = grade(&definition(provided(false), true), &[input], &out, 2);
    let program = format!("Mizan {}", omr_app::build::current().version_text());
    let html = std::fs::read_to_string(out.join("report.html")).unwrap();
    for part in [
        format!("<meta name=\"generator\" content=\"{program}\">"),
        format!("<dt>Program</dt><dd class=\"mono\" dir=\"auto\">{program}</dd>"),
    ] {
        assert!(html.contains(&part), "the report misses {part}");
    }
    let bytes = std::fs::read(out.join("results.xlsx")).unwrap();
    let mut wb = omr_app::xlsx::open(&bytes).unwrap();
    let about = omr_app::xlsx::sheet_rows(&mut wb, "About").unwrap();
    let text = |c: &calamine::Data| c.to_string();
    let row = about
        .iter()
        .find(|(_, c)| c.first().map(text).as_deref() == Some("Program"))
        .expect("a Program row on the About sheet");
    assert_eq!(text(&row.1[1]), program);
    p.close().unwrap();
}
