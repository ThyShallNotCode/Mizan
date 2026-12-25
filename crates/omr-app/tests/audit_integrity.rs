//! The project's audit integrity (§14.4), proven on synthetic IAU sheets only:
//! - the session snapshot is a cache bound to the event chain: a snapshot edited outside the
//!   app is refused on open, read-only too (SYS-011), and so are exports of it (SEC-01);
//! - a forged binding does not help: the responses, students and key that decide the grades
//!   are replayed from the store, whose decision tables are replayed against their events;
//! - checkpoints are signed with the device key and kept outside the package, so an older copy
//!   or a cut-short chain is refused, and `manifest.json` carries a verifiable signature
//!   (SEC-02);
//! - an interrupted save is completed by the next one or on the next open, a run or an action
//!   that is not saved leaves the exam as it was, a release included, and what an older build did
//!   not save is taken back; a damaged snapshot is SYS-010 with remediation, never a panic
//!   (SEC-10).

mod common;

use common::*;
use omr_app::store::StoreWriter;
use omr_app::{Action, Decision, ExamProject, ItemKind, KeySource, Lane, RosterStudent};
use omr_model::Response;
use omr_store::{Actor, BookletRecord, NewEvent, OpenOptions, Project, Reason};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const N: u16 = 20;

fn key(v: u16, q: u16) -> u8 {
    ((q * 3 + v) % 5) as u8
}

fn student(k: u16) -> String {
    format!("22104567{k:02}")
}

