//! C4: a later batch appended to a graded exam (a second section scanned on another day),
//! proven on synthetic IAU sheets only (the committed blank form with synthetic pencil marks).
//! Grading batch 1 and then appending batch 2 gives decision files byte-identical to grading
//! both at once; review decisions taken in between carry over; the append is audited (new
//! scan batch and runs, renumbered serials); a file imported again is CAP-011 and adds nothing.
//! A scan that could not be read keeps its page when scans are added, so a decision on it carries
//! over too; scans of one name that could not be read each keep a page of their own; scans that
//! could not be read in two batches are listed as when graded at once. Scans added while this
//! computer cannot keep the exam's checkpoint are saved whole, and the exam opens again as the run
//! saved it.

mod common;

use common::*;
use omr_app::review::ReviewReason;
use omr_app::{
    Action, Decision, ExamDefinition, ExamProject, FormKey, ItemKind, ItemState, KeySource, Lane,
    RosterStudent,
};
use omr_forms::legacy::LegacyField;
use std::path::{Path, PathBuf};

const N: u16 = 29;
const SHEETS: u16 = 8;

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
    format!("22103457{k:02}")
}

/// Sheets `range` into `dir`; sheets 1 and 6 carry a faint second mark (review items).
fn sheets(dir: &Path, range: std::ops::Range<u16>) -> PathBuf {
    let e = iau();
    for k in range {
        let answers: Vec<Option<u8>> = (0..N).map(|q| answer(k, q)).collect();
        let mut m = Marks::new(&answers, &student(k), Some((k % 2) as u8));
        if k == 1 || k == 6 {
            let o = (answer(k, 3).unwrap() + 2) % 5;
            m.light.push(bubble(&e, LegacyField::Answers, 3, o));
        }
        write(
            dir,
            &format!("sheet-{k:02}.png"),
            &png(&sheet(&e, &m, 300 + u64::from(k))),
        );
    }
    dir.to_path_buf()
}

fn definition() -> ExamDefinition {
    let mut d = legacy_def(
        "Midterm",
        N,
        &["A", "B"],
        KeySource::Provided {
            forms: (0..2u16)
                .map(|v| FormKey {
                    form: ["A", "B"][usize::from(v)].into(),
                    answers: (0..N)
                        .map(|q| char::from(b'A' + key(v, q)).to_string())
                        .collect(),
                })
                .collect(),
        },
    );
    d.roster = Some(
        (0..SHEETS)
            .map(|k| RosterStudent {
                id: student(k),
                name: format!("Student {k}"),
                name_ar: String::new(),
                section: if k < 4 { "101" } else { "102" }.into(),
                numeric_cell: false,
            })
            .collect(),
    );
    d.validate().unwrap();
    d
}

const DECISION_FILES: &[&str] = &[
    "results.csv",
    "item_analysis.csv",
    "test_stats.csv",
    "tp154_a1.csv",
    "key.csv",
    "booklets.json",
    "blackboard_grade_center.csv",
];

fn same_decisions(a: &ExamProject, b: &ExamProject, da: &Path, db: &Path) {
    for f in DECISION_FILES {
        let (x, y) = (std::fs::read(da.join(f)), std::fs::read(db.join(f)));
        assert!(x.is_ok() || f.starts_with("blackboard"), "{f} missing");
        assert!(x.ok() == y.ok(), "{f} differs");
    }
    assert_eq!(a.session.pages, b.session.pages);
    assert_eq!(a.session.booklets, b.session.booklets);
    assert_eq!(a.session.key, b.session.key);
    assert_eq!(a.session.review.items.len(), b.session.review.items.len());
    for (x, y) in a.session.review.items.iter().zip(&b.session.review.items) {
        assert_eq!(
            (
                &x.id,
                &x.code,
                &x.booklet,
                &x.question,
                &x.group_key,
                &x.suggestion,
                &x.state
            ),
            (
                &y.id,
                &y.code,
                &y.booklet,
                &y.question,
                &y.group_key,
                &y.suggestion,
                &y.state
            )
        );
    }
}

