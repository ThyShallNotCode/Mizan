//! The `omr` binary with teacher-filled key sheets (spec §10.1, CR-11), synthetic sheets only
//! (the committed blank IAU form with synthetic pencil marks, a synthetic key):
//! - `omr key read` writes `key.csv` (the `--key` layout) and `key_summary.html`; a row that is
//!   not one confidently read option is left empty and the command exits 5 naming it;
//! - `omr grade --key-sheet` holds the run (nothing scored, release refused, `review list`
//!   names the hold) until `omr key confirm`, which publishes the key and scores the exam;
//! - `--answer` decides the rows the key sheet leaves open;
//! - a sheet refused as a key sheet is named with student numbers masked as `review list`
//!   masks them, in its file name and in its grid as read;
//! - key sheets added to a graded exam whose checkpoint this computer cannot keep are said to be
//!   saved, as `add` says it of scans, and the exam holds them.
//!
//! And of a key file: `review resolve --undo` says when the question about a key entry does not
//! open again, as the entry was corrected since.

#[path = "../../omr-app/tests/common/mod.rs"]
mod common;
mod support;

use common::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::Unkeepable;

thread_local! {
    static KEY_DIR: tempfile::TempDir = tempfile::tempdir().unwrap();
}

fn omr(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_omr"))
        .args(args)
        .env("OMR_KEY_DIR", KEY_DIR.with(|d| d.path().to_path_buf()))
        .output()
        .expect("run omr")
}