/// Five sheets of a two-form exam: some wrong answers, one sheet with a faint second mark
/// (a review item); the last sheet bubbles a student number that is not on the roster (an
/// identity item), whose rightful owner, student 4, handed in no other sheet.
fn exam(dir: &Path) -> (PathBuf, ExamProject) {
    let e = iau();
    let scans = dir.join("scans");
    for k in 0..5u16 {
        let answers: Vec<Option<u8>> = (0..N)
            .map(|q| {
                Some(if (q + k) % 4 == 0 {
                    (key(k % 2, q) + 1) % 5
                } else {
                    key(k % 2, q)
                })
            })
            .collect();
        let id = if k == 4 { student(9) } else { student(k) };
        let mut m = Marks::new(&answers, &id, Some((k % 2) as u8));
        if k == 1 {
            let o = (key(1, 3) + 2) % 5;
            m.light
                .push(bubble(&e, omr_forms::legacy::LegacyField::Answers, 3, o));
        }
        write(
            &scans,
            &format!("sheet-{k:02}.png"),
            &png(&sheet(&e, &m, 300 + u64::from(k))),
        );
    }
    let mut csv = String::from("question,A,B\n");
    for q in 0..N {
        csv.push_str(&format!(
            "{},{},{}\n",
            q + 1,
            char::from(b'A' + key(0, q)),
            char::from(b'A' + key(1, q))
        ));
    }
    let forms = vec!["A".to_string(), "B".to_string()];
    let (k, _) = omr_app::exam::read_key_file(csv.as_bytes(), &forms, N, 5).unwrap();
    let mut def = legacy_def("Midterm", N, &["A", "B"], KeySource::Provided { forms: k });
    def.roster = Some(
        (0..5)
            .map(|k| RosterStudent {
                id: student(k),
                name: format!("Student {k}"),
                name_ar: String::new(),
                section: "101".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    def.exam_id = def.derived_exam_id();
    def.validate().unwrap();
    let out = dir.join("out");
    let p = grade(&def, &[scans], &out, 2);
    (out, p)
}

fn package(out: &Path) -> PathBuf {
    out.join("project.omrproj")
}

fn session_path(out: &Path) -> PathBuf {
    package(out).join("cache").join("session.json")
}

/// Every answer of booklet `b` set to its form's key in the snapshot (the session header
/// holds the key, the first booklet chunk the booklet): what a forger wants.
fn forge_full_marks(out: &Path, b: usize) {
    let header: Value = serde_json::from_slice(&std::fs::read(session_path(out)).unwrap()).unwrap();
    let chunk = package(out).join("cache").join("booklets-00000.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&chunk).unwrap()).unwrap();
    let form = v[b]["form"].as_u64().unwrap() as usize;
    let key = header["key"]["forms"][form].clone();
    let qs = v[b]["questions"].as_array_mut().unwrap();
    for (q, c) in qs.iter_mut().zip(key.as_array().unwrap()) {
        q["current"] = json!({"Single": c["Options"][0]});
    }
    std::fs::write(&chunk, serde_json::to_vec(&v).unwrap()).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn err_text(r: Result<ExamProject, omr_app::AppError>) -> String {
    match r {
        Ok(_) => panic!("opened although it must be refused"),
        Err(e) => {
            assert_eq!(e.exit_code(), 4, "{e}");
            e.to_string()
        }
    }
}

fn store_opts() -> OpenOptions {
    OpenOptions {
        check_location: false,
        ..OpenOptions::default()
    }
}

#[test]
fn a_session_snapshot_edited_outside_the_app_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    let before = std::fs::read(out.join("results.csv")).unwrap();
    p.close().unwrap();
    // The reproduction of SEC-01: full marks for booklet 2 in the snapshot only.
    forge_full_marks(&out, 1);
    for e in [
        err_text(ExamProject::open(&package(&out), "principal:test")),
        err_text(ExamProject::open_read_only(&package(&out))),
    ] {
        assert!(e.contains("SYS-011"), "{e}");
        assert!(e.contains("Restore the project folder"), "{e}");
    }
    // Nothing was exported from it.
    assert_eq!(std::fs::read(out.join("results.csv")).unwrap(), before);
}

#[test]
fn a_forged_snapshot_binding_is_caught_by_the_store_replay() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    let exam_id = p.session.definition.exam_id.to_string();
    p.close().unwrap();
    forge_full_marks(&out, 1);
    // The forger also rewrites the chunk index and appends a chained `SnapshotSaved` with the
    // new hashes.
    let cache = package(&out).join("cache");
    let h = |n: &str| omr_store::jcs::sha384_hex(&std::fs::read(cache.join(n)).unwrap());
    let mut index: Vec<String> =
        serde_json::from_slice(&std::fs::read(cache.join("booklets.json")).unwrap()).unwrap();
    index[0] = h("booklets-00000.json");
    std::fs::write(
        cache.join("booklets.json"),
        serde_json::to_vec(&index).unwrap(),
    )
    .unwrap();
    let mut st = Project::open(&package(&out), store_opts()).unwrap();
    st.append_event(&NewEvent::new(
        "SnapshotSaved",
        "exam",
        &exam_id,
        Actor::system(),
        json!({
            "session_sha384": h("session.json"),
            "pages_sha384": h("pages.json"),
            "booklets_index_sha384": h("booklets.json"),
        }),
    ))
    .unwrap();
    st.close().unwrap();
    // The device's external checkpoint now lags the chain (an appended tail is allowed):
    // the replay of the decisions is what refuses it.
    let e = err_text(ExamProject::open(&package(&out), "principal:test"));
    assert!(e.contains("SYS-011"), "{e}");
    assert!(e.contains("audited review decisions"), "{e}");
}

#[test]
fn a_decision_table_edited_behind_the_chain_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let st = Project::open(&package(&out), store_opts()).unwrap();
    st.conn()
        .execute(
            "UPDATE identity_decision SET student_id = '2200000000' WHERE student_id IS NOT NULL",
            (),
        )
        .unwrap();
    drop(st);
    let e = err_text(ExamProject::open(&package(&out), "principal:test"));
    assert!(
        e.contains("SYS-011") && e.contains("identity_decision"),
        "{e}"
    );
}

#[test]
fn an_older_copy_of_the_project_is_refused_against_the_device_checkpoint() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let copy = d.path().join("copy");
    copy_dir(&package(&out), &package(&copy));
    // The original goes on: a review decision, an export, close (signed checkpoints).
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    let id = p.queue(None)[0].id;
    p.apply(id, Action::Defer).unwrap();
    p.export(&out).unwrap();
    p.close().unwrap();
    let e = err_text(ExamProject::open(&package(&copy), "principal:test"));
    assert!(e.contains("SYS-011") && e.contains("older copy"), "{e}");
    // The current copy still opens.
    ExamProject::open(&package(&out), "principal:test")
        .unwrap()
        .close()
        .unwrap();
}

/// A test cannot set `OMR_KEY_DIR` for its own process: the exams it grades keep the device key
/// and their checkpoints in the key folder the test support gave the process, never in the
/// user's own (`OMR_KEY_DIR`, else the user's data folder), among the checkpoints of real exams.
#[test]
fn the_tests_keep_the_device_key_and_checkpoints_out_of_the_users_key_folder() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let marker: Value =
        serde_json::from_slice(&std::fs::read(package(&out).join("project.omr")).unwrap()).unwrap();
    let checkpoint =
        Path::new("checkpoints").join(format!("{}.json", marker["project_uuid"].as_str().unwrap()));
    let users = omr_app::keys::key_dir_for(omr_app::keys::Platform::current(), |name| {
        std::env::var_os(name)
    });
    let used = omr_app::keys::key_dir().unwrap();
    assert_ne!(
        Some(&used),
        users.as_ref(),
        "the exam was graded with the user's key folder"
    );
    assert!(used.join(omr_app::keys::DEVICE_KEY_FILE).is_file());
    assert!(used.join(&checkpoint).is_file(), "{}", used.display());
    if let Some(users) = users {
        assert!(!users.join(&checkpoint).exists(), "{}", users.display());
    }
}