fn light_item(p: &ExamProject, k: u16) -> u64 {
    p.queue(None)
        .iter()
        .find(|i| {
            i.kind == ItemKind::Mark
                && i.question == Some(3)
                && source_of(p, i.booklet.unwrap()) == format!("sheet-{k:02}.png")
        })
        .map(|i| i.id)
        .expect("light mark reviewed")
}

#[test]
fn c4_appending_a_batch_equals_grading_everything_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = sheets(&dir.path().join("day1"), 0..4);
    let b = sheets(&dir.path().join("day2"), 4..SHEETS);
    let def = definition();
    // Everything at once.
    let all_out = dir.path().join("all");
    let all = grade(&def, &[a.clone(), b.clone()], &all_out, 2);
    // Batch 1, then batch 2 appended (another process: the project is reopened).
    let inc_out = dir.path().join("inc");
    let first = grade(&def, std::slice::from_ref(&a), &inc_out, 3);
    assert_eq!(first.session.booklets.len(), 4);
    let first_booklets = first.session.booklets.clone();
    first.close().unwrap();
    let mut inc = ExamProject::open(&inc_out.join("project.omrproj"), "principal:clerk").unwrap();
    let r = inc
        .add_scans(std::slice::from_ref(&b), &options(&inc_out, 1), &|_| {})
        .unwrap();
    inc.export(&inc_out).unwrap();
    assert_eq!(r.batch, "batch-2");
    assert_eq!((r.files, r.new_pages, r.duplicates), (4, 4, 0));
    assert_eq!((r.booklets_before, r.booklets_after), (4, 8));
    same_decisions(&all, &inc, &all_out, &inc_out);
    // Audited: a second batch and runs; serials that moved are logged; the chain verifies.
    let ev: Vec<String> = inc
        .store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    let count = |t: &str| ev.iter().filter(|e| *e == t).count();
    assert_eq!(count("BatchOpened"), 2);
    assert_eq!(count("BatchClosed"), 2);
    assert_eq!(count("RecognitionRunStarted"), 2);
    assert_eq!(count("IdentityRunStarted"), 2);
    let moved = all
        .session
        .booklets
        .iter()
        .filter(|b| {
            first_booklets
                .iter()
                .any(|f| f.booklet_id == b.booklet_id && f.serial != b.serial)
        })
        .count();
    assert!(moved > 0, "the second day's sheets interleave by content");
    assert_eq!(count("BookletRenumbered"), moved);
    inc.store().unwrap().verify().unwrap();
    // A file imported again: CAP-011, nothing added, nothing queued.
    let again = dir.path().join("again");
    std::fs::create_dir_all(&again).unwrap();
    std::fs::copy(a.join("sheet-02.png"), again.join("sheet-02-copy.png")).unwrap();
    let queue_before = inc.queue(None).len();
    let r = inc
        .add_scans(&[again], &options(&inc_out, 2), &|_| {})
        .unwrap();
    assert_eq!((r.files, r.new_pages, r.duplicates), (1, 0, 1));
    assert_eq!(r.booklets_after, 8);
    assert_eq!(inc.queue(None).len(), queue_before);
    let dup = inc
        .session
        .pages
        .iter()
        .find(|p| inc.session.sources[p.source].name == "sheet-02-copy.png")
        .unwrap();
    assert_eq!(dup.refusal.as_ref().unwrap().code, "CAP-011");
    assert_eq!(dup.booklet, None);
    inc.store().unwrap().verify().unwrap();
}