fn ok(o: &Output) -> String {
    assert!(
        o.status.success(),
        "exit {:?}\nstdout: {}\nstderr: {}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn fails(o: &Output, code: i32) -> (String, String) {
    assert_eq!(
        o.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

const N: u16 = 20;

fn key(v: u16, q: u16) -> u8 {
    ((q * 2 + v * 3) % 5) as u8
}

fn letter(o: u8) -> char {
    char::from(b'A' + o)
}

fn key_sheet(dir: &Path, name: &str, v: u16, marker: char, seed: u64, multi_q3: bool) -> PathBuf {
    let e = iau();
    let mut answers: Vec<Vec<u8>> = (0..N).map(|q| vec![key(v, q)]).collect();
    if multi_q3 {
        answers[2].push((key(v, 2) + 1) % 5);
    }
    let m = Marks {
        answers,
        id: std::iter::repeat_n(vec![marker as u8 - b'0'], 10).collect(),
        version: Some(v as u8),
        ..Marks::default()
    };
    write(dir, name, &png(&sheet(&e, &m, seed)))
}

/// A student's sheet of version `v`, answered like the key, saved under the student's number
/// (an invented one), which it bubbles: a sheet whose grid shows no key-sheet marker.
fn student_sheet(dir: &Path, number: &str, v: u16, seed: u64) -> PathBuf {
    let e = iau();
    let answers: Vec<Option<u8>> = (0..N).map(|q| Some(key(v, q))).collect();
    let m = Marks::new(&answers, number, Some(v as u8));
    write(dir, &format!("{number}.png"), &png(&sheet(&e, &m, seed)))
}

fn students(dir: &Path) -> Vec<PathBuf> {
    let e = iau();
    (0..4u16)
        .map(|k| {
            let v = k % 2;
            let answers: Vec<Option<u8>> = (0..N)
                .map(|q| {
                    if q.is_multiple_of(k + 2) {
                        Some((key(v, q) + 1) % 5)
                    } else {
                        Some(key(v, q))
                    }
                })
                .collect();
            let m = Marks::new(&answers, &format!("22104600{k:02}"), Some(v as u8));
            write(
                dir,
                &format!("s{k}.png"),
                &png(&sheet(&e, &m, 60 + u64::from(k))),
            )
        })
        .collect()
}

fn expected_csv() -> String {
    let mut s = String::from("question,A,B,points\r\n");
    for q in 0..N {
        s.push_str(&format!(
            "{},{},{},1\r\n",
            q + 1,
            letter(key(0, q)),
            letter(key(1, q))
        ));
    }
    s
}

#[test]
fn key_read_writes_the_key_file_and_its_summary() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    let a = key_sheet(&dir, "key-A.png", 0, '0', 3, false);
    let b = key_sheet(&dir, "key-B.png", 1, '9', 4, false);
    let out = tmp.path().join("read");
    let o = ok(&omr(&[
        "key",
        "read",
        p(&a),
        p(&b),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--out",
        p(&out),
    ]));
    assert!(
        o.contains("version A: 1 key sheet(s), 20 questions, 0 row(s) need your decision"),
        "{o}"
    );
    assert_eq!(
        std::fs::read_to_string(out.join("key.csv")).unwrap(),
        expected_csv()
    );
    let html = std::fs::read_to_string(out.join("key_summary.html")).unwrap();
    assert!(html.contains("Version A") && html.contains("Version B"));
    // The key file is usable as it is.
    let def = omr_app::exam::read_key_file(
        &std::fs::read(out.join("key.csv")).unwrap(),
        &["A".into(), "B".into()],
        N,
        5,
    )
    .unwrap();
    assert_eq!(def.0.len(), 2);
    // A multi-mark row: left empty, exit 5 naming the question; a sheet without a marker is
    // refused (exit 5), never a key.
    let m = key_sheet(&dir, "key-multi.png", 0, '0', 5, true);
    let none = key_sheet(&dir, "key-shifted.png", 0, '1', 6, false);
    let out2 = tmp.path().join("read2");
    let (stdout, stderr) = fails(
        &omr(&[
            "key",
            "read",
            p(&m),
            p(&none),
            "--template",
            "iau-ccsit-v1",
            "--questions",
            "20",
            "--forms",
            "A",
            "--out",
            p(&out2),
        ]),
        5,
    );
    assert!(
        stderr.contains("questions 3 need your decision"),
        "{stderr}"
    );
    assert!(
        stdout.contains("NOT USED") && stdout.contains("reads •••••••111;"),
        "{stdout}"
    );
    let csv = std::fs::read_to_string(out2.join("key.csv")).unwrap();
    assert_eq!(csv.lines().nth(3), Some("3,,1"));
}

/// A student's sheet given to `key read`, saved under the student's number (an invented one):
/// it is refused, named by its file and page and by its grid as read, the number masked to its
/// last three digits as `review list` masks it, on the terminal and in the closing error; the
/// marker digits the refusal asks for stay readable.
#[test]
fn key_read_masks_a_student_number_in_a_sheet_it_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let number = "9301234567";
    let s = student_sheet(&tmp.path().join("keys"), number, 0, 7);
    let out = tmp.path().join("read");
    let (stdout, stderr) = fails(
        &omr(&[
            "key",
            "read",
            p(&s),
            "--template",
            "iau-ccsit-v1",
            "--questions",
            "20",
            "--forms",
            "A",
            "--out",
            p(&out),
        ]),
        5,
    );
    assert!(
        !stdout.contains(number) && !stderr.contains(number),
        "a full student number is shown: {stdout}{stderr}"
    );
    let refused = stdout
        .lines()
        .find(|l| l.starts_with("NOT USED:"))
        .unwrap_or_else(|| panic!("the sheet is not named as refused: {stdout}"));
    assert!(
        refused.contains("•••••••567.png page 1:")
            && refused.contains("reads •••••••567;")
            && refused.contains("one marker digit (0 or 9) in every column"),
        "{refused}"
    );
    assert!(
        stderr.contains("•••••••567.png page 1:") && stderr.contains("reads •••••••567;"),
        "{stderr}"
    );
}

/// `key read` of one sheet of a one-version exam into the folder `out`.
fn read_into(out: &Path, sheet: &Path) -> Output {
    omr(&[
        "key",
        "read",
        p(sheet),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--forms",
        "A",
        "--out",
        p(out),
    ])
}

/// A `key read` that reads no key (the one sheet given is a student's, an invented number) writes
/// no key file, and takes away the one an earlier read wrote into the same folder, saying so, so
/// that no key file is left beside a summary that is not its own; the summary names no command
/// that grades with the key file taken away.
#[test]
fn key_read_with_no_key_takes_away_an_older_key_csv() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    let out = tmp.path().join("read");
    ok(&read_into(
        &out,
        &key_sheet(&dir, "key-A.png", 0, '0', 3, false),
    ));
    assert!(out.join("key.csv").is_file());
    let (stdout, _) = fails(
        &read_into(&out, &student_sheet(&dir, "9301234567", 0, 7)),
        5,
    );
    assert!(
        !out.join("key.csv").exists(),
        "the key file of the earlier read was left beside this read's summary"
    );
    assert!(
        stdout.contains(
            "no key.csv: no key sheet could be read (the key.csv of an earlier read is taken away)"
        ),
        "{stdout}"
    );
    let summary = std::fs::read_to_string(out.join("key_summary.html")).unwrap();
    assert!(
        !summary.contains(&out.join("key.csv").display().to_string()),
        "the summary names a key file this read did not write"
    );
}