#[test]
fn the_export_manifest_is_signed_with_the_device_key() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let text = std::fs::read(out.join("manifest.json")).unwrap();
    let mut v: Value = serde_json::from_slice(&text).unwrap();
    let sig = v.as_object_mut().unwrap().remove("signature").unwrap();
    let canonical = omr_store::jcs::value_to_jcs(&v).unwrap();
    // The signature opens over the canonical manifest without it…
    use p384::ecdsa::signature::Verifier;
    let vk = p384::ecdsa::VerifyingKey::from_sec1_bytes(
        &hex::decode(sig["public_key"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let s =
        p384::ecdsa::Signature::from_slice(&hex::decode(sig["value"].as_str().unwrap()).unwrap())
            .unwrap();
    vk.verify(canonical.as_bytes(), &s).unwrap();
    assert!(
        vk.verify(canonical.replace("results", "resultz").as_bytes(), &s)
            .is_err()
    );
    // …and the checkpoint it carries is signed by the same key.
    let cp = &sig["checkpoint"];
    let cp = omr_store::Checkpoint {
        project: cp["project"].as_str().unwrap().into(),
        seq: cp["seq"].as_i64().unwrap(),
        head_hash: cp["head_hash"].as_str().unwrap().into(),
        hlc_ts: cp["hlc_ts"].as_str().unwrap().parse().unwrap(),
        alg: cp["alg"].as_str().unwrap().into(),
        key_id: cp["key_id"].as_str().unwrap().into(),
        public_key: hex::decode(cp["public_key"].as_str().unwrap()).unwrap(),
        signature: hex::decode(cp["signature"].as_str().unwrap()).unwrap(),
    };
    let mut trust = omr_store::TrustedKeys::new();
    trust
        .trust_sec1(&hex::decode(sig["public_key"].as_str().unwrap()).unwrap())
        .unwrap();
    use omr_store::CheckpointVerifier;
    trust.verify(&cp).unwrap();
}

#[test]
fn an_interrupted_save_is_completed_on_the_next_open() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let before = std::fs::read(session_path(&out)).unwrap();
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    let id = p.queue(None)[0].id;
    p.apply(id, Action::Defer).unwrap();
    drop(p);
    // The process stopped after the snapshot's event and before its rename.
    let cache = package(&out).join("cache");
    std::fs::rename(session_path(&out), cache.join("session.json.tmp")).unwrap();
    std::fs::write(session_path(&out), &before).unwrap();
    let p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert_eq!(
        p.session.review.item(id).unwrap().state,
        omr_app::ItemState::Deferred
    );
    assert!(!cache.join("session.json.tmp").exists());
    p.close().unwrap();
}

/// A save that is kept but whose file cannot be put in place (another program holds the exam's
/// header) has its only copy beside it, and the next save finishes it before it writes anything:
/// stopped too, held or not, it leaves the exam as the first one saved it. It used to write over
/// that copy first, and the exam was refused for good. A copy somebody took away is written again.
#[test]
fn a_kept_save_is_put_in_place_before_the_next_one_writes() {
    for (held, taken) in [(true, false), (false, false), (false, true)] {
        let d = tempfile::tempdir().unwrap();
        let (out, mut p) = exam(d.path());
        let ids: Vec<u64> = p.queue(None).iter().map(|i| i.id).collect();
        let deferred = |p: &ExamProject, id| {
            p.session.review.item(id).unwrap().state == omr_app::ItemState::Deferred
        };
        let header = session_path(&out);
        std::fs::remove_file(&header).unwrap();
        std::fs::create_dir(&header).unwrap();
        let e = p.apply(ids[0], Action::Defer).unwrap_err();
        assert!(e.to_string().contains("session.json"), "{e}");
        if !held {
            std::fs::remove_dir(&header).unwrap();
        }
        if taken {
            std::fs::remove_file(header.with_extension("json.tmp")).unwrap();
            p.apply(ids[1], Action::Defer).unwrap();
        } else {
            refuse(&out, "SnapshotSaved");
            p.apply(ids[1], Action::Defer).unwrap_err();
        }
        drop(p);
        if held {
            std::fs::remove_dir(&header).unwrap();
        }
        if !taken {
            accept(&out);
        }
        let p = ExamProject::open(&package(&out), "principal:test")
            .unwrap_or_else(|e| panic!("held {held}, taken {taken}: {e}"));
        common::assert_as_stored(&p);
        assert!(deferred(&p, ids[0]), "held {held}, taken {taken}");
        assert_eq!(deferred(&p, ids[1]), taken, "held {held}");
        p.close().unwrap();
    }
}

/// Accepts the proposal of the first item of `lane` (student 4 for a sheet with none).
fn resolve(p: &mut ExamProject, lane: Lane) -> Result<(), omr_app::AppError> {
    let item = p.queue(Some(lane))[0];
    let (id, proposed) = (item.id, item.suggestion.clone());
    let resolve = Action::Resolve {
        decision: proposed.unwrap_or(Decision::Student(student(4))),
        accepted_suggestion: false,
        note: String::new(),
    };
    p.apply(id, resolve).map(|_| ())
}

/// What an older build left half saved (it recorded each change by itself, and its exam was not
/// saved after that) is taken back when the exam opens: what waited for review waits again and
/// can be decided, a new key takes the next number, and the exam still opens after both. It used
/// to open once more and be refused for good after the next change. The log says that the program
/// took it back, as the entries themselves name whoever opened the exam.
#[test]
fn what_an_older_build_did_not_save_is_taken_back() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    let [mark, who] = [Lane::Marks, Lane::Identity].map(|l| p.queue(Some(l))[0].clone());
    let of = |i: &omr_app::ReviewItem| p.session.booklets[i.booklet.unwrap()].clone();
    let (sheet, stray, q) = (of(&mark), of(&who), mark.question.unwrap());
    p.close().unwrap();
    let why = Reason::code("ADJUDICATION");
    let mut st = StoreWriter::open(&package(&out), "principal:test").unwrap();
    let saved = st.snapshot_binding().unwrap().unwrap().seq;
    let read = &sheet.questions[usize::from(q)].current;
    let rows = &mark.store_exceptions;
    st.correction(&sheet.booklet_id, q, read, &Response::Blank, &why, rows)
        .unwrap();
    st.confirm_identity(&stray.booklet_id, Some(&student(4)), &why)
        .unwrap();
    st.resolve(&who.store_exceptions, &why, "student").unwrap();
    let mut key = st.reader().key_version(&st.exam(), 1).unwrap();
    key.version = 2;
    key.entries.swap(0, 1);
    st.put_key_version(&key, &why).unwrap();
    st.keep().unwrap();
    st.close().unwrap();

    let open = || ExamProject::open(&package(&out), "principal:test").expect("opens");
    let log = |p: &ExamProject| p.store().unwrap().events().unwrap();
    let first = log(&open());
    let mut p = open();
    assert_eq!(log(&p), first, "opening once more writes nothing");
    let last = first.last().unwrap();
    assert_eq!(last.event_type, omr_app::store::REALIGNED_EVENT);
    assert_eq!(last.actor_role, "engine");
    let waiting = rows.len() + who.store_exceptions.len();
    let what = serde_json::json!({
        "snapshot_seq": saved, "answers": 1, "students": 1, "review_rows": waiting,
    });
    assert_eq!(last.payload, what);
    assert_as_stored(&p);
    let KeySource::Provided { mut forms } = p.session.definition.key.clone() else {
        unreachable!("graded with a key")
    };
    forms[1].answers[6] = "B".into();
    p.replace_key(forms, None, None).unwrap();
    assert_eq!(p.session.key.as_ref().unwrap().version, 3);
    p.close().unwrap();
    let mut p = open();
    resolve(&mut p, Lane::Marks).unwrap();
    resolve(&mut p, Lane::Identity).unwrap();
    p.close().unwrap();
    // Nor an undo it did not save: the item stays decided, and the decision can be undone.
    let mut st = StoreWriter::open(&package(&out), "principal:test").unwrap();
    let id = &stray.identity;
    let student = id.student.as_deref();
    st.restore_identity(&stray.booklet_id, student, id.status, id.confirmed)
        .unwrap();
    st.reopen(&who.store_exceptions).unwrap();
    st.keep().unwrap();
    st.close().unwrap();
    let mut p = open();
    assert!(p.queue(Some(Lane::Identity)).is_empty());
    p.undo().unwrap();
    p.close().unwrap();
    assert_as_stored(&open());
}