#[test]
fn c4_review_decisions_taken_before_the_append_carry_over() {
    let dir = tempfile::tempdir().unwrap();
    let a = sheets(&dir.path().join("day1"), 0..4);
    let b = sheets(&dir.path().join("day2"), 4..SHEETS);
    let def = definition();
    let resolve = |p: &mut ExamProject| {
        let id = light_item(p, 1);
        let truth = Decision::Option(answer(1, 3).unwrap());
        let reason = p
            .overrides_engine(id, &truth)
            .then(|| ReviewReason::code("ERASURE_RESIDUE"));
        p.apply_with_reason(
            id,
            Action::Resolve {
                decision: truth,
                accepted_suggestion: false,
                note: String::new(),
            },
            reason,
        )
        .unwrap();
        p.apply(light_item(p, 6), Action::Defer).unwrap();
    };
    // Reference: everything at once, then the decisions.
    let all_out = dir.path().join("all");
    let mut all = grade(&def, &[a.clone(), b.clone()], &all_out, 2);
    resolve(&mut all);
    all.export(&all_out).unwrap();
    // Day 1 graded and reviewed; day 2 appended later.
    let inc_out = dir.path().join("inc");
    let mut inc = grade(&def, std::slice::from_ref(&a), &inc_out, 2);
    let id = light_item(&inc, 1);
    let truth = Decision::Option(answer(1, 3).unwrap());
    let reason = inc
        .overrides_engine(id, &truth)
        .then(|| ReviewReason::code("ERASURE_RESIDUE"));
    inc.apply_with_reason(
        id,
        Action::Resolve {
            decision: truth,
            accepted_suggestion: false,
            note: String::new(),
        },
        reason,
    )
    .unwrap();
    let r = inc.add_scans(&[b], &options(&inc_out, 2), &|_| {}).unwrap();
    assert_eq!((r.carried_over, r.conflicts), (1, 0));
    inc.apply(light_item(&inc, 6), Action::Defer).unwrap();
    inc.export(&all_out.with_file_name("inc-export")).unwrap();
    let inc_dir = all_out.with_file_name("inc-export");
    for f in [
        "results.csv",
        "booklets.json",
        "key.csv",
        "item_analysis.csv",
    ] {
        assert!(
            std::fs::read(all_out.join(f)).unwrap() == std::fs::read(inc_dir.join(f)).unwrap(),
            "{f} differs"
        );
    }
    assert_eq!(all.session.booklets, inc.session.booklets);
    let states = |p: &ExamProject| -> Vec<_> {
        p.session
            .review
            .items
            .iter()
            .map(|i| (i.id, i.state, i.resolution.clone()))
            .collect()
    };
    assert_eq!(states(&all), states(&inc));
    // The carried decision is in the history but sealed: undo stops at the append.
    inc.undo().unwrap(); // the deferral made after the append
    let e = inc.undo().unwrap_err();
    assert!(e.to_string().contains("appended"), "{e}");
    inc.store().unwrap().verify().unwrap();
}

