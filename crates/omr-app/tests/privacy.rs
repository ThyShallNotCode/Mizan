//! Restricted data at rest and on its way out (PDPL; §14.2, §16.3, §19.3), proven on
//! synthetic IAU sheets only:
//! - SYS-015: a project or an export inside a sync folder is refused, with what to do, and an
//!   export refused there makes no folder there, also when named through a folder not there yet;
//!   on Windows the refusal names the sync folder as people see it, without `\\?\` (SEC-05);
//! - the package and every export are private to the user: folders 0700, files 0600 (SEC-07);
//! - review crops leave the project as a Restricted export with a signed manifest and an
//!   `ExportCreated` event; text shown outside the exports masks student numbers, and showing
//!   them in full is recorded (SEC-09).

mod common;

use common::*;
use omr_app::{ExamProject, KeySource, RosterStudent};
use std::path::Path;

const N: u16 = 12;

fn student(k: u16) -> String {
    format!("22105678{k:02}")
}

fn def() -> omr_app::ExamDefinition {
    let mut d = legacy_def("Quiz", N, &["A"], KeySource::Inferred);
    d.roster = Some(
        (0..3)
            .map(|k| RosterStudent {
                id: student(k),
                name: format!("Student {k}"),
                name_ar: String::new(),
                section: "1".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    d.validate().unwrap();
    d
}

fn scans(dir: &Path) -> std::path::PathBuf {
    let e = iau();
    let out = dir.join("scans");
    for k in 0..3u16 {
        let answers: Vec<Option<u8>> = (0..N).map(|q| Some(((q + k) % 5) as u8)).collect();
        // Sheet 2 carries a stray ID digit: an identity item with a student suggestion.
        let id = if k == 2 {
            "2210567899".to_string()
        } else {
            student(k)
        };
        let m = Marks::new(&answers, &id, Some(0));
        write(
            &out,
            &format!("s{k}.png"),
            &png(&sheet(&e, &m, 40 + u64::from(k))),
        );
    }
    out
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn sync_folders_are_refused_for_projects_and_exports() {
    let d = tempfile::tempdir().unwrap();
    let input = scans(d.path());
    let sync = d.path().join("Dropbox");
    std::fs::create_dir_all(sync.join(".dropbox")).unwrap();
    let r = ExamProject::grade(
        &def(),
        std::slice::from_ref(&input),
        &options(&sync.join("exam"), 2),
        &|_| {},
    );
    let e = r.unwrap_err();
    let t = e.to_string();
    assert!(t.contains("SYS-015") && t.contains("local folder"), "{t}");
    assert!(!sync.join("exam").join("project.omrproj").exists());
    // A project in a safe place cannot export into the sync folder either.
    let mut p = grade(&def(), &[input], &d.path().join("out"), 2);
    let e = p.export(&sync.join("results")).unwrap_err().to_string();
    assert!(e.contains("SYS-015"), "{e}");
    assert!(!sync.join("results").join("results-INFERRED.csv").exists());
    p.close().unwrap();
}

/// An export refused in a sync folder makes nothing there: the folder it is asked to write to is
/// checked before it is made, for the exports, the review crops and a signed report alike, and
/// by the destination check itself, which the command line's other outputs use alone.
#[test]
fn an_export_refused_in_a_sync_folder_makes_no_folder_there() {
    let d = tempfile::tempdir().unwrap();
    let input = scans(d.path());
    // a sync client's marker, as the location check's own tests fake one
    let sync = d.path().join("sync");
    std::fs::create_dir(&sync).unwrap();
    std::fs::write(sync.join(".sync_1234.db"), b"").unwrap();
    let mut p = grade(&def(), &[input], &d.path().join("out"), 2);
    let new = sync.join("new");
    let e = p.export(&new.join("results")).unwrap_err().to_string();
    assert!(e.contains("SYS-015"), "{e}");
    let ids: Vec<u64> = p.queue(None).iter().map(|i| i.id).collect();
    let e = p
        .export_crops(&new.join("crops"), &ids)
        .unwrap_err()
        .to_string();
    assert!(e.contains("SYS-015"), "{e}");
    let files = [("report.csv".to_string(), b"question,answer\r\n".to_vec())];
    let e = omr_app::export::write_signed(&p, &new.join("report"), "Quiz report", "report", &files)
        .unwrap_err()
        .to_string();
    assert!(e.contains("SYS-015"), "{e}");
    let e = omr_app::keys::export_dir(&new.join("out"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("SYS-015"), "{e}");
    let made: Vec<&str> = ["results", "crops", "report", "out"]
        .into_iter()
        .filter(|f| new.join(f).exists())
        .collect();
    assert!(
        made.is_empty() && !new.exists(),
        "the refused exports made these folders in the sync folder: {made:?}"
    );
    p.close().unwrap();
}

/// A destination named through a folder that is not there yet and back out of it (`gone/..`) is
/// checked where it will be once made: in a sync folder it is refused, and nothing is made.
#[test]
fn an_export_named_through_a_folder_not_there_yet_is_checked_where_it_will_be() {
    let d = tempfile::tempdir().unwrap();
    // a sync client's marker, as the location check's own tests fake one
    let sync = d.path().join("sync");
    std::fs::create_dir(&sync).unwrap();
    std::fs::write(sync.join(".sync_1234.db"), b"").unwrap();
    let out = d.path().join("gone").join("..").join("sync").join("new");
    let e = omr_app::keys::export_dir(&out)
        .expect_err("a destination in a sync folder")
        .to_string();
    assert!(e.contains("SYS-015"), "{e}");
    assert!(
        !d.path().join("gone").exists() && !sync.join("new").exists(),
        "the refused destination made folders"
    );
}

/// On Windows the check reads a folder by its canonical path, which starts with `\\?\`; the
/// refusal names the sync folder as people see it (`C:\…`), for a folder that is there and for
/// one not made yet.
#[cfg(windows)]
#[test]
fn a_refusal_names_the_sync_folder_as_people_see_it() {
    let d = tempfile::tempdir().unwrap();
    let sync = d.path().join("Dropbox");
    std::fs::create_dir_all(sync.join(".dropbox")).unwrap();
    // the folder's full name as the check reads it, without the prefix: the temp folder can be
    // given by a short name (`RUNNER~1`) that the check reads in full
    let real = std::fs::canonicalize(&sync).unwrap();
    let seen = real.to_str().unwrap().strip_prefix(r"\\?\").unwrap();
    for dir in [sync.clone(), sync.join("results")] {
        let e = omr_app::keys::export_dir(&dir)
            .expect_err("a folder in a sync folder")
            .to_string();
        assert!(
            e.contains(&format!("sync-client marker .dropbox in {seen}; ")),
            "{e}"
        );
        assert!(!e.contains(r"\\?\"), "{e}");
    }
}

#[cfg(unix)]
#[test]
fn the_package_and_every_export_are_private_to_the_user() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    let p = grade(&def(), &[scans(d.path())], &out, 2);
    p.close().unwrap();
    let pkg = out.join("project.omrproj");
    assert_eq!(mode(&pkg), 0o700);
    assert_eq!(mode(&out), 0o700, "the export folder the app created");
    assert_eq!(mode(&pkg.join("cache")), 0o700);
    assert_eq!(mode(&pkg.join("cache").join("session.json")), 0o600);
    for f in std::fs::read_dir(&out).unwrap() {
        let f = f.unwrap().path();
        if f.is_file() {
            assert_eq!(mode(&f), 0o600, "{}", f.display());
        }
    }
    // An export into an existing, wider folder still writes private files.
    let shared = d.path().join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let mut p = ExamProject::open(&pkg, "principal:test").unwrap();
    p.export(&shared).unwrap();
    assert_eq!(mode(&shared.join("manifest.json")), 0o600);
    p.close().unwrap();
}

#[test]
fn review_crops_are_an_audited_restricted_export() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    let mut p = grade(&def(), &[scans(d.path())], &out, 2);
    let ids: Vec<u64> = p.queue(None).iter().map(|i| i.id).collect();
    assert!(!ids.is_empty());
    let crops = d.path().join("crops");
    let s = p.export_crops(&crops, &ids).unwrap();
    assert!(s.files.iter().any(|f| f.ends_with(".png")));
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(crops.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(m["purpose"], "review-crops");
    assert_eq!(m["pii"], true);
    assert!(
        m["classification"]
            .as_str()
            .unwrap()
            .starts_with("Restricted")
    );
    assert!(m["signature"]["value"].is_string());
    #[cfg(unix)]
    for f in &s.files {
        assert_eq!(mode(&crops.join(f)), 0o600, "{f}");
    }
    let exports = p
        .store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .filter(|e| e.event_type == "ExportCreated" && e.payload["purpose"] == "review-crops")
        .count();
    assert_eq!(exports, 1);
    // A reveal of personal data outside the exports is recorded (purpose and count only).
    p.record_reveal("review-list", ids.len()).unwrap();
    let ev = p.store().unwrap().events().unwrap().pop().unwrap();
    assert_eq!(ev.event_type, "PersonalDataViewed");
    assert!(!ev.payload.to_string().contains("22105678"));
    p.close().unwrap();
}

#[test]
fn student_numbers_are_masked_outside_the_exports() {
    use omr_app::export::{mask_json, mask_numbers};
    assert_eq!(
        mask_numbers("suggest student 2210567801"),
        "suggest student •••••••801"
    );
    assert_eq!(mask_numbers("Q12 page 3 of 2026"), "Q12 page 3 of 2026");
    let mut v = serde_json::json!({
        "booklet": "bk-0000000000000001",
        "suggestion": "student 2210567801",
        "history": [{"decision": {"Student": "2210567802"}}],
    });
    mask_json(&mut v);
    let t = v.to_string();
    assert!(
        !t.contains("2210567801") && !t.contains("2210567802"),
        "{t}"
    );
    assert_eq!(v["booklet"], "bk-0000000000000001");
}