/// The sheet of a student who handed in none, in a folder of its own.
fn late_sheet(dir: &Path) -> PathBuf {
    let more = dir.join("more");
    let answers: Vec<Option<u8>> = (0..N).map(|q| Some(key(0, q))).collect();
    let m = Marks::new(&answers, &student(7), Some(0));
    write(&more, "late.png", &png(&sheet(&iau(), &m, 900)));
    more
}

/// Scans an older build stopped adding part way are added again: it had recorded their booklets,
/// and its exam was not saved with them. The store used to refuse the same booklet every time.
#[test]
fn scans_an_older_build_half_added_are_added_again() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    let more = late_sheet(d.path());
    let ids = |p: &ExamProject| -> BTreeSet<String> {
        let booklets = p.session.booklets.iter();
        booklets.map(|b| b.booklet_id.clone()).collect()
    };
    let (def, before) = (p.session.definition.clone(), ids(&p));
    p.close().unwrap();
    // The booklet as an exam graded with the late sheet names it.
    let scans = [d.path().join("scans"), more.clone()];
    let after = ids(&grade(&def, &scans, &d.path().join("whole"), 2));
    let late: Vec<&String> = after.difference(&before).collect();
    assert_eq!(late.len(), 1);
    let record = BookletRecord {
        booklet_id: late[0].clone(),
        exam_id: def.exam_id,
        serial: after.len() as u32,
        form_code: Some(1),
        bound_student: None,
        state: "collated".into(),
    };
    let mut st = Project::open(&package(&out), store_opts()).unwrap();
    st.bulk(|tx| tx.create_booklet(&record, &Actor::engine("collate")))
        .unwrap();
    drop(st);
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert_eq!(ids(&p), before);
    p.add_scans(&[more], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!(ids(&p), after);
    p.close().unwrap();
    assert_as_stored(&ExamProject::open(&package(&out), "principal:test").unwrap());
}