/// The CAP-001 items of the scans that could not be read: page ID, state and decision, by page ID.
fn unread(p: &ExamProject) -> Vec<(String, ItemState, Option<Decision>)> {
    let s = &p.session;
    let mut v: Vec<_> = s
        .review
        .items
        .iter()
        .filter(|i| i.code == "CAP-001")
        .map(|i| {
            let page = &s.pages[i.page.expect("a page item")];
            (page.page_id.clone(), i.state, i.resolution.clone())
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Acknowledges the CAP-001 item of page `page_id`.
fn acknowledge(p: &mut ExamProject, page_id: &str) {
    let s = &p.session;
    let id = s
        .review
        .items
        .iter()
        .find(|i| i.code == "CAP-001" && i.page.is_some_and(|pg| s.pages[pg].page_id == page_id))
        .map(|i| i.id)
        .expect("a CAP-001 item");
    p.apply(
        id,
        Action::Resolve {
            decision: Decision::Acknowledge,
            accepted_suggestion: true,
            note: String::new(),
        },
    )
    .unwrap();
}

/// The exam without its roster: matched to the roster, these students' numbers (a digit apart)
/// wait for a reviewer, so here nothing but a scan that could not be read waits for one.
fn rosterless() -> ExamDefinition {
    let mut d = definition();
    d.roster = None;
    d
}

/// Day 1 holds a scan that could not be read (an empty file), and its CAP-001 is acknowledged:
/// nothing else holds the release. With day 2's scans added the exam is graded again, and the
/// scan keeps its page: the item stays acknowledged and holds no release, and the run counts the
/// page among the decisions kept, never among the new pages.
#[test]
fn c4_a_decision_on_a_scan_that_could_not_be_read_carries_over() {
    let dir = tempfile::tempdir().unwrap();
    let day1 = sheets(&dir.path().join("day1"), 2..4);
    write(&day1, "sheet-lost.png", b"");
    let day2 = sheets(&dir.path().join("day2"), 4..6);
    let out = dir.path().join("out");
    let mut p = grade(&rosterless(), &[day1], &out, 2);
    let lost = unread(&p);
    assert_eq!(lost.len(), 1, "{lost:?}");
    let page = lost[0].0.clone();
    acknowledge(&mut p, &page);
    let open: Vec<_> = p.queue(None).iter().map(|i| i.detail.clone()).collect();
    assert_eq!(p.session.release_blocked(), None, "{open:?}");
    // Day 2 appended later (another process: the project is reopened).
    p.close().unwrap();
    let mut p = ExamProject::open(&out.join("project.omrproj"), "principal:clerk").unwrap();
    let r = p.add_scans(&[day2], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!((r.files, r.new_pages, r.carried_over), (2, 2, 1));
    assert_eq!(
        unread(&p),
        [(page, ItemState::Resolved, Some(Decision::Acknowledge))]
    );
    assert_eq!(p.session.release_blocked(), None);
    p.store().unwrap().verify().unwrap();
}

/// Two scans of one name in two folders that could not be read each keep a page of their own,
/// when first graded and when graded again, and so does the same scan added again with its
/// folder: a decision taken on one is never taken for another.
#[test]
fn c4_scans_of_one_name_that_could_not_be_read_keep_their_own_pages() {
    let dir = tempfile::tempdir().unwrap();
    let day1 = sheets(&dir.path().join("day1"), 2..4);
    write(&day1, "scan.png", b"");
    let day2 = dir.path().join("day2");
    write(&day2, "scan.png", b"");
    let out = dir.path().join("out");
    let mut p = grade(&rosterless(), &[day1.clone(), day2], &out, 2);
    let first: Vec<String> = unread(&p).into_iter().map(|u| u.0).collect();
    assert_eq!(first.len(), 2);
    assert_ne!(first[0], first[1]);
    acknowledge(&mut p, &first[0]);
    let acknowledged = (
        first[0].clone(),
        ItemState::Resolved,
        Some(Decision::Acknowledge),
    );
    let open = (first[1].clone(), ItemState::Open, None);
    let day3 = sheets(&dir.path().join("day3"), 4..5);
    let r = p.add_scans(&[day3], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!((r.new_pages, r.carried_over), (1, 1));
    assert_eq!(unread(&p), [acknowledged.clone(), open.clone()]);
    // Day 1 added again: its sheets were imported already (CAP-011); its scan, which still
    // cannot be read, is a page of its own, open.
    let r = p.add_scans(&[day1], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!(
        (r.files, r.new_pages, r.duplicates, r.carried_over),
        (3, 1, 2, 1)
    );
    let now = unread(&p);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!(
        now.contains(&acknowledged) && now.contains(&open),
        "{now:?}"
    );
    let mut ids: Vec<&str> = p.session.pages.iter().map(|g| g.page_id.as_str()).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "two pages share an ID");
    p.store().unwrap().verify().unwrap();
}

/// The pages not graded, as `omr grade` and `omr add` list them after a run: each item's ID and
/// detail, in queue order.
fn not_graded(p: &ExamProject) -> Vec<(u64, String)> {
    p.queue(Some(Lane::Capture))
        .iter()
        .filter(|i| i.page.is_some())
        .map(|i| (i.id, i.detail.clone()))
        .collect()
}

/// The JSON export `name` of `dir` without the store's exception rows its review items name: each
/// grading run raises its own rows, so they are the part of the export that is per batch.
fn without_store_rows(dir: &Path, name: &str) -> serde_json::Value {
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("store_exceptions");
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut v = serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap();
    strip(&mut v);
    v
}

/// Scans that could not be read, one in each day's folder (day 2's under a name that sorts before
/// the sheets'), are listed alike whether both days are graded at once or day 2 is added later: in
/// the same places among the exam's sources and pages, under the same review items, and in the same
/// order among the pages not graded, by file name, in the run's listing and in the exported review
/// queue.
#[test]
fn c4_scans_that_could_not_be_read_are_listed_as_when_graded_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = sheets(&dir.path().join("day1"), 0..4);
    write(&a, "sheet-lost.png", b"");
    let b = sheets(&dir.path().join("day2"), 4..SHEETS);
    write(&b, "a-lost.png", b"");
    let def = definition();
    let all_out = dir.path().join("all");
    let all = grade(&def, &[a.clone(), b.clone()], &all_out, 2);
    // Day 1 graded; day 2 added later (another process: the project is reopened).
    let inc_out = dir.path().join("inc");
    grade(&def, &[a], &inc_out, 2).close().unwrap();
    let mut inc = ExamProject::open(&inc_out.join("project.omrproj"), "principal:clerk").unwrap();
    inc.add_scans(&[b], &options(&inc_out, 2), &|_| {}).unwrap();
    inc.export(&inc_out).unwrap();
    let listed = not_graded(&all);
    assert_eq!(not_graded(&inc), listed);
    let names: Vec<&str> = listed
        .iter()
        .map(|(_, detail)| detail.split(':').next().unwrap_or_default())
        .collect();
    assert_eq!(names, ["a-lost.png", "sheet-lost.png"]);
    assert_eq!(all.session.sources, inc.session.sources);
    same_decisions(&all, &inc, &all_out, &inc_out);
    assert_eq!(
        without_store_rows(&inc_out, "review_queue.json"),
        without_store_rows(&all_out, "review_queue.json")
    );
    inc.store().unwrap().verify().unwrap();
}

/// Day 2's scans are added while this computer cannot keep the exam's checkpoint outside the exam
/// folder: the run is saved whole before the checkpoint is kept, and the failure says so. Closed
/// as the window closes it and opened again, the exam shows the run as it was saved: its pages,
/// results and open items are those its store holds, and equal grading both days at once.
#[test]
fn c4_scans_added_when_the_checkpoint_cannot_be_kept_are_saved_whole() {
    let dir = tempfile::tempdir().unwrap();
    let a = sheets(&dir.path().join("day1"), 0..4);
    let b = sheets(&dir.path().join("day2"), 4..SHEETS);
    let def = definition();
    let all_out = dir.path().join("all");
    let all = grade(&def, &[a.clone(), b.clone()], &all_out, 2);
    let out = dir.path().join("inc");
    let pkg = out.join("project.omrproj");
    grade(&def, &[a], &out, 2).close().unwrap();
    let mut p = ExamProject::open(&pkg, "principal:clerk").unwrap();
    let blocked = block_checkpoint(&pkg);
    let e = p.add_scans(&[b], &options(&out, 2), &|_| {}).unwrap_err();
    let _ = p.close();
    drop(blocked);
    let mut p = ExamProject::open(&pkg, "principal:clerk").unwrap();
    assert_as_stored(&p);
    assert_eq!(p.session.booklets.len(), usize::from(SHEETS));
    assert!(
        e.to_string().starts_with(
            "project store: the scans were added and saved, but this computer's copy of the \
             exam's checkpoint was not kept: cannot keep the checkpoint in "
        ),
        "{e}"
    );
    p.export(&out).unwrap();
    same_decisions(&all, &p, &all_out, &out);
    p.store().unwrap().verify().unwrap();
}
