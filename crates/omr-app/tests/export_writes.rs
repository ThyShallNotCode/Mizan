//! Exports are written whole or not at all (§16.3), proven on synthetic IAU sheets only: an
//! export that stops part way, at a file it cannot write or at a workbook another program holds
//! open, replaces none of the files an earlier export wrote and leaves no copy behind; review
//! crops and a signed report stop the same way, naming what is in the way, and a report that
//! fails takes away the folders made for it. A file of the exam's own folder that cannot be read
//! is named, in words.

mod common;

use common::*;
use omr_app::{ExamProject, KeySource};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const N: u16 = 12;

/// Three sheets with invented student numbers.
fn scans(dir: &Path) -> PathBuf {
    let e = iau();
    let out = dir.join("scans");
    for k in 0..3u16 {
        let answers: Vec<Option<u8>> = (0..N).map(|q| Some(((q + k) % 5) as u8)).collect();
        let m = Marks::new(&answers, &format!("91000000{k:02}"), Some(0));
        write(
            &out,
            &format!("s{k}.png"),
            &png(&sheet(&e, &m, 70 + u64::from(k))),
        );
    }
    out
}

/// An exam graded into `out` with its exports written there, and the names of the files an
/// export writes, in the order it writes them (`manifest.json` last).
fn graded(dir: &Path) -> (ExamProject, PathBuf, Vec<String>) {
    let input = scans(dir);
    let out = dir.join("out");
    let def = legacy_def("Quiz", N, &["A"], KeySource::Inferred);
    let mut p = grade(&def, &[input], &out, 2);
    let names = p.export(&out).unwrap().files;
    assert!(names.len() > 3, "{names:?}");
    (p, out, names)
}

/// The files directly in `dir` (not its folders), with what each holds.
fn files_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|f| f.is_file())
        .map(|f| {
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&f).unwrap())
        })
        .collect()
}

/// The files of `dir` that are not as `before` found them: replaced, added or gone.
fn changed_since(before: &BTreeMap<String, Vec<u8>>, dir: &Path) -> Vec<String> {
    let now = files_in(dir);
    let names: BTreeSet<&String> = before.keys().chain(now.keys()).collect();
    names
        .into_iter()
        .filter(|n| before.get(*n) != now.get(*n))
        .cloned()
        .collect()
}

/// An export that stops at a file it cannot write (a folder stands where that file and its new
/// contents go, as a full disk stops a write part way) replaces none of the files written
/// before, not even those it got to first, and leaves no copy behind; the error names the file.
#[test]
fn an_export_that_stops_part_way_leaves_the_exports_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let (mut p, out, names) = graded(dir.path());
    // the first file as an earlier export left it, so that replacing it shows
    std::fs::write(out.join(&names[0]), b"written by an earlier export").unwrap();
    let stop = &names[names.len() - 2];
    std::fs::remove_file(out.join(stop)).unwrap();
    std::fs::create_dir(out.join(stop)).unwrap();
    std::fs::create_dir(out.join(format!("{stop}.tmp"))).unwrap();
    let before = files_in(&out);
    let e = p.export(&out).unwrap_err();
    assert_eq!(e.exit_code(), 8, "{e}");
    assert!(
        e.to_string()
            .contains(&format!("{stop} could not be written (")),
        "{e}"
    );
    let changed = changed_since(&before, &out);
    assert!(
        changed.is_empty(),
        "the export that stopped replaced or left these files: {changed:?}"
    );
}