/// The audit log of the exam in `out` refuses events of type `ty`, as a full disk may stop a run
/// at any of them, until [`accept`].
fn refuse(out: &Path, ty: &str) {
    let c = omr_store::db::open_writer(&package(out).join("project.db")).unwrap();
    c.execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON events WHEN NEW.type = '{ty}' \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;"
    ))
    .unwrap();
}

fn accept(out: &Path) {
    let c = omr_store::db::open_writer(&package(out).join("project.db")).unwrap();
    c.execute_batch("DROP TRIGGER refused;").unwrap();
}

fn events(p: &ExamProject, ty: &str) -> usize {
    let all = p.store().expect("open for writing").events().unwrap();
    all.iter().filter(|e| e.event_type == ty).count()
}

/// Scans added whose run is not saved leave the exam as it was: the store refuses the run part way,
/// or its save stops before the audit log records it (a folder stands where it writes the exam's
/// header first), as a full disk stops them. The exam opens as it was (the store keeps only the
/// intake of the scans), what waits for review can be decided, and the same scans are added once
/// there is room.
/// The run used to stay in the store beside the older exam: its items could not be decided, its
/// scans never be added, and an answer it had read otherwise got the exam refused for good.
#[test]
fn a_run_that_is_not_saved_leaves_the_exam_as_it_was() {
    for part_way in [false, true] {
        let d = tempfile::tempdir().unwrap();
        let (out, mut p) = exam(d.path());
        let booklets = p.session.booklets.len();
        let more = late_sheet(d.path());
        let blocked = package(&out).join("cache").join("session.json.tmp");
        if part_way {
            refuse(&out, "ScoreRunComputed");
        } else {
            std::fs::create_dir(&blocked).unwrap();
        }
        let e = p
            .add_scans(std::slice::from_ref(&more), &options(&out, 2), &|_| {})
            .unwrap_err()
            .to_string();
        let why = if part_way {
            "refused"
        } else {
            "session.json.tmp"
        };
        assert!(e.contains(why), "{e}");
        assert_eq!(p.session.booklets.len(), booklets, "still open: {why}");
        p.close().unwrap();
        if part_way {
            accept(&out);
        } else {
            std::fs::remove_dir(&blocked).unwrap();
        }
        let mut p = ExamProject::open(&package(&out), "principal:test").expect("opens again");
        assert_as_stored(&p);
        assert_eq!(p.session.booklets.len(), booklets, "opened again: {why}");
        assert_eq!(events(&p, "RecognitionRunStarted"), 1, "{why}");
        let mark = p.queue(Some(omr_app::Lane::Marks))[0];
        let (id, decision) = (mark.id, mark.suggestion.clone().expect("a proposal"));
        let accepted = Action::Resolve {
            decision,
            accepted_suggestion: true,
            note: String::new(),
        };
        p.apply(id, accepted).expect("the item can be decided");
        p.add_scans(&[more], &options(&out, 2), &|_| {})
            .expect("the same scans are added");
        assert_eq!(p.session.booklets.len(), booklets + 1, "{why}");
        p.close().unwrap();
        assert_as_stored(&ExamProject::open(&package(&out), "principal:test").unwrap());
    }
}