/// The key file of an earlier read is taken away before `key read` writes anything, and its own
/// after its summary, so that a key file never stands beside a summary that is not its own: a key
/// file that cannot be taken away (a folder stands in its place, as a key file open in Excel
/// stands in the way on Windows) stops the read (exit 8, naming it) before the summary of the
/// earlier read is replaced.
#[test]
fn key_read_never_leaves_a_new_summary_beside_an_older_key_csv() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    let out = tmp.path().join("read");
    ok(&read_into(
        &out,
        &key_sheet(&dir, "key-A.png", 0, '0', 3, false),
    ));
    let summary = std::fs::read(out.join("key_summary.html")).unwrap();
    std::fs::remove_file(out.join("key.csv")).unwrap();
    std::fs::create_dir(out.join("key.csv")).unwrap();
    let (_, stderr) = fails(
        &read_into(&out, &key_sheet(&dir, "key-multi.png", 0, '0', 5, true)),
        8,
    );
    assert!(stderr.contains(p(&out.join("key.csv"))), "{stderr}");
    assert!(
        std::fs::read(out.join("key_summary.html")).unwrap() == summary,
        "a new summary was written beside the key file of an earlier read"
    );
}

/// A `key read` whose summary cannot be written (a folder stands in its place; a full disk stops
/// it the same way) stops (exit 8, naming the summary) and leaves the key file as it was: the key
/// file of an earlier read, taken away first, is put back, and without one no key file is left,
/// as this read's is written only after its summary.
#[test]
fn key_read_whose_summary_cannot_be_written_keeps_the_earlier_key_csv() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    let out = tmp.path().join("read");
    ok(&read_into(
        &out,
        &key_sheet(&dir, "key-A.png", 0, '0', 3, false),
    ));
    let earlier = std::fs::read(out.join("key.csv")).unwrap();
    std::fs::remove_file(out.join("key_summary.html")).unwrap();
    std::fs::create_dir(out.join("key_summary.html")).unwrap();
    // Another key: its question 3 is left empty.
    let other = key_sheet(&dir, "key-multi.png", 0, '0', 5, true);
    let (_, stderr) = fails(&read_into(&out, &other), 8);
    assert!(
        stderr.contains(p(&out.join("key_summary.html"))),
        "{stderr}"
    );
    assert!(
        std::fs::read(out.join("key.csv")).ok() == Some(earlier),
        "the key file of the earlier read was not put back"
    );
    std::fs::remove_file(out.join("key.csv")).unwrap();
    let (_, stderr) = fails(&read_into(&out, &other), 8);
    assert!(
        stderr.contains(p(&out.join("key_summary.html"))),
        "{stderr}"
    );
    assert!(
        !out.join("key.csv").exists(),
        "this read's key file was written beside a summary that is not its own"
    );
}