/// The review crops leave the exam as its exports do, whole or not at all: crops that stop at a
/// file they cannot write (a folder stands where that file's new contents go) put none of their
/// files in place, and the error names what is in the way by its path, in words, not the file
/// itself, which the folder does not hold.
#[test]
fn review_crops_that_stop_part_way_name_what_is_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let (mut p, _, _) = graded(dir.path());
    let ids: Vec<u64> = p.queue(None).iter().map(|i| i.id).collect();
    let crops = dir.path().join("crops");
    // manifest.json, written after every crop
    let copy = crops.join("manifest.json.tmp");
    std::fs::create_dir_all(&copy).unwrap();
    let e = p.export_crops(&crops, &ids).unwrap_err();
    let text = e.to_string();
    assert_eq!(e.exit_code(), 8, "{text}");
    assert!(
        text.starts_with(&format!("i/o: {}: ", copy.display())),
        "{text}"
    );
    assert!(!text.contains("(os error"), "{text}");
    let left: Vec<String> = files_in(&crops).into_keys().collect();
    assert!(
        left.is_empty(),
        "the crops that stopped left these files: {left:?}"
    );
}

/// A Restricted report with a signed manifest, as the parallel run with Remark writes its own,
/// stops the same way: none of its files is put in place, and the error names what is in the
/// way, not the file itself.
#[test]
fn a_signed_report_that_stops_part_way_names_what_is_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let (p, _, _) = graded(dir.path());
    let report = dir.path().join("report");
    let files: Vec<(String, Vec<u8>)> = ["first.csv", "second.csv"]
        .into_iter()
        .map(|name| (name.to_string(), b"question,answer\r\n".to_vec()))
        .collect();
    let copy = report.join("second.csv.tmp");
    std::fs::create_dir_all(&copy).unwrap();
    let e =
        omr_app::export::write_signed(&p, &report, "Quiz report", "report", &files).unwrap_err();
    let text = e.to_string();
    assert_eq!(e.exit_code(), 8, "{text}");
    assert!(
        text.starts_with(&format!("i/o: {}: ", copy.display())),
        "{text}"
    );
    assert!(!text.contains("(os error"), "{text}");
    let left: Vec<String> = files_in(&report).into_keys().collect();
    assert!(
        left.is_empty(),
        "the report that stopped left these files: {left:?}"
    );
}

/// A signed report that fails takes away the folders made for it, so that nothing is left to
/// tidy up, and leaves a folder that was there before, also when it is named through a folder
/// not there yet (`gone/..`). Here one of its files cannot be written: its name is longer than
/// any disk takes.
#[test]
fn a_signed_report_that_fails_takes_away_the_folder_it_made() {
    let dir = tempfile::tempdir().unwrap();
    let (p, _, _) = graded(dir.path());
    let files: Vec<(String, Vec<u8>)> =
        ["first.csv".to_string(), format!("{}.csv", "x".repeat(300))]
            .into_iter()
            .map(|name| (name, b"question,answer\r\n".to_vec()))
            .collect();
    let there = dir.path().join("there");
    std::fs::create_dir(&there).unwrap();
    let through = dir.path().join("gone").join("..").join("there");
    for report in [
        dir.path().join("new").join("report"),
        there.clone(),
        through,
    ] {
        let e = omr_app::export::write_signed(&p, &report, "Quiz report", "report", &files)
            .unwrap_err();
        assert_eq!(e.exit_code(), 8, "{}: {e}", report.display());
    }
    assert!(
        !dir.path().join("new").exists(),
        "the report left the folders it made"
    );
    assert!(
        there.is_dir(),
        "the report took away a folder it did not make"
    );
}

/// A file of the exam's own folder that cannot be read is named, in words: the snapshot of the
/// pages, which adding scans writes again, held where it cannot be taken away or read (a folder
/// stands in its place) stops the save naming that file, never with the system's error number.
/// It is still a file error, and the exam opens again once the folder is gone.
#[test]
fn a_snapshot_file_that_cannot_be_read_is_named_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let (mut p, out, _) = graded(dir.path());
    let pages = p.root().unwrap().join("cache").join("pages.json");
    std::fs::remove_file(&pages).unwrap();
    std::fs::create_dir(&pages).unwrap();
    // the same scans again: nothing is added, and the snapshot is written again
    let e = p
        .add_scans(&[dir.path().join("scans")], &options(&out, 2), &|_| {})
        .unwrap_err();
    let text = e.to_string();
    assert_eq!(e.exit_code(), 8, "{text}");
    assert!(
        text.starts_with(&format!("i/o: {}: ", pages.display())),
        "{text}"
    );
    assert!(!text.contains("(os error"), "{text}");
    let package = p.root().unwrap();
    drop(p);
    std::fs::remove_dir(&pages).unwrap();
    ExamProject::open(&package, "principal:test").expect("the exam opens again");
}