/// Released results stay the released ones: scans whose run is not saved are not in the exam, nor
/// the release superseded in its log; and a key change whose release the log cannot supersede is
/// not in the exam either. Both left results nobody had released marked as released, for the next
/// upload. Nor is an upload written on a release that could not be saved.
#[test]
fn nothing_goes_out_as_released_that_was_not_released() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    // Student k answers k questions wrong; their numbers are far apart (nothing to review).
    let number = |k: u16| format!("22{:08}", (u32::from(k) + 1) * 13_717_421);
    let sheets = |name: &str, students: std::ops::Range<u16>| {
        for k in students {
            let answers: Vec<Option<u8>> = (0..N)
                .map(|q| Some((key(0, q) + u8::from(q < k)) % 5))
                .collect();
            let m = Marks::new(&answers, &number(k), Some(0));
            let png = png(&sheet(&iau(), &m, 800 + u64::from(k)));
            write(&d.path().join(name), &format!("s{k}.png"), &png);
        }
        d.path().join(name)
    };
    let letters = (0..N).map(|q| char::from(b'A' + key(0, q)).to_string());
    let forms = vec![omr_app::FormKey {
        form: "A".into(),
        answers: letters.collect(),
    }];
    let mut def = legacy_def("Midterm", N, &["A"], KeySource::Provided { forms });
    let row = |k: u16| RosterStudent {
        id: number(k),
        name: format!("Student {k}"),
        name_ar: String::new(),
        section: "101".into(),
        numeric_cell: false,
    };
    def.roster = Some((0..6).map(row).collect());
    def.exam_id = def.derived_exam_id();
    let mut p = grade(&def, &[sheets("day1", 0..4)], &out, 2);
    p.release(None).unwrap();
    let blocked = package(&out).join("cache").join("session.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    p.add_scans(&[sheets("day2", 4..6)], &options(&out, 2), &|_| {})
        .unwrap_err();
    p.close().unwrap();
    std::fs::remove_dir(&blocked).unwrap();
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert!(p.session.released());
    assert_eq!(p.session.booklets.len(), 4);
    assert_eq!(events(&p, "ReleaseSuperseded"), 0);
    refuse(&out, "ReleaseSuperseded");
    let key = p.session.key.clone();
    p.set_key(0, 3, "C").unwrap_err();
    p.close().unwrap_err();
    accept(&out);
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert!(p.session.released());
    assert_eq!(p.session.key, key);
    p.set_key(0, 3, "C").unwrap();
    assert!(!p.session.released());
    // Nothing goes out on a release that is not saved.
    let upload = d.path().join("upload.csv");
    p.judge_flags().unwrap();
    std::fs::create_dir(&blocked).unwrap();
    p.release(None).unwrap_err();
    assert!(p.session.released(), "released, but not saved");
    p.export_blackboard(&upload, None).unwrap_err();
    assert!(!upload.exists());
    std::fs::remove_dir(&blocked).unwrap();
    p.export_blackboard(&upload, None).unwrap();
    drop(p);
    let p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert!(p.session.released());
}