/// A key file of an earlier read that cannot be put back either (a folder stands where its copy is
/// written) is said on the error stream, named, before the error that stopped the read.
#[test]
fn key_read_says_when_the_earlier_key_csv_cannot_be_put_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("keys");
    let out = tmp.path().join("read");
    ok(&read_into(
        &out,
        &key_sheet(&dir, "key-A.png", 0, '0', 3, false),
    ));
    std::fs::remove_file(out.join("key_summary.html")).unwrap();
    std::fs::create_dir(out.join("key_summary.html")).unwrap();
    std::fs::create_dir(out.join("key.csv.tmp")).unwrap();
    let (_, stderr) = fails(
        &read_into(&out, &key_sheet(&dir, "key-multi.png", 0, '0', 5, true)),
        8,
    );
    let said = stderr.find(&format!(
        "omr: {}: the key file of an earlier read was taken away and could not be put back (",
        p(&out.join("key.csv"))
    ));
    let cause = stderr.find(p(&out.join("key_summary.html")));
    assert!(
        said.zip(cause).is_some_and(|(s, c)| s < c),
        "the key file is not said before the error: {stderr}"
    );
    assert!(
        stderr.contains("). Fix the cause below, then run this read again\n"),
        "{stderr}"
    );
    assert!(!out.join("key.csv").exists());
}