/// On Windows a workbook open in Excel cannot be replaced (Excel lets other programs read it,
/// not write or delete it). The export finds that before it replaces any file, so the files of
/// the earlier export stay as they were, and says to close it; once it is closed the export is
/// written.
#[cfg(windows)]
#[test]
fn a_workbook_open_in_another_program_stops_the_export_before_a_file_is_replaced() {
    use std::os::windows::fs::OpenOptionsExt;
    /// Others may read the file, and only read it.
    const FILE_SHARE_READ: u32 = 0x1;
    let dir = tempfile::tempdir().unwrap();
    let (mut p, out, names) = graded(dir.path());
    std::fs::write(out.join(&names[0]), b"written by an earlier export").unwrap();
    let book = names
        .iter()
        .find(|n| n.ends_with(".xlsx"))
        .expect("a workbook");
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(out.join(book))
        .unwrap();
    let before = files_in(&out);
    let e = p.export(&out).unwrap_err();
    let text = e.to_string();
    assert_eq!(e.exit_code(), 8, "{text}");
    assert!(
        text.contains(&format!("{book} could not be written ("))
            && text.ends_with("; if it is open in another program, such as Excel, close it"),
        "{text}"
    );
    let changed = changed_since(&before, &out);
    assert!(
        changed.is_empty(),
        "the export that stopped replaced or left these files: {changed:?}"
    );
    drop(open);
    p.export(&out).unwrap();
    assert_ne!(
        std::fs::read(out.join(&names[0])).unwrap(),
        b"written by an earlier export"
    );
}

/// On Windows a workbook of an earlier export held open in another program cannot be removed
/// either. The export after the real key, which removes the inferred key's files, finds that
/// before it replaces any file, so the earlier export stays as it was, and says to close it;
/// once it is closed the export is written and the workbook removed.
#[cfg(windows)]
#[test]
fn an_earlier_workbook_open_in_another_program_stops_the_export_before_a_file_is_replaced() {
    use std::os::windows::fs::OpenOptionsExt;
    /// Others may read the file, and only read it.
    const FILE_SHARE_READ: u32 = 0x1;
    let dir = tempfile::tempdir().unwrap();
    let (mut p, out, names) = graded(dir.path());
    let book = "results-INFERRED.xlsx";
    assert!(names.iter().any(|n| n == book), "{names:?}");
    let def = &p.session.definition;
    let key: String = (1..=N).map(|q| format!("{q},a\r\n")).collect();
    let (forms, points) = omr_app::exam::read_key_file(
        format!("question,A\r\n{key}").as_bytes(),
        &def.forms,
        def.questions,
        def.options,
    )
    .unwrap();
    p.replace_key(forms, points, None).unwrap();
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(out.join(book))
        .unwrap();
    let before = files_in(&out);
    let e = p.export(&out).unwrap_err();
    let text = e.to_string();
    assert_eq!(e.exit_code(), 8, "{text}");
    assert!(
        text.contains(&format!(
            "{book}, written by an earlier export, could not be removed ("
        )) && text.ends_with("; if it is open in another program, such as Excel, close it"),
        "{text}"
    );
    let changed = changed_since(&before, &out);
    assert!(
        changed.is_empty(),
        "the export that stopped replaced or left these files: {changed:?}"
    );
    drop(open);
    let sum = p.export(&out).unwrap();
    assert!(sum.removed.iter().any(|n| n == book), "{:?}", sum.removed);
    assert!(!out.join(book).exists());
    assert!(out.join("results.xlsx").exists());
}