/// An action whose save stops is not in the exam when it opens again, nor anything of it in the
/// store, and it is done again. One the store refuses part way is lost whole, and nothing is
/// saved after it until the exam is opened again. The store used to hold such a decision beside
/// the older exam, which the save of any later action then got refused for good.
#[test]
fn an_action_that_is_not_saved_leaves_the_exam_as_it_was() {
    type Act = fn(&mut ExamProject) -> Result<(), omr_app::AppError>;
    let defer: Act = |p| p.apply(p.queue(None)[0].id, Action::Defer).map(|_| ());
    let acts: [(&str, Act); 5] = [
        ("defer", defer),
        ("mark", |p| resolve(p, Lane::Marks)),
        ("student", |p| resolve(p, Lane::Identity)),
        ("key entry", |p| p.set_key(0, 3, "C")),
        ("undo", |p| p.undo().map(|_| ())),
    ];
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    p.close().unwrap();
    let open = || ExamProject::open(&package(&out), "principal:test").expect("opens again");
    let blocked = package(&out).join("cache").join("session.json.tmp");
    for (name, act) in acts {
        let mut p = open();
        let head = p.store().unwrap().head();
        std::fs::create_dir(&blocked).unwrap();
        act(&mut p).expect_err(name);
        p.close().expect_err(name);
        std::fs::remove_dir(&blocked).unwrap();
        let mut p = open();
        assert_as_stored(&p);
        assert_eq!(p.store().unwrap().head(), head, "{name}");
        act(&mut p).expect(name);
        drop(p);
        assert_as_stored(&open());
    }
    let mut p = open();
    let (head, key) = (p.store().unwrap().head(), p.session.key.clone());
    refuse(&out, "KeyEntryChanged");
    p.set_key(0, 4, "C").unwrap_err();
    let e = defer(&mut p).unwrap_err().to_string();
    assert!(e.contains("an earlier change could not be saved"), "{e}");
    p.close().unwrap_err();
    accept(&out);
    let mut p = open();
    assert_as_stored(&p);
    assert_eq!((p.store().unwrap().head(), &p.session.key), (head, &key));
    // One still waiting to be saved is saved before a run, which would take it along by failing.
    // (The refused saves wrote no file.)
    std::fs::create_dir(&blocked).unwrap();
    resolve(&mut p, Lane::Identity).unwrap_err();
    std::fs::remove_dir(&blocked).unwrap();
    let stopped = options(&out, 2);
    stopped.cancel.cancel();
    p.add_scans(&[d.path().join("scans")], &stopped, &|_| {})
        .unwrap_err();
    p.close().unwrap();
    let mut p = open();
    assert_as_stored(&p);
    // What only the log records is kept at once.
    p.record_reveal("review list", 1).unwrap();
    drop(p);
    assert_eq!(events(&open(), "PersonalDataViewed"), 1);
}