/// A student's sheet named as a key sheet, saved under the student's number (an invented one),
/// in an exam whose ID scheme takes any ten digits: `grade`, `key summary` and a `key confirm`
/// refused while that sheet holds the run name it with the number masked to its last three
/// digits, in the file name and in the grid as read, on either stream; the notes that neither
/// marker is used in the stack name each marker readably.
#[test]
fn grade_summary_and_confirm_mask_a_student_number_in_a_key_sheet_they_refuse() {
    let tmp = tempfile::tempdir().unwrap();
    let st = students(&tmp.path().join("scans"));
    let keys = tmp.path().join("keys");
    let a = key_sheet(&keys, "key-A.png", 0, '0', 13, false);
    let b = key_sheet(&keys, "key-B.png", 1, '9', 14, false);
    let number = "9301234567";
    let s = student_sheet(&keys, number, 0, 15);
    let out = tmp.path().join("exam");
    let mut args = vec!["grade"];
    args.extend(st.iter().map(|x| p(x)));
    args.extend([
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--id-scheme",
        "digits:10",
        "--key-sheet",
        p(&a),
        "--key-sheet",
        p(&b),
        "--key-sheet",
        p(&s),
        "--out",
        p(&out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]);
    // Both streams: what the terminal shows and what a log keeps.
    let shown = |o: &Output| format!("{}{}", ok(o), String::from_utf8_lossy(&o.stderr));
    let refused = |text: &str| {
        assert!(
            !text.contains(number),
            "a full student number is shown: {text}"
        );
        let line = text
            .lines()
            .find(|l| l.contains("NOT USED:"))
            .unwrap_or_else(|| panic!("the sheet is not named as refused: {text}"));
        assert!(
            line.contains("•••••••567.png page 1:") && line.contains("reads •••••••567;"),
            "{line}"
        );
    };
    let g = shown(&omr(&args));
    refused(&g);
    let notes: Vec<&str> = g
        .lines()
        .filter(|l| l.contains("is not used in the stack"))
        .collect();
    assert_eq!(notes.len(), 2, "{g}");
    for (n, marker) in notes.iter().zip(["marker 0", "marker 9"]) {
        assert!(n.contains(marker) && !n.contains('•'), "{n}");
    }
    refused(&shown(&omr(&["key", "summary", "--project", p(&out)])));
    // Both versions confirmed, the refused sheet still holds the run: confirming again is
    // refused, naming it.
    ok(&omr(&["key", "confirm", "--project", p(&out)]));
    let (_, e) = fails(&omr(&["key", "confirm", "--project", p(&out)]), 6);
    assert!(!e.contains(number), "a full student number is shown: {e}");
    assert!(
        e.contains("•••••••567.png page 1:") && e.contains("reads •••••••567;"),
        "{e}"
    );
}

#[test]
fn grade_with_key_sheets_is_held_until_the_instructor_confirms() {
    let tmp = tempfile::tempdir().unwrap();
    let scans = tmp.path().join("scans");
    let st = students(&scans);
    let keys = tmp.path().join("keys");
    let a = key_sheet(&keys, "key-A.png", 0, '0', 13, true);
    let b = key_sheet(&keys, "key-B.png", 1, '9', 14, false);
    let out = tmp.path().join("exam");
    let mut args = vec!["grade"];
    args.extend(st.iter().map(|s| p(s)));
    args.extend([
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--key-sheet",
        p(&a),
        "--key-sheet",
        p(&b),
        "--out",
        p(&out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]);
    let o = ok(&omr(&args));
    assert!(
        o.contains("key sheets: 2 (2 named, 0 found in the stack)"),
        "{o}"
    );
    assert!(
        o.contains(
            "version A: 20 questions, NOT CONFIRMED; 1 row(s) need your decision (questions 3)"
        ),
        "{o}"
    );
    assert!(o.contains("omr key confirm"), "{o}");
    assert!(out.join("key_sheet_summary.html").exists());
    assert!(
        !out.join("results.csv").exists(),
        "nothing scored before confirmation"
    );
    // Release refused; the review list names the hold.
    let (_, e) = fails(&omr(&["release", "--project", p(&out)]), 6);
    assert!(e.contains("SCO-003"), "{e}");
    let l = ok(&omr(&["review", "list", "--project", p(&out)]));
    assert!(l.contains("HOLD SCO-003 BLOCKER"), "{l}");
    // Confirming without deciding question 3 is refused, naming it.
    let (_, e) = fails(&omr(&["key", "confirm", "--project", p(&out)]), 6);
    assert!(e.contains("version A question 3"), "{e}");
    // A key entry cannot be changed around the unconfirmed key.
    fails(
        &omr(&[
            "key",
            "set",
            "--project",
            p(&out),
            "--question",
            "3",
            "--answer",
            "B",
        ]),
        6,
    );
    let q3 = format!("A:3={}", letter(key(0, 2)));
    let c = ok(&omr(&[
        "key",
        "confirm",
        "--project",
        p(&out),
        "--answer",
        &q3,
        "--operator",
        "principal:dr-a",
    ]));
    assert!(c.contains("confirmed the key of version(s) A, B"), "{c}");
    assert!(c.contains("key version 1 published"), "{c}");
    assert_eq!(
        std::fs::read_to_string(out.join("key.csv")).unwrap(),
        expected_csv()
    );
    assert!(out.join("results.csv").exists());
    let again = fails(&omr(&["key", "confirm", "--project", p(&out)]), 6).1;
    assert!(again.contains("already confirmed"), "{again}");
}

/// C7: key sheets read after grading take the audited path. `omr key read` says it is only a
/// preview; `omr key replace --from-key-sheets` adds the sheets to the graded exam (their
/// originals stored with the scans), holds it, and `omr key confirm` publishes the key with the
/// key sheets as its source.
#[test]
fn key_sheets_added_to_a_graded_exam_are_stored_held_and_confirmed() {
    let tmp = tempfile::tempdir().unwrap();
    let scans = tmp.path().join("scans");
    let st = students(&scans);
    let keys = tmp.path().join("keys");
    let a = key_sheet(&keys, "key-A.png", 0, '0', 13, false);
    let b = key_sheet(&keys, "key-B.png", 1, '9', 14, false);
    let preview = ok(&omr(&[
        "key",
        "read",
        p(&a),
        p(&b),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--out",
        p(&tmp.path().join("preview")),
    ]));
    assert!(
        preview.contains("not an audited confirmation") && preview.contains("--from-key-sheets"),
        "{preview}"
    );
    let out = tmp.path().join("exam");
    let mut args = vec!["grade"];
    args.extend(st.iter().map(|s| p(s)));
    args.extend([
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--infer-key",
        "--out",
        p(&out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]);
    ok(&omr(&args));
    let r = ok(&omr(&[
        "key",
        "replace",
        "--project",
        p(&out),
        "--from-key-sheets",
        p(&a),
        p(&b),
    ]));
    assert!(r.contains("key-sheet file(s) added"), "{r}");
    assert!(
        r.contains("key sheets: 2 (2 named, 0 found in the stack)"),
        "{r}"
    );
    assert!(r.contains("omr key confirm"), "{r}");
    let (_, e) = fails(&omr(&["release", "--project", p(&out)]), 6);
    assert!(e.contains("SCO-003"), "{e}");
    ok(&omr(&["key", "confirm", "--project", p(&out)]));
    // The key in force is the key sheets' (every row, as the synthetic key).
    let key_csv = std::fs::read_to_string(out.join("key.csv")).unwrap();
    for line in expected_csv().lines().skip(1) {
        assert!(key_csv.contains(line), "{line} in {key_csv}");
    }
    // The project records the key sheets as the key's source, with their scans.
    let summary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["key"], "key sheets, confirmed");
    assert_eq!(summary["key_sheets"], 2);
    // Neither file is a student any more.
    assert_eq!(summary["booklets"], 4);
}

/// Key sheets added to a graded exam while this computer cannot keep the exam's checkpoint
/// outside the exam folder: the run is saved whole before the checkpoint is kept, so `key replace
/// --from-key-sheets` fails (exit 4) saying, as `add` says it of scans, what was added and saved,
/// so that the key sheets are not added a second time, that the result files were not written,
/// and how to write them once the cause, said below it, is fixed. Then the exam is the one the
/// run saved: the key sheets added again are refused (exit 6), the key they hold waiting for its
/// confirmation, and nothing is said to be saved; the exam holds them, and once they are
/// confirmed their key is in force.
#[test]
fn key_sheets_added_whose_checkpoint_cannot_be_kept_are_said_to_be_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let st = students(&tmp.path().join("scans"));
    let keys = tmp.path().join("keys");
    let a = key_sheet(&keys, "key-A.png", 0, '0', 13, false);
    let b = key_sheet(&keys, "key-B.png", 1, '9', 14, false);
    let out = tmp.path().join("exam");
    let mut args = vec!["grade"];
    args.extend(st.iter().map(|s| p(s)));
    args.extend([
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--infer-key",
        "--out",
        p(&out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]);
    ok(&omr(&args));
    let replace = [
        "key",
        "replace",
        "--project",
        p(&out),
        "--from-key-sheets",
        p(&a),
        p(&b),
        "--quiet",
    ];
    let Some(unkeepable) = Unkeepable::new(&KEY_DIR.with(|k| k.path().to_path_buf())) else {
        return;
    };
    let o = omr(&replace);
    drop(unkeepable);
    let (_, err) = fails(&o, 4);
    let said: Vec<&str> = err.lines().collect();
    assert_eq!(said.len(), 2, "{err}");
    assert!(
        said[0].starts_with("omr: the key sheets are added and saved as batch-2 (booklets 4 → 4, ")
            && said[0].ends_with(&format!(
                "), but the result files were not written. Fix the cause below, then run: omr \
                 export --project {}",
                omr_app::export::shell_arg(&out)
            )),
        "{err}"
    );
    assert!(
        said[1].starts_with(
            "omr: project store: the key sheets were added and saved, but this computer's copy of \
             the exam's checkpoint was not kept: cannot keep the checkpoint in "
        ),
        "{err}"
    );
    let (_, again) = fails(&omr(&replace), 6);
    assert!(
        again.lines().count() == 1
            && again.starts_with("omr: review: the key read from the key sheets is not confirmed"),
        "{again}"
    );
    ok(&omr(&["export", "--project", p(&out)]));
    let s = ok(&omr(&["key", "summary", "--project", p(&out)]));
    assert!(
        s.contains("key sheets: 2 (2 named, 0 found in the stack)"),
        "{s}"
    );
    ok(&omr(&["key", "confirm", "--project", p(&out)]));
    let key_csv = std::fs::read_to_string(out.join("key.csv")).unwrap();
    for line in expected_csv().lines().skip(1) {
        assert!(key_csv.contains(line), "{line} in {key_csv}");
    }
}

/// Grades the four student sheets with a key sheet of each version (every row read) into `out`:
/// the run is held until the key is confirmed. Returns what `grade` printed.
fn graded_with_key_sheets(tmp: &Path, out: &Path) -> String {
    let st = students(&tmp.join("scans"));
    let keys = tmp.join("keys");
    let a = key_sheet(&keys, "key-A.png", 0, '0', 13, false);
    let b = key_sheet(&keys, "key-B.png", 1, '9', 14, false);
    let mut args = vec!["grade"];
    args.extend(st.iter().map(|s| p(s)));
    args.extend([
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--key-sheet",
        p(&a),
        "--key-sheet",
        p(&b),
        "--out",
        p(out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]);
    ok(&omr(&args))
}

/// Runs a printed command line as pasted into the system's shell (Command Prompt on Windows,
/// `sh` elsewhere), with this build's `omr` first on the search path.
fn pasted(line: &str) -> Output {
    let bin = Path::new(env!("CARGO_BIN_EXE_omr")).parent().unwrap();
    let path = std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    #[cfg(windows)]
    let mut shell = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.arg("/C").raw_arg(line);
        c
    };
    #[cfg(not(windows))]
    let mut shell = {
        let mut c = Command::new("sh");
        c.arg("-c").arg(line);
        c
    };
    shell
        .env("PATH", path)
        .env("OMR_KEY_DIR", KEY_DIR.with(|d| d.path().to_path_buf()))
        .output()
        .expect("run the shell")
}

/// An exam kept in a folder with a space in its name (`OMR Exams`): the key summary page shows
/// the confirming command with the folder as one argument, quoted for the system's shell, so the
/// command confirms the key when it is run as printed; `grade` prints the same command.
#[test]
fn the_confirm_command_runs_as_printed_for_a_folder_with_a_space() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("OMR Exams").join("cs211");
    let g = graded_with_key_sheets(tmp.path(), &out);
    let html = std::fs::read_to_string(out.join("key_sheet_summary.html")).unwrap();
    let shown = html
        .split_once("<code>omr key confirm --project")
        .and_then(|(_, rest)| rest.split_once("</code>"))
        .map(|(folder, _)| format!("omr key confirm --project{folder}"))
        .expect("the page shows the confirming command")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let c = ok(&pasted(&shown));
    assert!(c.contains("confirmed the key of version(s) A, B"), "{c}");
    assert!(
        g.lines().any(|l| l.ends_with(&shown)),
        "grade prints another command than the page's `{shown}`: {g}"
    );
}

/// The name given with `--operator` is recorded as the desktop app records it: trimmed, inner
/// spaces collapsed, as `principal:<name>`. A name the audit log cannot hold is refused as a
/// usage error (exit 2) before the exam is opened: the key stays unconfirmed.
#[test]
fn the_acting_name_is_recorded_as_the_desktop_app_records_it() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("exam");
    graded_with_key_sheets(tmp.path(), &out);
    let confirm = |name: &str| omr(&["key", "confirm", "--project", p(&out), "--operator", name]);
    let summary = || ok(&omr(&["key", "summary", "--project", p(&out)]));
    let (_, e) = fails(&confirm("Huda: A"), 2);
    assert!(e.contains("--operator: a name cannot hold a colon"), "{e}");
    let s = summary();
    assert!(
        s.contains("version A: 20 questions, every row read; NOT CONFIRMED"),
        "{s}"
    );
    let c = ok(&confirm("  Huda   A "));
    assert!(c.contains("confirmed by principal:Huda A)"), "{c}");
    let s = summary();
    assert!(
        s.contains("version A: 20 questions, confirmed by principal:Huda A at "),
        "{s}"
    );
}