#[test]
fn a_damaged_or_missing_snapshot_is_sys010_with_remediation_never_a_panic() {
    let d = tempfile::tempdir().unwrap();
    let (out, p) = exam(d.path());
    // Indices outside the exam (a booklet 9999) are refused by the structural check.
    let mut s = p.session.clone();
    s.review.items[0].booklet = Some(9999);
    let e = omr_app::audit::validate(&s).unwrap_err().to_string();
    assert!(e.contains("SYS-010") && e.contains("Restore"), "{e}");
    p.close().unwrap();
    // A snapshot the audit log records but the disk lost.
    std::fs::remove_file(session_path(&out)).unwrap();
    let e = err_text(ExamProject::open(&package(&out), "principal:test"));
    assert!(e.contains("SYS-010") && e.contains("missing"), "{e}");
    // An emptied snapshot.
    std::fs::write(session_path(&out), b"").unwrap();
    let e = err_text(ExamProject::open(&package(&out), "principal:test"));
    assert!(e.contains("SYS-011"), "{e}");
}

#[test]
fn undoing_an_identity_decision_keeps_the_store_and_the_exam_equal() {
    let d = tempfile::tempdir().unwrap();
    let (out, mut p) = exam(d.path());
    let it = p
        .queue(None)
        .iter()
        .find(|i| i.kind == ItemKind::Identity)
        .map(|i| (i.id, i.booklet.unwrap()))
        .expect("the not-on-roster sheet is queued");
    let before = p.session.booklets[it.1].identity.student.clone();
    p.apply_with_reason(
        it.0,
        Action::Resolve {
            decision: Decision::Student(student(4)),
            accepted_suggestion: false,
            note: String::new(),
        },
        Some(omr_app::review::ReviewReason::code("ID_CORRECTION")),
    )
    .unwrap();
    p.close().unwrap();
    // The decision reopens (the store's latest decision is the reviewer's)…
    let mut p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert_eq!(
        p.session.booklets[it.1].identity.student.as_deref(),
        Some(student(4).as_str())
    );
    // …and so does its undo (a compensating decision is recorded).
    p.undo().unwrap();
    p.close().unwrap();
    let p = ExamProject::open(&package(&out), "principal:test").unwrap();
    assert_eq!(p.session.booklets[it.1].identity.student, before);
    p.close().unwrap();
}