/// An answer that names no version, while versions A and B wait for confirmation, is a usage
/// mistake (exit 2) that names the versions waiting and how to name one.
#[test]
fn an_answer_without_its_version_names_the_versions_that_wait() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("exam");
    graded_with_key_sheets(tmp.path(), &out);
    let answer = ["key", "confirm", "--project", p(&out), "--answer", "3=B"];
    let (_, e) = fails(&omr(&answer), 2);
    assert!(
        e.contains(
            "omr: --answer 3=B: versions A and B wait for confirmation; name one (A:3=B) or \
             pass --version A"
        ),
        "{e}"
    );
}

/// Once every version is confirmed, an answer is refused as the confirmation is: the key is
/// already confirmed (exit 6), and `omr key set` corrects one entry.
#[test]
fn an_answer_once_the_key_is_confirmed_is_refused_as_already_confirmed() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("exam");
    graded_with_key_sheets(tmp.path(), &out);
    ok(&omr(&["key", "confirm", "--project", p(&out)]));
    let answer = ["key", "confirm", "--project", p(&out), "--answer", "3=B"];
    let (_, e) = fails(&omr(&answer), 6);
    assert!(
        e.contains("already confirmed") && e.contains("omr key set"),
        "{e}"
    );
}

/// The decision to keep a key is undone after `key set` has corrected that entry: the question does
/// not come back, and the command says so. It said that the item was re-opened.
#[test]
fn undoing_a_decision_about_a_key_that_has_changed_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    // The key is A everywhere; the stronger half of 30 students answers question 1 with B.
    let scans = tmp.path().join("scans");
    let e = iau();
    for k in 0..30u16 {
        let answer = |q: u16| match q {
            0 => u8::from(k >= 15),
            _ => 2 * u8::from(30 * q > N * k),
        };
        let answers: Vec<Option<u8>> = (0..N).map(|q| Some(answer(q))).collect();
        let m = Marks::new(&answers, &format!("22104700{k:02}"), Some(0));
        let img = png(&sheet(&e, &m, 700 + u64::from(k)));
        write(&scans, &format!("s{k:02}.png"), &img);
    }
    let file = tmp.path().join("key.csv");
    let rows: String = (1..=N).map(|q| format!("{q},A\n")).collect();
    std::fs::write(&file, format!("question,A\n{rows}")).unwrap();
    let out = tmp.path().join("exam");
    let of = |command: &[&str], rest: &[&str]| {
        let mut args = command.to_vec();
        args.extend(["--project", p(&out)]);
        args.extend(rest);
        ok(&omr(&args))
    };
    ok(&omr(&[
        "grade",
        p(&scans),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "20",
        "--forms",
        "A",
        "--key",
        p(&file),
        "--out",
        p(&out),
        "--snapshot-time",
        "2026-10-17T12:00:00Z",
        "--quiet",
    ]));
    let open: serde_json::Value =
        serde_json::from_str(&of(&["review", "list"], &["--json"])).unwrap();
    let asked = open["lanes"]["Scoring"].as_array().unwrap();
    assert_eq!((asked.len(), &asked[0]["code"]), (1, &"SCO-001".into()));
    let id = asked[0]["id"].to_string();
    let keep = ["--item", &id, "--decision", "ack", "--no-export"];
    let why = ["--reason", "ADJUDICATION", "--note", "checked"];
    of(&["review", "resolve"], &[&keep[..], &why[..]].concat());
    of(&["key", "set"], &["--question", "1", "--answer", "B"]);
    let said = of(&["review", "resolve"], &["--undo"]);
    let closed = format!("the key has changed since, so item {id} is not open now");
    assert!(said.contains(&closed), "{said}");
}
