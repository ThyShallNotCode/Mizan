//! Adversarial verification of the whole pipeline (synthetic data only: the committed blank IAU
//! form with synthetic pencil marks, and `omr-sim` own forms). Every hostile input must give
//! its Appendix A code, never a panic and never a silent wrong score:
//! - broken files: zero-byte, truncated, encrypted, mislabelled, or one this user may not read
//!   (CAP-001, each naming its file and what to do; why an earlier version could not read one is
//!   said in words too, also once the exam is graded again; one given twice, in a folder named
//!   twice, is two pages, each with an ID of its own); a multi-page TIFF gives every sheet, a
//!   damaged one the rest as CAP-001;
//! - the `._` companions a Mac writes beside the scans it copies into a folder, and the trash
//!   and system folders of a USB stick (`.Trashes`, `$RECYCLE.BIN`, `.AppleDouble`), are no
//!   input: left out unread, nothing held or queued;
//! - pages turned 90/180/270° (image files and PDF `/Rotate`) read upright; mirrored ones and
//!   pages that are not this exam's sheet, or of a form it does not declare, or cannot be read
//!   are held (REG-001/REG-003/IDN-002);
//! - scan resolution: 150 (CAP-002 WARN), 300 and 400 dpi read; below 100 dpi refused (CAP-002
//!   ERROR);
//! - rescans and duplicated pages: COL-003 when the marks agree, IDN-005 when they differ,
//!   CAP-011 for a byte-identical file;
//! - every bubble filled, no marks at all; keys with a void and an any-of entry;
//! - a review action, a key change and undo, an appended batch and undo, a group decision
//!   refused part way: all rescore (incremental = full rebuild) and stay audited;
//! - determinism with all of the above across thread counts and input orders;
//! - a 500-page PDF: memory bounded and throughput held (`#[ignore]`, release).

mod common;

use common::*;
use omr_app::model::{PageStatus, ResponseStatus, Session};
use omr_app::review::{Lane, ReviewReason};
use omr_app::{
    Action, Decision, ExamDefinition, ExamProject, FormKey, IdSchemeChoice, ItemKind, ItemState,
    KeySource, ReviewItem, RosterStudent, TemplateChoice,
};
use omr_forms::legacy::LegacyField;
use omr_forms::{ExamKey, Template, TemplateSpec};
use omr_imaging::GrayImage;
use omr_model::{CancelMode, ExamId, Response, Severity};
use omr_scoring::AssessmentStatus;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const N: u16 = 29;

fn key(v: u16, q: u16) -> u8 {
    ((q * 3 + v) % 5) as u8
}

/// Sheet `k`'s answers: wrong on every (k + 2)-th question, blank on a few.
fn answers(k: u16) -> Vec<Option<u8>> {
    let v = k % 2;
    (0..N)
        .map(|q| {
            if (q + k) % 11 == 7 {
                None
            } else if q.is_multiple_of(k + 2) {
                Some((key(v, q) + 1) % 5)
            } else {
                Some(key(v, q))
            }
        })
        .collect()
}

fn student(k: u16) -> String {
    format!("22103458{k:02}")
}

fn marks(k: u16) -> Marks {
    Marks::new(&answers(k), &student(k), Some((k % 2) as u8))
}

/// Sheet `k` at 200 dpi.
fn page(k: u16) -> GrayImage {
    sheet(&iau(), &marks(k), 300 + u64::from(k))
}

/// The hand count of sheet `k` under the provided key.
fn hand(k: u16) -> String {
    (0..N)
        .filter(|&q| answers(k)[usize::from(q)] == Some(key(k % 2, q)))
        .count()
        .to_string()
}

fn provided_key() -> KeySource {
    KeySource::Provided {
        forms: (0..2u16)
            .map(|v| FormKey {
                form: ["A", "B"][usize::from(v)].into(),
                answers: (0..N)
                    .map(|q| char::from(b'A' + key(v, q)).to_string())
                    .collect(),
            })
            .collect(),
    }
}

fn definition() -> ExamDefinition {
    legacy_def("Adversarial", N, &["A", "B"], provided_key())
}

/// The sheet number of booklet `bi` (files are named `<anything>-s<k>…`).
fn sheet_no(p: &ExamProject, bi: usize) -> u16 {
    let name = source_of(p, bi);
    let at = name.find("-s").expect("sheet number in the file name") + 2;
    name[at..at + 2].parse().unwrap()
}

/// (status, raw) of booklet `bi`.
fn result(p: &ExamProject, bi: usize) -> (AssessmentStatus, String) {
    let sc = p.scoring.as_ref().unwrap();
    let r = &sc.run.as_ref().unwrap().students[sc.row_of[bi].expect("scored")];
    (r.status, r.raw.to_string())
}

/// Every booklet's auto-accepted answers are the sheet's truth, and every booklet read without
/// review scores its hand count.
fn check_scores(p: &ExamProject) {
    for bi in 0..p.session.booklets.len() {
        let k = sheet_no(p, bi);
        let b = &p.session.booklets[bi];
        // (The read is masked when the number is national-ID shaped; the student is not.)
        assert_eq!(b.student(), Some(student(k).as_str()), "sheet {k}");
        for (q, qs) in b.questions.iter().enumerate() {
            if qs.status == ResponseStatus::Auto {
                let truth = answers(k)[q].map_or(Response::Blank, Response::Single);
                assert_eq!(qs.current, truth, "sheet {k} q{}: silent error", q + 1);
            }
        }
        if b.questions.iter().all(|q| q.status == ResponseStatus::Auto) {
            assert_eq!(
                result(p, bi),
                (AssessmentStatus::Scored, hand(k)),
                "sheet {k}"
            );
        }
    }
}

/// The page read from file `name` (the first one when the file has several).
fn page_of<'a>(p: &'a ExamProject, name: &str) -> &'a omr_app::model::PageState {
    let s = &p.session;
    s.pages
        .iter()
        .find(|pg| s.sources[pg.source].name.split(" (unreadable").next() == Some(name))
        .unwrap_or_else(|| panic!("no page from {name}"))
}

/// Page-level codes of the page read from file `name`.
fn codes_of(p: &ExamProject, name: &str) -> Vec<(String, Severity)> {
    let pg = page_of(p, name);
    pg.read
        .iter()
        .flat_map(|r| r.exceptions.iter())
        .chain(pg.refusal.iter())
        .map(|e| (e.code.clone(), e.severity))
        .collect()
}

/// The open Capture-lane item of the page read from file `name`.
fn capture_item<'a>(p: &'a ExamProject, name: &str) -> &'a omr_app::ReviewItem {
    let s = &p.session;
    p.queue(Some(Lane::Capture))
        .into_iter()
        .find(|i| {
            i.page.is_some_and(|pg| {
                s.sources[s.pages[pg].source]
                    .name
                    .split(" (unreadable")
                    .next()
                    == Some(name)
            })
        })
        .unwrap_or_else(|| panic!("{name}: no Capture item"))
}

/// The incremental scoring state equals a full rebuild from the session (A4 invariant).
fn incremental_equals_rebuild(p: &ExamProject) {
    let full = omr_app::score::Scoring::build(&p.session).unwrap().unwrap();
    let rows = |r: &omr_scoring::ScoreRun| -> Vec<String> {
        r.students
            .iter()
            .map(|s| format!("{:?} {} {:?}", s.status, s.raw, s.student))
            .collect()
    };
    assert_eq!(
        rows(p.scoring.as_ref().unwrap().run.as_ref().unwrap()),
        rows(full.run.as_ref().unwrap())
    );
}

/// `pdf` with an `/Encrypt` dictionary whose user password is not empty: the file opens only
/// with a password.
fn encrypted(pdf: &[u8]) -> Vec<u8> {
    let at = pdf.windows(7).rposition(|w| w == b"trailer").unwrap();
    let trailer = String::from_utf8(pdf[at..].to_vec()).unwrap().replace(
        "/Root 1 0 R >>",
        "/Root 1 0 R /Encrypt << /Filter /Standard /V 1 /R 2 \
         /O <0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20> \
         /U <2122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f40> /P -4 >> \
         /ID [<00112233445566778899aabbccddeeff><00112233445566778899aabbccddeeff>] >>",
    );
    let mut out = pdf[..at].to_vec();
    out.extend_from_slice(trailer.as_bytes());
    out
}

/// A minimal multi-page TIFF (8-bit gray, uncompressed, one strip per page).
fn tiff(pages: &[GrayImage]) -> Vec<u8> {
    let mut out = b"II*\0\0\0\0\0".to_vec();
    let mut link = 4usize;
    for img in pages {
        let data = out.len();
        out.extend_from_slice(img.as_raw());
        if out.len() % 2 == 1 {
            out.push(0);
        }
        let ifd = out.len();
        out[link..link + 4].copy_from_slice(&(ifd as u32).to_le_bytes());
        let tags: [(u16, u16, u32); 8] = [
            (256, 4, img.width() as u32),
            (257, 4, img.height() as u32),
            (258, 3, 8),
            (259, 3, 1),
            (262, 3, 1),
            (273, 4, data as u32),
            (278, 4, img.height() as u32),
            (279, 4, (img.width() * img.height()) as u32),
        ];
        out.extend_from_slice(&(tags.len() as u16).to_le_bytes());
        for (tag, ty, v) in tags {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&ty.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            if ty == 3 {
                out.extend_from_slice(&(v as u16).to_le_bytes());
                out.extend_from_slice(&[0, 0]);
            } else {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        link = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    out
}

fn to_gray(i: &image::GrayImage) -> GrayImage {
    GrayImage::from_raw(i.width() as usize, i.height() as usize, i.as_raw().clone()).unwrap()
}

fn rng(seed: u64) -> rand_chacha::ChaCha8Rng {
    <rand_chacha::ChaCha8Rng as rand::SeedableRng>::seed_from_u64(seed)
}

#[test]
fn broken_files_are_cap001_naming_the_file_and_the_fix() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    let pdf1 = pdf(&[PdfImage::jpeg(&page(1), 200.0)]);
    write(&scans, "a-s01.pdf", &pdf1);
    // Three different empty files: three lost scans, never "duplicates" of each other.
    for name in ["empty.pdf", "empty.jpg", "empty.png"] {
        write(&scans, name, b"");
    }
    write(&scans, "cut.pdf", &pdf1[..pdf1.len() / 2]);
    // A JPEG cut anywhere, even just before its end-of-image marker, is never decoded: the
    // decoder would fill the missing rows with gray.
    let j = jpeg(&page(2), 85);
    for (name, cut) in [
        ("cut-30.jpg", j.len() * 3 / 10),
        ("cut-90.jpg", j.len() * 9 / 10),
        ("cut-end.jpg", j.len() - 2),
    ] {
        write(&scans, name, &j[..cut]);
    }
    let p3 = png(&page(3));
    write(&scans, "cut.png", &p3[..p3.len() * 9 / 10]);
    write(&scans, "locked.pdf", &encrypted(&pdf1));
    write(
        &scans,
        "pdf-named.jpg",
        &pdf(&[PdfImage::jpeg(&page(4), 200.0)]),
    );
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    // The two good sheets are graded exactly.
    assert_eq!(p.session.booklets.len(), 2);
    check_scores(&p);
    let cases = [
        ("empty.pdf", "zero-byte"),
        ("empty.jpg", "zero-byte"),
        ("empty.png", "zero-byte"),
        ("cut.pdf", "cut short"),
        ("cut-30.jpg", "truncated JPEG"),
        ("cut-90.jpg", "truncated JPEG"),
        ("cut-end.jpg", "truncated JPEG"),
        ("cut.png", "end of file"),
        ("locked.pdf", "password"),
        ("pdf-named.jpg", "unsupported image"),
    ];
    for (name, why) in cases {
        assert_eq!(page_of(&p, name).status, PageStatus::Refused, "{name}");
        assert_eq!(
            codes_of(&p, name),
            vec![("CAP-001".to_string(), Severity::Blocker)],
            "{name}"
        );
        let it = capture_item(&p, name);
        assert!(it.detail.starts_with(name), "{name}: {}", it.detail);
        assert!(it.detail.contains(why), "{name}: {}", it.detail);
        assert!(
            it.detail.contains("rescan"),
            "{name}: no remedy: {}",
            it.detail
        );
    }
    assert_eq!(p.queue(Some(Lane::Capture)).len(), cases.len());
    assert!(p.session.release_blocked().is_some());
    p.store().unwrap().verify().unwrap();
}

/// A folder named twice gives its files twice: a sheet's second copy adds nothing (CAP-011), and
/// a scan that could not be read is a page each time, with an ID of its own, so that each is
/// acknowledged on its own and then nothing holds the release.
#[test]
fn a_scan_that_could_not_be_read_given_twice_is_two_pages_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    write(&scans, "lost.png", b"");
    let mut p = grade(
        &definition(),
        &[scans.clone(), scans],
        &dir.path().join("out"),
        2,
    );
    // The sheet once, graded exactly.
    assert_eq!(p.session.booklets.len(), 1);
    check_scores(&p);
    let lost: Vec<&str> = p
        .session
        .pages
        .iter()
        .filter(|g| g.status == PageStatus::Refused)
        .map(|g| g.page_id.as_str())
        .collect();
    assert_eq!(lost.len(), 2);
    assert_ne!(lost[0], lost[1]);
    for _ in 0..2 {
        let id = capture_item(&p, "lost.png").id;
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
    assert_eq!(p.session.release_blocked(), None);
    p.store().unwrap().verify().unwrap();
}

/// Takes away the right to read file `f` until dropped: every permission on Unix, a deny entry
/// for everyone on Windows. `None` where the file can be read even so (as root).
struct Locked(PathBuf);

impl Locked {
    fn new(f: &Path) -> Option<Self> {
        let locked = Locked(f.to_path_buf());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        #[cfg(windows)]
        icacls(f, &["/deny", "*S-1-1-0:(RD)"]);
        std::fs::read(f).is_err().then_some(locked)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o644));
        }
        #[cfg(windows)]
        icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
    }
}

/// Changes the access rights of a file with the system's own tool.
#[cfg(windows)]
fn icacls(f: &Path, args: &[&str]) {
    let _ = std::process::Command::new("icacls")
        .arg(f)
        .args(args)
        .output();
}

/// A scan this user may not read (its permissions, a share's access rights) is CAP-001 naming
/// the file, why in words and what to do, and the exam's list of its scans says why the same
/// way, never in the system's words with its error number ("Access is denied. (os error 5)").
/// Named as a key sheet, it stops the run, said the same way.
#[test]
fn a_scan_this_user_may_not_read_is_said_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    let refused = write(&scans, "refused.png", &png(&page(1)));
    let Some(_locked) = Locked::new(&refused) else {
        eprintln!("skipped: this user reads a file even without the right to (root)");
        return;
    };
    let p = grade(
        &definition(),
        std::slice::from_ref(&scans),
        &dir.path().join("out"),
        2,
    );
    assert_eq!(p.session.booklets.len(), 1);
    let why = "Mizan is not allowed to use it";
    assert_eq!(
        capture_item(&p, "refused.png").detail,
        format!(
            "refused.png: {why}; this page is not graded, the rest of the batch is; {}",
            omr_app::ingest::REMEDY_FILE
        )
    );
    assert_eq!(
        p.session.sources[page_of(&p, "refused.png").source].name,
        format!("refused.png (unreadable: {why})")
    );
    let e = ExamProject::grade_with_key_sheets(
        &definition(),
        &[],
        std::slice::from_ref(&refused),
        &options(&dir.path().join("keyed"), 2),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(e.exit_code(), 3, "{e}");
    assert_eq!(
        e.to_string(),
        format!(
            "input: key sheet {}: {why}; check the path or rescan the key sheet",
            omr_app::export::mask_numbers(&refused.display().to_string())
        )
    );
}

/// Why a scan could not be read, as an earlier version kept it beside the file's name: all that
/// a file error said then, the system's words with the error's number ("Access is denied. (os
/// error 5)").
fn older_words(code: i32) -> String {
    std::io::Error::from_raw_os_error(code).to_string()
}

/// Scans an earlier version could not read: each file's name, why as that version kept it, and
/// why as it is said now. A file this user may not read; the same as that version kept it once
/// it graded the exam again, the closing bracket of the number cut; a file that was not there;
/// another system's words (an exam graded on another computer), which lose only the number; and
/// a reason that ends in a bracket of its own, which stays.
fn older_reasons() -> Vec<(&'static str, String, String)> {
    let denied = older_words(if cfg!(windows) { 5 } else { 13 });
    let (other, other_words) = if cfg!(windows) {
        ("Permission denied (os error 13)", "Permission denied")
    } else {
        ("Access is denied. (os error 5)", "Access is denied")
    };
    let own = "the scanner's share went away (it was unplugged)";
    let allowed = "Mizan is not allowed to use it";
    vec![
        ("denied.png", denied.clone(), allowed.into()),
        (
            "cut.png",
            denied.strip_suffix(')').unwrap().into(),
            allowed.into(),
        ),
        ("gone.png", older_words(2), "no such file or folder".into()),
        ("elsewhere.png", other.into(), other_words.into()),
        ("own.png", own.into(), own.into()),
    ]
}

/// An exam of one sheet graded by an earlier version, which could not read the scans of
/// `reasons` and kept why as it said it ([`older_reasons`]), opened again.
fn graded_by_an_earlier_version(out: &Path, reasons: &[(&str, String, String)]) -> ExamProject {
    let sheet = omr_app::ingest::SourceFile::from_bytes(Path::new("a-s00.png"), png(&page(0)));
    let mut sources = vec![Ok(sheet.unwrap())];
    for (name, older, _) in reasons {
        sources.push(Err((PathBuf::from(name), older.clone())));
    }
    let pool = omr_app::pipeline::pool(2).unwrap();
    let t0 = std::time::Instant::now();
    let g = omr_app::pipeline::grade_sources(
        &definition(),
        sources,
        &options(out, 2),
        &pool,
        t0,
        &|_| {},
    );
    let mut p = ExamProject::from_graded(g.unwrap());
    p.save().unwrap();
    let root = p.root().unwrap();
    p.close().unwrap();
    let p = ExamProject::open(&root, "principal:test").unwrap();
    for (name, older, _) in reasons {
        assert_eq!(
            p.session.sources[page_of(&p, name).source].name,
            format!("{name} (unreadable: {older})")
        );
    }
    p
}

/// An exam graded by an earlier version keeps why a scan could not be read as that version said
/// it ([`older_reasons`]). Graded again, with a scan added or a roster given, the page's note cut
/// the closing bracket of the error's number ("denied.png: Access is denied. (os error 5; this
/// page is not graded, …"). It says why in words, as a scan that cannot be read is said now, its
/// brackets whole, and the exam's list of its scans keeps it so.
#[test]
fn a_scan_an_earlier_version_could_not_read_is_said_in_words_when_graded_again() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let reasons = older_reasons();
    let mut p = graded_by_an_earlier_version(&out, &reasons);
    let said_in_words = |p: &ExamProject| {
        for it in p.queue(Some(Lane::Capture)) {
            let d = &it.detail;
            assert!(!d.contains("(os error"), "{d}");
            assert_eq!(d.matches('(').count(), d.matches(')').count(), "{d}");
        }
        for (name, _, words) in &reasons {
            assert_eq!(
                capture_item(p, name).detail,
                format!(
                    "{name}: {words}; this page is not graded, the rest of the batch is; {}",
                    omr_app::ingest::REMEDY_FILE
                )
            );
            assert_eq!(
                p.session.sources[page_of(p, name).source].name,
                format!("{name} (unreadable: {words})")
            );
        }
    };
    let day2 = dir.path().join("day2");
    write(&day2, "a-s01.png", &png(&page(1)));
    p.add_scans(&[day2], &options(&out, 2), &|_| {}).unwrap();
    said_in_words(&p);
    let roster: Vec<RosterStudent> = (0..2)
        .map(|k| RosterStudent {
            id: student(k),
            name: format!("Student {k}"),
            name_ar: String::new(),
            section: "101".into(),
            numeric_cell: false,
        })
        .collect();
    p.set_roster(roster, &options(&out, 2), &|_| {}).unwrap();
    said_in_words(&p);
}

/// The same exam before it is graded again: where Review names the file of a page (its Source
/// line) and in the review list, why the scan could not be read is said in words already, as
/// the exam keeps it once graded again.
#[test]
fn a_scan_an_earlier_version_could_not_read_is_named_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let reasons = older_reasons();
    let p = graded_by_an_earlier_version(&dir.path().join("out"), &reasons);
    let listed = omr_app::export::review_json(&p);
    let sources: Vec<&str> = listed["lanes"][Lane::Capture.label()]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["source"].as_str())
        .collect();
    for (name, _, words) in &reasons {
        let named = format!("{name} (unreadable: {words})");
        let notice = p
            .review_item_vm(capture_item(&p, name).id)
            .expect("the item")
            .notice
            .expect("a notice");
        assert!(
            notice
                .lines
                .contains(&("Source".into(), format!("{named} p.1"))),
            "{:?}",
            notice.lines
        );
        assert!(sources.contains(&named.as_str()), "{sources:?}");
    }
}

/// A page that was not read, as Review shows it: its status was the program's name for it
/// ("Refused"), its detail said "page quarantined" and acknowledging it sent it to a "rescan
/// pull list". The status and the detail say in words that the page is not graded, and what
/// acknowledging does names the window's own Add to rescan list.
#[test]
fn a_page_that_was_not_read_is_said_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    write(&scans, "broken.pdf", b"");
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    let it = capture_item(&p, "broken.pdf");
    let notice = p
        .review_item_vm(it.id)
        .expect("the item")
        .notice
        .expect("a notice");
    let line = |k: &str| {
        notice
            .lines
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("no {k} line: {:?}", notice.lines))
    };
    let status = line("Status");
    for st in [
        PageStatus::Read,
        PageStatus::Refused,
        PageStatus::Unattributed,
        PageStatus::Duplicate,
        PageStatus::Blank,
        PageStatus::KeySheet,
    ] {
        assert_ne!(status, format!("{st:?}"));
    }
    assert!(status.starts_with("not graded"), "{status}");
    let detail = line("Detail");
    assert!(detail.contains("zero-byte"), "{detail}");
    assert!(
        detail.contains("not graded") && !detail.contains("quarantine"),
        "{detail}"
    );
    assert!(
        notice.consequence.contains("Add to rescan list")
            && !notice.consequence.contains("pull list"),
        "{}",
        notice.consequence
    );
}

/// Scans copied by a Mac to a USB stick or a network share come with a `._` companion beside
/// each file and folder: a few bytes of Mac metadata whose names end like the scans'. They are
/// no input: only the scans are read and graded, and nothing is held or queued for them.
#[test]
fn the_companions_a_mac_writes_beside_copied_scans_are_left_out() {
    // the start of an AppleDouble header: magic number, version, filler
    let companion: &[u8] = b"\x00\x05\x16\x07\x00\x02\x00\x00Mac OS X        ";
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    let scan = pdf(&[PdfImage::jpeg(&page(1), 200.0)]);
    write(&scans, "a-s01.pdf", &scan);
    write(&scans, "._a-s01.pdf", companion);
    write(&scans, "._day2", companion);
    write(&scans.join("day2"), "a-s02.png", &png(&page(2)));
    write(&scans.join("day2"), "._a-s02.png", companion);
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    let mut read: Vec<&str> = p.session.sources.iter().map(|s| s.name.as_str()).collect();
    read.sort_unstable();
    assert_eq!(read, ["a-s01.pdf", "a-s02.png"]);
    assert_eq!(p.session.pages.len(), 2);
    assert_eq!(p.session.booklets.len(), 2);
    check_scores(&p);
    assert!(p.queue(Some(Lane::Capture)).is_empty());
    assert!(p.session.release_blocked().is_none());
}

/// The root of a USB stick holds the folders a system keeps there. A Mac moves a deleted file to
/// `.Trashes/<uid>/` under its own name (readable on a FAT or exFAT stick, unlike on a Mac's own
/// disks); Windows moves it to `$RECYCLE.BIN\<SID>\` as a `$R` copy beside a `$I` record of a few
/// bytes; a network share keeps Mac metadata in `.AppleDouble/` under each file's name. Grading
/// the stick's root reads only the scan: a deleted sheet is never graded, a deleted copy never
/// taken for the original (CAP-011), and nothing is held or queued.
#[test]
fn the_trash_and_system_folders_of_a_stick_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path().join("stick");
    let scan = pdf(&[PdfImage::jpeg(&page(1), 200.0)]);
    write(&stick, "a-s01.pdf", &scan);
    let trash = stick.join(".Trashes").join("501");
    write(&trash, "a-s01.pdf", &scan);
    write(&trash, "a-s02.png", &png(&page(2)));
    // the start of a `$I` record: its version
    let bin = stick.join("$RECYCLE.BIN").join("S-1-5-21-1");
    write(&bin, "$I1A2B3C.pdf", b"\x02\0\0\0\0\0\0\0");
    // the start of an AppleDouble header: magic number, version, filler
    let header = b"\x00\x05\x16\x07\x00\x02\x00\x00Mac OS X        ";
    write(&stick.join(".AppleDouble"), "a-s01.pdf", header);
    let p = grade(&definition(), &[stick], &dir.path().join("out"), 2);
    let read: Vec<&str> = p.session.sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(read, ["a-s01.pdf"]);
    assert_eq!(p.session.pages.len(), 1);
    assert_eq!(p.session.booklets.len(), 1);
    check_scores(&p);
    assert!(p.queue(Some(Lane::Capture)).is_empty());
    assert!(p.session.release_blocked().is_none());
}

#[test]
fn every_page_of_a_multi_page_tiff_is_graded_and_a_damaged_rest_is_cap001() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    let pages: Vec<GrayImage> = (0..3).map(page).collect();
    let t = tiff(&pages);
    write(&scans, "batch.tif", &t);
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.pages.len(), 3);
    assert_eq!(p.session.booklets.len(), 3);
    for bi in 0..3 {
        let st = p.session.booklets[bi].student().map(str::to_string);
        let k = (0..3)
            .find(|&k| Some(student(k)) == st)
            .expect("one of the three sheets");
        assert_eq!(result(&p, bi), (AssessmentStatus::Scored, hand(k)));
    }
    assert!(p.session.release_blocked().is_none());

    // The page chain cut inside the third page's directory: two sheets graded, the rest of the
    // file one CAP-001 page that says what was lost.
    let tp = omr_imaging::tiff_pages(&t).unwrap();
    let damaged = dir.path().join("damaged");
    write(&damaged, "batch.tif", &t[..tp.offsets[2] as usize + 6]);
    let p = grade(&definition(), &[damaged], &dir.path().join("out2"), 2);
    assert_eq!(p.session.booklets.len(), 2);
    let it = capture_item(&p, "batch.tif");
    assert_eq!(
        (it.code.as_str(), it.severity),
        ("CAP-001", Severity::Blocker)
    );
    assert!(it.detail.contains("after page 2"), "{}", it.detail);
}

/// `pdf` (from `common::pdf`) with `/Rotate deg` on every page and its cross-reference table
/// rebuilt.
fn rotated(pdf: &[u8], deg: u32) -> Vec<u8> {
    let body = &pdf[..pdf.windows(5).rposition(|w| w == b"xref\n").unwrap()];
    let mut out = Vec::with_capacity(pdf.len() + 64);
    let needle = b"/Type /Page /Parent";
    let mut i = 0;
    while let Some(k) = body[i..].windows(needle.len()).position(|w| w == needle) {
        out.extend_from_slice(&body[i..i + k]);
        out.extend_from_slice(format!("/Type /Page /Rotate {deg} /Parent").as_bytes());
        i += k + needle.len();
    }
    out.extend_from_slice(&body[i..]);
    let mut offsets = Vec::new();
    for n in 1.. {
        let tag = format!("\n{n} 0 obj\n");
        match out.windows(tag.len()).position(|w| w == tag.as_bytes()) {
            Some(at) => offsets.push(at + 1),
            None => break,
        }
    }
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

#[test]
fn turned_pages_read_upright_and_mirrored_ones_are_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    // A scanner PDF whose pages carry /Rotate (upright images shown turned), and image files
    // turned 90°, 180° and 270°.
    for (k, deg) in [(0u16, 90u32), (1, 180), (2, 270)] {
        let img = page(k).rotated_quarter(((4 - deg / 90) % 4) as u8);
        write(
            &scans,
            &format!("a-s{k:02}-rotate{deg}.pdf"),
            &rotated(&pdf(&[PdfImage::jpeg(&img, 200.0)]), deg),
        );
    }
    for k in 3..6u16 {
        let turned = page(k).rotated_quarter((k - 2) as u8);
        write(&scans, &format!("b-s{k:02}-turned.png"), &png(&turned));
    }
    // Mirrored (a sheet scanned through the back light) and flipped top to bottom.
    let m = page(6);
    let (w, h) = (m.width(), m.height());
    let mirrored = GrayImage::from_fn(w, h, |x, y| m.get(w - 1 - x, y));
    let flipped = GrayImage::from_fn(w, h, |x, y| m.get(x, h - 1 - y));
    write(&scans, "mirrored.png", &png(&mirrored));
    write(&scans, "flipped.png", &png(&flipped));
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.booklets.len(), 6);
    check_scores(&p);
    for b in &p.session.booklets {
        assert!(b.questions.iter().all(|q| q.status == ResponseStatus::Auto));
    }
    for name in ["mirrored.png", "flipped.png"] {
        let pg = page_of(&p, name);
        assert_eq!(
            (pg.status, pg.booklet),
            (PageStatus::Unattributed, None),
            "{name}"
        );
        let it = p
            .queue(None)
            .into_iter()
            .find(|i| {
                i.page
                    .is_some_and(|x| p.session.pages[x].page_id == pg.page_id)
            })
            .unwrap_or_else(|| panic!("{name}: not queued"));
        assert!(it.severity >= Severity::Error, "{name}: {}", it.code);
        assert!(it.detail.starts_with(name), "{}", it.detail);
    }
}

#[test]
fn pages_that_are_not_this_exams_sheet_are_held_never_graded() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    let good = page(0);
    write(&scans, "a-s00.png", &png(&good));
    let (w, h) = (good.width(), good.height());
    let mut noise = omr_imaging::SplitMix64::new(9);
    write(
        &scans,
        "noise.png",
        &png(&GrayImage::from_fn(w, h, |_, _| {
            (noise.next_u64() % 256) as u8
        })),
    );
    write(&scans, "black.png", &png(&blank_page(w, h, 3).inverted()));
    let letter = GrayImage::from_fn(1654, 2339, |x, y| {
        let text = (y / 30) % 2 == 0 && (x / 9) % 3 != 0;
        if text && (150..1500).contains(&x) && (200..2100).contains(&y) {
            40
        } else {
            245
        }
    });
    write(&scans, "letter.png", &png(&letter));
    // Every bubble of the sheet filled: the rings registration needs are gone.
    let e = iau();
    let all: Vec<usize> = (0..e.template().bubbles().len()).collect();
    write(&scans, "all-filled.png", &png(&render(&e, &all, 2)));
    // A generated (own-form) sheet in this legacy exam.
    let t = Template::build(own_spec()).unwrap();
    let key = ExamKey::from_bytes(OWN_KEY);
    let sim = omr_sim::Simulator::new(&t, &key, 200);
    let mut r = rng(3);
    let s = omr_sim::SheetScript::random(&t, 1, 9, None, &omr_sim::MarkRates::clean(), &mut r);
    let own = sim
        .simulate(&s, omr_sim::Profile::Standard, &mut r)
        .unwrap();
    write(&scans, "own-form.png", &png(&to_gray(&own[0].image)));
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.booklets.len(), 1);
    check_scores(&p);
    for name in [
        "noise.png",
        "black.png",
        "letter.png",
        "all-filled.png",
        "own-form.png",
    ] {
        assert_eq!(page_of(&p, name).status, PageStatus::Unattributed, "{name}");
        let it = capture_item(&p, name);
        assert!(
            matches!(it.code.as_str(), "REG-001" | "IDN-002") && it.severity == Severity::Blocker,
            "{name}: {} {:?}",
            it.code,
            it.severity
        );
        assert!(it.detail.starts_with(name), "{}", it.detail);
        assert!(it.detail.contains("not exam material"), "{}", it.detail);
    }
    assert!(p.session.release_blocked().is_some());

    // The other way round: an IAU sheet in an own-form exam.
    let own_dir = dir.path().join("own");
    write(&own_dir, "iau.png", &png(&good));
    let opts = options(&dir.path().join("own-out"), 2);
    let p = ExamProject::grade(&own_definition(), &[own_dir], &opts, &|_| {}).unwrap();
    assert!(p.session.booklets.is_empty());
    let it = capture_item(&p, "iau.png");
    assert!(
        matches!(it.code.as_str(), "REG-001" | "IDN-002"),
        "{}",
        it.code
    );
}

#[test]
fn a_sheet_of_a_form_the_exam_does_not_declare_is_held_with_idn002() {
    // The sheets were printed in forms A, B and C; the exam declares A and B only (and, in a
    // second run, A only). A form-C sheet is never scored under another form's key, nor offered
    // for one: it is an unknown form (IDN-002), held with the fix.
    let dir = tempfile::tempdir().unwrap();
    let mut spec = own_spec();
    spec.forms = 3;
    let t = Template::build(spec.clone()).unwrap();
    let key = ExamKey::from_bytes(OWN_KEY);
    let mut cfg = omr_sim::CorpusConfig::standard(9, 5);
    cfg.roster = own_roster()[..9].to_vec();
    cfg.threads = 2;
    let corpus = dir.path().join("corpus");
    omr_sim::corpus::write_corpus(&t, &key, &cfg, &corpus).unwrap();
    let forms: BTreeMap<u32, u16> = omr_sim::corpus::read_truth(&corpus.join("truth.jsonl"))
        .unwrap()
        .into_iter()
        .map(|p| (p.booklet, p.form))
        .collect();
    for declared in [vec!["A", "B"], vec!["A"]] {
        let mut def = own_definition();
        def.template = TemplateChoice::Generated(Box::new(spec.clone()));
        def.forms = declared.iter().map(|f| (*f).to_string()).collect();
        def.key = KeySource::Provided {
            forms: declared
                .iter()
                .map(|f| FormKey {
                    form: (*f).into(),
                    answers: vec!["A".into(); usize::from(OWN_Q)],
                })
                .collect(),
        };
        def.exam_id = def.derived_exam_id();
        def.validate().unwrap();
        let out = dir.path().join(format!("out-{}", declared.len()));
        let p =
            ExamProject::grade(&def, &[corpus.join("images")], &options(&out, 2), &|_| {}).unwrap();
        let in_exam = |f: u16| usize::from(f) <= declared.len();
        let graded: Vec<u32> = p.session.booklets.iter().map(|b| b.serial).collect();
        let want: Vec<u32> = forms
            .iter()
            .filter(|(_, f)| in_exam(**f))
            .map(|(s, _)| *s)
            .collect();
        let mut got = graded.clone();
        got.sort_unstable();
        assert_eq!(got, want, "forms {declared:?}");
        let held: Vec<_> = p
            .queue(Some(Lane::Capture))
            .into_iter()
            .filter(|i| i.code == "IDN-002")
            .collect();
        assert_eq!(held.len(), forms.len() - want.len(), "forms {declared:?}");
        for it in held {
            assert_eq!(it.severity, Severity::Blocker);
            assert!(it.detail.contains("does not declare"), "{}", it.detail);
        }
        assert!(
            p.session
                .booklets
                .iter()
                .all(|b| b.exceptions.iter().all(|e| e.code != "SCO-005"))
        );
        assert!(p.session.release_blocked().is_some());
    }
}

#[test]
fn scans_at_150_300_400_dpi_read_and_below_100_dpi_are_refused_with_cap002() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    // Legacy IAU sheets as JPEG files at 150, 300 and 400 dpi, and at 75 dpi.
    write(
        &scans,
        "a-s00-150dpi.jpg",
        &jpeg(&rescale(&page(0), 3, 4), 90),
    );
    write(
        &scans,
        "a-s01-300dpi.jpg",
        &jpeg(&rescale(&page(1), 3, 2), 90),
    );
    write(
        &scans,
        "a-s02-400dpi.jpg",
        &jpeg(&rescale(&page(2), 2, 1), 90),
    );
    write(
        &scans,
        "a-s03-75dpi.jpg",
        &jpeg(&rescale(&page(3), 3, 8), 90),
    );
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.booklets.len(), 3);
    check_scores(&p);
    let auto =
        |b: &omr_app::model::Booklet| b.questions.iter().all(|q| q.status == ResponseStatus::Auto);
    assert!(p.session.booklets.iter().all(auto));
    assert_eq!(
        codes_of(&p, "a-s00-150dpi.jpg"),
        vec![("CAP-002".to_string(), Severity::Warn)]
    );
    assert!(codes_of(&p, "a-s01-300dpi.jpg").is_empty());
    assert!(codes_of(&p, "a-s02-400dpi.jpg").is_empty());
    assert_eq!(page_of(&p, "a-s03-75dpi.jpg").status, PageStatus::Refused);
    let it = capture_item(&p, "a-s03-75dpi.jpg");
    assert_eq!(
        (it.code.as_str(), it.severity),
        ("CAP-002", Severity::Error)
    );
    assert!(it.detail.contains("rescan"), "{}", it.detail);
    // The WARN is recorded, not queued.
    assert_eq!(p.queue(None).len(), 1);

    // Own forms at 150, 300 and 400 dpi (omr-sim, truth by construction) and at 75 dpi.
    let t = Template::build(own_spec()).unwrap();
    let key = ExamKey::from_bytes(OWN_KEY);
    let mut truth = BTreeMap::new();
    let mut inputs = Vec::new();
    for (i, dpi) in [150u32, 300, 400].into_iter().enumerate() {
        let d = dir.path().join(format!("own{dpi}"));
        let mut cfg = omr_sim::CorpusConfig::standard(4, 77 + u64::from(dpi));
        cfg.roster = own_roster()[i * 4..i * 4 + 4].to_vec();
        cfg.dpi = dpi;
        cfg.serial_start = 1 + 10 * i as u32;
        cfg.threads = 2;
        omr_sim::corpus::write_corpus(&t, &key, &cfg, &d).unwrap();
        for pt in omr_sim::corpus::read_truth(&d.join("truth.jsonl")).unwrap() {
            truth.insert(pt.booklet, pt);
        }
        inputs.push(d.join("images"));
    }
    let low = dir.path().join("own75");
    let sim = omr_sim::Simulator::new(&t, &key, 200);
    let mut r = rng(5);
    let s = omr_sim::SheetScript::random(
        &t,
        1,
        40,
        Some(own_roster()[20].clone()),
        &omr_sim::MarkRates::clean(),
        &mut r,
    );
    let pg = sim
        .simulate(&s, omr_sim::Profile::Standard, &mut r)
        .unwrap();
    write(
        &low,
        "own-75dpi.png",
        &png(&rescale(&to_gray(&pg[0].image), 3, 8)),
    );
    inputs.push(low);
    let opts = options(&dir.path().join("own-out"), 2);
    let p = ExamProject::grade(&own_definition(), &inputs, &opts, &|_| {}).unwrap();
    assert_eq!(p.session.booklets.len(), 12);
    let (mut auto, mut silent) = (0, 0);
    for b in &p.session.booklets {
        for qt in &truth[&b.serial].questions {
            let qs = &b.questions[usize::from(qt.question)];
            if qs.status == ResponseStatus::Auto {
                auto += 1;
                if !matches!(&qt.expected, omr_sim::Expected::Auto(r) if *r == qs.current) {
                    silent += 1;
                }
            }
        }
    }
    assert_eq!(
        silent, 0,
        "silent errors among {auto} auto-accepted answers"
    );
    assert!(auto > 12 * 30, "{auto} auto-accepted");
    let it = capture_item(&p, "own-75dpi.png");
    assert_eq!(
        (it.code.as_str(), it.severity),
        ("CAP-002", Severity::Error)
    );
}

#[test]
fn rescans_and_duplicated_pages_are_col003_when_marks_agree() {
    let dir = tempfile::tempdir().unwrap();
    let e = iau();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    // Sheet 1 scanned twice (other noise and position; the marks agree).
    write(&scans, "a-s01.png", &png(&page(1)));
    write(&scans, "b-s01-rescan.png", &png(&sheet(&e, &marks(1), 901)));
    // Sheet 2 twice inside one PDF (the feeder took it twice), and sheet 3 once.
    write(
        &scans,
        "c-s02.pdf",
        &pdf(&[
            PdfImage::jpeg(&page(2), 200.0),
            PdfImage::jpeg(&page(2), 200.0),
            PdfImage::jpeg(&page(3), 200.0),
        ]),
    );
    // A byte-identical copy of a file.
    write(&scans, "d-s00-copy.png", &png(&page(0)));
    // Another sheet bubbling sheet 4's number with other marks: not a rescan.
    write(&scans, "e-s04.png", &png(&page(4)));
    let mut other = Marks::new(&answers(6), &student(4), Some(0));
    other.answers[0] = vec![(key(0, 0) + 2) % 5];
    write(&scans, "f-s04-other.png", &png(&sheet(&e, &other, 77)));
    // A rescan whose other copy carries a light extra mark (an abstention): the marks still
    // agree, and the clean copy (fewer abstentions) is graded although it comes second.
    let mut light = marks(5);
    let o = (answers(5)[3].unwrap() + 2) % 5;
    light.light.push(bubble(&e, LegacyField::Answers, 3, o));
    write(&scans, "g-s05-light.png", &png(&sheet(&e, &light, 55)));
    write(&scans, "h-s05.png", &png(&page(5)));
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    let s = &p.session;
    // Sheets 0, 1, 2, 3 and 5 once each; sheet 4's number on two booklets.
    assert_eq!(s.booklets.len(), 7);
    let superseded = |name: &str| {
        let pg = page_of(&p, name);
        let col003 = codes_of(&p, name).last() == Some(&("COL-003".to_string(), Severity::Info));
        match (pg.status, pg.booklet) {
            (PageStatus::Duplicate, None) if col003 => true,
            (PageStatus::Read, Some(_)) if !col003 => false,
            other => panic!("{name}: {other:?}"),
        }
    };
    // One copy of sheet 1 is graded (the first in content order: both read cleanly).
    assert!(superseded("a-s01.png") != superseded("b-s01-rescan.png"));
    // Sheet 5: the copy with the abstention is the one superseded.
    assert!(superseded("g-s05-light.png"));
    assert!(!superseded("h-s05.png"));
    let in_pdf: Vec<PageStatus> = s
        .pages
        .iter()
        .filter(|pg| s.sources[pg.source].name == "c-s02.pdf")
        .map(|pg| pg.status)
        .collect();
    assert_eq!(
        in_pdf
            .iter()
            .filter(|&&x| x == PageStatus::Duplicate)
            .count(),
        1
    );
    assert_eq!(
        codes_of(&p, "d-s00-copy.png"),
        vec![("CAP-011".to_string(), Severity::Info)]
    );
    // Only sheet 4's two booklets reach the queue (IDN-005 on both): none of the rescans do.
    let q = p.queue(None);
    assert_eq!(q.len(), 2, "{q:?}");
    assert!(q.iter().all(|i| i.code == "IDN-005"));
    for (bi, b) in s.booklets.iter().enumerate() {
        let name = source_of(&p, bi);
        if name.contains("-s04") {
            continue;
        }
        // (The PDF holds two sheets: the student number says which.)
        let k = (0..6)
            .find(|&k| b.student() == Some(student(k).as_str()))
            .unwrap();
        assert_eq!(
            result(&p, bi),
            (AssessmentStatus::Scored, hand(k)),
            "{name}"
        );
    }
    // The superseded copies are in the store with their link.
    let st = p.store().unwrap();
    st.verify().unwrap();
    let rescans = st
        .exceptions(None)
        .unwrap()
        .into_iter()
        .filter(|e| e.exception.code == "COL-003")
        .count();
    assert_eq!(rescans, 3);
}

#[test]
fn every_bubble_filled_or_none_marked_is_never_credited() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    write(&scans, "a-s00.png", &png(&page(0)));
    // The ID and version only: every answer blank (held, never scored 0).
    let m = Marks::new(&vec![None; usize::from(N)], &student(1), Some(1));
    write(&scans, "a-s01-noanswers.png", &png(&sheet(&iau(), &m, 7)));
    // No mark at all.
    write(
        &scans,
        "a-s02-nothing.png",
        &png(&sheet(&iau(), &Marks::default(), 8)),
    );
    let p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.booklets.len(), 3);
    for name in ["a-s01-noanswers.png", "a-s02-nothing.png"] {
        let bi = (0..3).find(|&b| source_of(&p, b) == name).unwrap();
        assert_eq!(p.session.booklets[bi].hold.as_deref(), Some("MRK-015"));
        assert_eq!(result(&p, bi).0, AssessmentStatus::Provisional);
        assert!(
            p.queue(None)
                .iter()
                .any(|i| i.booklet == Some(bi) && i.code == "MRK-015")
        );
    }

    // Own form: every bubble filled reads as multiple marks, never credited.
    let t = Template::build(own_spec()).unwrap();
    let key = ExamKey::from_bytes(OWN_KEY);
    let sim = omr_sim::Simulator::new(&t, &key, 200);
    let mut r = rng(5);
    let all: Vec<Response> = (0..OWN_Q)
        .map(|_| Response::Multi(vec![0, 1, 2, 3]))
        .collect();
    let s = omr_sim::SheetScript::from_responses(
        &t,
        1,
        31,
        Some(own_roster()[30].clone()),
        &all,
        &omr_sim::MarkRates::clean(),
        &mut r,
    );
    let pg = sim
        .simulate(&s, omr_sim::Profile::Standard, &mut r)
        .unwrap();
    let own = dir.path().join("own");
    write(&own, "all.png", &png(&to_gray(&pg[0].image)));
    let opts = options(&dir.path().join("own-out"), 2);
    let p = ExamProject::grade(&own_definition(), &[own], &opts, &|_| {}).unwrap();
    assert_eq!(p.session.booklets.len(), 1);
    for qs in &p.session.booklets[0].questions {
        assert!(
            qs.status == ResponseStatus::Pending
                || matches!(qs.current, Response::Multi(ref v) if v.len() >= 2),
            "{:?} {:?}",
            qs.status,
            qs.current
        );
    }
    let sc = p.scoring.as_ref().unwrap();
    assert_eq!(sc.run.as_ref().unwrap().students[0].raw.to_string(), "0");
}

#[test]
fn a_void_and_an_any_of_key_entry_score_as_declared() {
    let dir = tempfile::tempdir().unwrap();
    let e = iau();
    let scans = dir.path().join("scans");
    // Question 1 is voided, question 2 accepts A or C. The sheets answer question 2 with A, C,
    // B, A and C together, and nothing.
    let q2: [Vec<u8>; 5] = [vec![0], vec![2], vec![1], vec![0, 2], vec![]];
    for (k, a) in q2.iter().enumerate() {
        let mut m = marks(k as u16);
        m.answers[1] = a.clone();
        write(
            &scans,
            &format!("a-s{k:02}.png"),
            &png(&sheet(&e, &m, 40 + k as u64)),
        );
    }
    let mut def = definition();
    if let KeySource::Provided { forms } = &mut def.key {
        for f in forms {
            f.answers[0] = "*".into();
            f.answers[1] = "A|C".into();
        }
    }
    def.validate().unwrap();
    let p = grade(&def, &[scans], &dir.path().join("out"), 2);
    assert_eq!(p.session.booklets.len(), 5);
    for bi in 0..5 {
        let k = sheet_no(&p, bi);
        let rest = (2..N)
            .filter(|&q| answers(k)[usize::from(q)] == Some(key(k % 2, q)))
            .count();
        // A or C alone is credited; B, both A and C, or nothing is not.
        let credit = usize::from(k <= 1);
        let sc = p.scoring.as_ref().unwrap();
        let st = &sc.run.as_ref().unwrap().students[sc.row_of[bi].unwrap()];
        assert_eq!(st.raw.to_string(), (rest + credit).to_string(), "sheet {k}");
        assert_eq!(st.max.to_string(), (N - 1).to_string(), "void dropped");
        if k == 3 {
            assert_eq!(
                p.session.booklets[bi].questions[1].recognized.response,
                Response::Multi(vec![0, 2])
            );
        }
    }
}

#[test]
fn an_incomplete_key_never_reads_as_releasable() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    for k in 0..3u16 {
        write(&scans, &format!("a-s{k:02}.png"), &png(&page(k)));
    }
    // Question 4 of form B left empty in the key file.
    let mut def = definition();
    if let KeySource::Provided { forms } = &mut def.key {
        forms[1].answers[3] = String::new();
    }
    def.validate().unwrap();
    let out = dir.path().join("out");
    let mut p = grade(&def, &[scans], &out, 2);
    let why = p.session.release_blocked().expect("release blocked");
    assert!(why.contains("SCO-003") && why.contains("B-Q4"), "{why}");
    // Filling it in releases the exam and scores every sheet by hand.
    p.set_key(1, 4, &char::from(b'A' + key(1, 3)).to_string())
        .unwrap();
    // The new score run's mis-key check (§12.2) reads "computing…" until it has run.
    assert!(p.session.release_blocked().unwrap().contains("computing"));
    p.judge_flags().unwrap();
    assert_eq!(p.session.release_blocked(), None);
    check_scores(&p);
    // Clearing an entry again blocks again.
    p.set_key(0, 1, "").unwrap();
    let why = p.session.release_blocked().expect("release blocked");
    assert!(why.contains("A-Q1"), "{why}");
    p.export(&out).unwrap();
    p.store().unwrap().verify().unwrap();
}

/// Resolves `id` with the sheet's true answer, giving a reason when that overrides the
/// engine's proposal.
fn resolve_with_truth(p: &mut ExamProject, id: u64, truth: Decision) {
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
}

/// Sheet `k` with a light second mark on question 4 (a review item) when `light`.
fn write_sheet(dir: &Path, k: u16, light: bool) {
    let e = iau();
    let mut m = marks(k);
    if light {
        let o = (answers(k)[3].unwrap() + 2) % 5;
        m.light.push(bubble(&e, LegacyField::Answers, 3, o));
    }
    write(
        dir,
        &format!("a-s{k:02}.png"),
        &png(&sheet(&e, &m, 300 + u64::from(k))),
    );
}

#[test]
fn review_then_key_change_then_undo_rescore_and_stay_audited() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    for k in 0..4u16 {
        write_sheet(&scans, k, k == 1);
    }
    let mut p = grade(&definition(), &[scans], &dir.path().join("out"), 2);
    let (id, bi, q) = p
        .queue(None)
        .iter()
        .find(|i| i.kind == ItemKind::Mark)
        .map(|i| (i.id, i.booklet.unwrap(), usize::from(i.question.unwrap())))
        .unwrap();
    assert_eq!(sheet_no(&p, bi), 1);
    incremental_equals_rebuild(&p);
    assert_eq!(result(&p, bi).0, AssessmentStatus::Provisional);
    resolve_with_truth(&mut p, id, Decision::Option(answers(1)[3].unwrap()));
    incremental_equals_rebuild(&p);
    assert_eq!(result(&p, bi), (AssessmentStatus::Scored, hand(1)));
    // The key of that question now accepts every option: the reviewed answer is credited.
    let f = p.session.booklets[bi].form.unwrap();
    p.set_key(f, q as u32 + 1, "A|B|C|D|E").unwrap();
    incremental_equals_rebuild(&p);
    assert_ne!(result(&p, bi).1, hand(1));
    // Undo reverts the review decision (not the key): the answer is pending again and the
    // total provisional, under the changed key; the item is open again.
    assert_eq!(p.undo().unwrap(), Some(id));
    incremental_equals_rebuild(&p);
    let qs = &p.session.booklets[bi].questions[q];
    assert_eq!(qs.status, ResponseStatus::Pending);
    assert_eq!(qs.current, qs.recognized.response);
    assert_eq!(result(&p, bi).0, AssessmentStatus::Provisional);
    assert!(p.queue(None).iter().any(|i| i.id == id));
    // Voiding the question settles the booklet without a decision.
    p.set_key(f, q as u32 + 1, "*").unwrap();
    incremental_equals_rebuild(&p);
    assert_eq!(result(&p, bi).0, AssessmentStatus::Scored);
    // Audited in order, and the chain verifies.
    let events: Vec<String> = p
        .store()
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .map(|e| e.event_type)
        .skip_while(|t| t != "ResponseCorrected")
        .collect();
    let mut at = 0;
    for want in [
        "ResponseCorrected",
        "ExceptionResolved",
        "KeyVersionPublished",
        "KeyEntryChanged",
        "ExceptionReopened",
        "ReviewActionUndone",
        "KeyVersionPublished",
        "KeyEntryChanged",
    ] {
        at += events[at..]
            .iter()
            .position(|t| t == want)
            .unwrap_or_else(|| panic!("{want} missing after {at} in {events:?}"))
            + 1;
    }
    p.store().unwrap().verify().unwrap();
    // A reopened project holds the same state.
    let root = p.root().unwrap();
    let (booklets, key) = (p.session.booklets.clone(), p.session.key.clone());
    p.close().unwrap();
    let q = ExamProject::open(&root, "principal:test").unwrap();
    assert_eq!((&q.session.booklets, &q.session.key), (&booklets, &key));
    incremental_equals_rebuild(&q);
}

#[test]
fn undo_after_appending_a_batch_stops_at_the_append_and_rescores() {
    let dir = tempfile::tempdir().unwrap();
    let (day1, day2) = (dir.path().join("day1"), dir.path().join("day2"));
    for k in 0..6u16 {
        write_sheet(if k < 3 { &day1 } else { &day2 }, k, k == 1 || k == 5);
    }
    let out = dir.path().join("out");
    let mut p = grade(&definition(), &[day1], &out, 2);
    let item = |p: &ExamProject, k: u16| {
        p.queue(None)
            .iter()
            .find(|i| i.kind == ItemKind::Mark && sheet_no(p, i.booklet.unwrap()) == k)
            .map(|i| i.id)
            .unwrap()
    };
    let id1 = item(&p, 1);
    resolve_with_truth(&mut p, id1, Decision::Option(answers(1)[3].unwrap()));
    let r = p.add_scans(&[day2], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!((r.booklets_after, r.carried_over, r.conflicts), (6, 1, 0));
    incremental_equals_rebuild(&p);
    let before = p.session.booklets.clone();
    // The only decision so far was carried over the append: undo refuses (exit 6) and changes
    // nothing.
    let err = p.undo().unwrap_err();
    assert_eq!(err.exit_code(), 6);
    assert!(err.to_string().contains("appended"), "{err}");
    assert_eq!(p.session.booklets, before);
    // A decision taken after the append undoes normally; then undo stops again.
    let id5 = item(&p, 5);
    resolve_with_truth(&mut p, id5, Decision::Option(answers(5)[3].unwrap()));
    incremental_equals_rebuild(&p);
    assert_eq!(p.undo().unwrap(), Some(id5));
    incremental_equals_rebuild(&p);
    assert_eq!(p.session.booklets, before);
    assert!(p.undo().is_err());
    check_scores(&p);
    p.store().unwrap().verify().unwrap();
    let root = p.root().unwrap();
    p.close().unwrap();
    let q = ExamProject::open(&root, "principal:test").unwrap();
    assert_eq!(q.session.booklets, before);
    incremental_equals_rebuild(&q);
}

#[test]
fn a_cleaner_rescan_in_a_later_batch_never_silently_replaces_a_reviewers_decision() {
    // Day 1: sheet 1 has a light extra mark on question 4 and the reviewer decides that
    // question (here: for the light option, not what the sheet's clean rescan reads). Day 2
    // brings a clean rescan of sheet 1: it supersedes the day-1 copy (fewer abstentions), and
    // its reading contradicts the reviewer, so the human value is kept and SYS-032 is queued.
    let dir = tempfile::tempdir().unwrap();
    let (day1, day2) = (dir.path().join("day1"), dir.path().join("day2"));
    for k in 0..3u16 {
        write_sheet(&day1, k, k == 1);
    }
    write(
        &day2,
        "b-s01-rescan.png",
        &png(&sheet(&iau(), &marks(1), 909)),
    );
    write_sheet(&day2, 3, false);
    let out = dir.path().join("out");
    let mut p = grade(&definition(), &[day1], &out, 2);
    let id = p
        .queue(None)
        .iter()
        .find(|i| i.kind == ItemKind::Mark)
        .map(|i| i.id)
        .unwrap();
    let light = (answers(1)[3].unwrap() + 2) % 5;
    resolve_with_truth(&mut p, id, Decision::Option(light));
    let r = p.add_scans(&[day2], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!(r.conflicts, 1, "{r:?}");
    let rescanned = |p: &ExamProject| {
        let bi = (p.session.booklets.iter())
            .position(|b| b.student() == Some(student(1).as_str()))
            .unwrap();
        assert_eq!(source_of(p, bi), "b-s01-rescan.png");
        bi
    };
    let kept_and_asked = |p: &ExamProject| {
        let bi = rescanned(p);
        let qs = &p.session.booklets[bi].questions[3];
        assert_eq!(
            (qs.status, &qs.current),
            (ResponseStatus::Pending, &Response::Single(light))
        );
        assert_eq!(result(p, bi).0, AssessmentStatus::Provisional);
        incremental_equals_rebuild(p);
        p.store().unwrap().verify().unwrap();
        let q = p.queue(Some(Lane::Marks));
        let asked = q
            .iter()
            .find(|i| i.code == "SYS-032" && i.booklet == Some(bi));
        let asked = asked.expect("the answer is asked about");
        let read = char::from(b'A' + answers(1)[3].unwrap());
        let says = format!("the re-run reads {read};");
        assert!(asked.detail.starts_with(&says), "{}", asked.detail);
        assert_eq!(asked.suggestion, Some(Decision::Option(light)));
        asked.id
    };
    let asked = kept_and_asked(&p);
    // Answered as a group only with the answers that this run reads alike.
    let mut s = p.session.clone();
    let group = |s: &Session| {
        let (bi, labels) = (rescanned(&p), s.definition.option_labels());
        let ex = &s.booklets[bi].questions[3].recognized.exceptions;
        let e = ex.iter().find(|e| e.code == "SYS-032").unwrap();
        omr_app::review::mark_item(s, bi, 3, e, &labels).group_key
    };
    let read_alike = group(&s);
    let asked = s.review.items.iter().find(|i| i.id == asked);
    assert_eq!(asked.map(|i| i.group_key), Some(read_alike));
    s.booklets[rescanned(&p)].questions[3].recognized.response = Response::Blank;
    assert_ne!(group(&s), read_alike);
    // The log says that the answer stands where the new scan reads otherwise.
    let log = p.store().unwrap().reader().all_corrections().unwrap();
    let (kept, read) = (log.last().unwrap(), answers(1)[3].unwrap());
    assert_eq!(
        (&kept.old, &kept.new, &*kept.reason_code),
        (
            &Response::Single(read),
            &Response::Single(light),
            "RESCAN_REPLACED"
        )
    );
    let mut p = reopened(p);
    // An older build left the question with what its run reads as the proposal.
    let old = p.session.review.items.iter_mut();
    for i in old.filter(|i| i.code == "SYS-032") {
        i.suggestion = Some(Decision::Option(answers(1)[3].unwrap()));
    }
    p.save().unwrap();
    let mut p = reopened(p);
    kept_and_asked(&p);
    // More scans before anyone answers: the reviewer's answer is still kept and asked about.
    let (day3, day4) = (dir.path().join("day3"), dir.path().join("day4"));
    write_sheet(&day3, 4, false);
    p.add_scans(&[day3], &options(&out, 2), &|_| {}).unwrap();
    let id = kept_and_asked(&p);
    // So it is when an answer that an older build recorded is undone.
    let asked = p.session.review.item_mut(id).unwrap();
    asked.suggestion = Some(Decision::Option(answers(1)[3].unwrap()));
    resolve_with_truth(&mut p, id, Decision::Option(light));
    let mut p = reopened(p);
    p.undo().unwrap();
    assert_eq!(kept_and_asked(&p), id);
    // Answered, it stands through the next scans and is not asked again.
    resolve_with_truth(&mut p, id, Decision::Option(light));
    write_sheet(&day4, 5, false);
    let r = p.add_scans(&[day4], &options(&out, 2), &|_| {}).unwrap();
    assert_eq!((r.carried_over, r.conflicts), (1, 0), "{r:?}");
    let p = reopened(p);
    let qs = &p.session.booklets[rescanned(&p)].questions[3];
    assert_eq!(qs.current, Response::Single(light));
    assert!(p.queue(None).is_empty());
}

/// Closes the exam and opens it again, as it was left.
fn reopened(p: ExamProject) -> ExamProject {
    let (root, booklets) = (p.root().unwrap(), p.session.booklets.clone());
    p.close().unwrap();
    let q = ExamProject::open(&root, "principal:test").unwrap();
    assert_eq!(q.session.booklets, booklets);
    q
}

/// Sheet `k` with student `number`'s number, its last digit left out when `blank`.
fn numbered(k: u16, number: u16, blank: bool) -> Marks {
    let mut m = Marks::new(&answers(k), &student(number), Some((k % 2) as u8));
    if blank {
        m.id[9].clear();
    }
    m
}

/// Writes sheets (file name, marks, seed of the scan) to a folder.
fn put(dir: &Path, sheets: &[(&str, Marks, u64)]) {
    for (name, m, seed) in sheets {
        write(dir, name, &png(&sheet(&iau(), m, *seed)));
    }
}

fn students(ks: &[u16]) -> Vec<RosterStudent> {
    let on = |k: &u16| RosterStudent {
        id: student(*k),
        name: format!("Student {k}"),
        name_ar: String::new(),
        section: "101".into(),
        numeric_cell: false,
    };
    ks.iter().map(on).collect()
}

/// Grades the scans in `day1` of `dir`.
fn graded(def: &ExamDefinition, dir: &Path) -> ExamProject {
    grade(def, &[dir.join("day1")], &dir.join("out"), 2)
}

/// Adds the scans of a day (day 1 again is one more run, without a new scan). Returns the
/// decisions carried over and the ones asked about again.
fn add(p: &mut ExamProject, dir: &Path, day: &str) -> (usize, usize) {
    let o = options(&dir.join("out"), 2);
    let r = p.add_scans(&[dir.join(day)], &o, &|_| {}).unwrap();
    (r.carried_over, r.conflicts)
}

/// Answers the open question about a sheet's student: student `k`, or none.
fn give(p: &mut ExamProject, sheet: &str, k: Option<u16>) {
    let queue = p.queue(Some(Lane::Identity));
    let mut of_sheet = queue
        .iter()
        .filter(|i| source_of(p, i.booklet.unwrap()) == sheet);
    let id = of_sheet.next().expect("the sheet is asked about").id;
    let a = Action::Resolve {
        decision: k.map_or(Decision::NotOnRoster, |k| Decision::Student(student(k))),
        accepted_suggestion: false,
        note: String::new(),
    };
    let why = ReviewReason::code("ID_CORRECTION");
    p.apply_with_reason(id, a, Some(why)).unwrap();
}

/// The sheets whose student is asked about, with the question's code. A sheet that keeps its
/// student has one such question; it proposes the student, who is the first candidate, once. One
/// who is not on the roster is neither proposed nor a candidate: that answer would be refused.
#[track_caller]
fn assert_asked(p: &ExamProject, want: &[(&str, &str)]) {
    let asked: BTreeSet<_> = (p.queue(Some(Lane::Identity)).iter())
        .map(|i| (source_of(p, i.booklet.unwrap()), i.code.clone()))
        .collect();
    let want = want.iter().map(|(s, c)| (s.to_string(), c.to_string()));
    assert_eq!(asked, want.collect());
    let queue = p.queue(Some(Lane::Identity));
    for i in &queue {
        assert!(!i.detail.contains("bk-"), "{}", i.detail);
        // One answer for a group never changes a student that was decided otherwise, nor settles
        // a sheet that is asked about for another reason.
        let mut again = queue.iter().filter(|o| o.code == "SYS-032");
        let whose = |o: &ReviewItem| p.session.booklets[o.booklet.unwrap()].student();
        let same = |o: &ReviewItem| (whose(o), &o.detail) == (whose(i), &i.detail);
        assert!(i.code != "SYS-032" || again.all(|o| o.group_key != i.group_key || same(o)));
    }
    for i in queue.iter().filter(|i| i.code == "SYS-032") {
        let id = &p.session.booklets[i.booklet.unwrap()].identity;
        let questions = id.exceptions.iter().filter(|e| e.code == "SYS-032");
        assert_eq!(questions.count(), 1);
        let kept = id.student.clone();
        let listed = |s: &String| id.candidates.iter().filter(|c| c.0 == *s).count();
        let on = |s: &String| {
            let roster = p.session.definition.roster.as_ref();
            roster.is_none_or(|r| r.iter().any(|r| r.id == *s))
        };
        if kept.as_ref().is_some_and(|s| !on(s)) {
            assert_eq!(kept.as_ref().map(listed), Some(0), "{:?}", id.candidates);
            assert_eq!(i.suggestion, None);
            assert!(i.detail.contains("is not on the roster"), "{}", i.detail);
            continue;
        }
        assert_eq!(kept.as_ref().map_or(1, listed), 1, "{:?}", id.candidates);
        let first = id.candidates.first().map(|c| c.0.clone());
        assert!(kept.is_none() || kept == first, "{:?}", id.candidates);
        let proposal = kept.map_or(Decision::NotOnRoster, Decision::Student);
        assert_eq!(i.suggestion.as_ref(), Some(&proposal));
    }
}

#[test]
fn a_student_given_by_hand_whose_own_sheet_comes_later_is_asked_about_on_both_sheets() {
    // Day 1: a reviewer gives sheet 2, whose number is not whole, student 5, and one of two
    // sheets with number 1 is settled. Day 2 brings student 5's own sheet: two sheets never
    // count for one student unasked, and either can keep the student.
    let light = |mut m: Marks| {
        m.light.push(bubble(&iau(), LegacyField::Answers, 0, 4));
        m
    };
    let day1 = [
        ("s01.png", numbered(1, 1, false), 301),
        ("s01-same.png", light(numbered(3, 1, false)), 303),
        ("s02.png", light(numbered(2, 2, true)), 302),
    ];
    let day3 = [
        ("s01-same-again.png", numbered(3, 1, false), 403),
        ("s05-more.png", numbered(9, 5, false), 309),
    ];
    for own_keeps in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        put(&dir.join("day1"), &day1);
        put(&dir.join("day2"), &[("s05.png", marks(5), 305)]);
        put(&dir.join("day3"), &day3);
        let mut p = graded(&definition(), dir);
        let mut marks = p.queue(Some(Lane::Marks)).into_iter();
        let mark = marks.find(|i| source_of(&p, i.booklet.unwrap()) == "s02.png");
        let mark = mark.unwrap().id;
        resolve_with_truth(&mut p, mark, Decision::Option(answers(2)[0].unwrap()));
        give(&mut p, "s02.png", Some(5));
        give(&mut p, "s01.png", Some(1));
        // Both are asked about, also when more scans come before anyone answers.
        let same = ("s01-same.png", "IDN-005");
        for day in ["day2", "day1"] {
            assert_eq!(add(&mut p, dir, day), (2, 1), "{day}");
            assert_asked(&p, &[same, ("s02.png", "SYS-032"), ("s05.png", "IDN-005")]);
            // Each question names the other sheet.
            let named = |sheet: &str| {
                let q = p.queue(Some(Lane::Identity));
                let mut q = q.iter().map(|i| (i.booklet.unwrap(), &i.detail));
                let (bi, why) = q.find(|(bi, _)| source_of(&p, *bi) == sheet).unwrap();
                (p.session.booklets[bi].label(), why.clone())
            };
            let ((given, why), (own, own_why)) = (named("s02.png"), named("s05.png"));
            assert!(
                why.contains(&own) && own_why.contains(&given),
                "{why}; {own_why}"
            );
            for b in &p.session.booklets {
                if b.student() == Some(student(5).as_str()) {
                    assert_eq!(b.identity.status, omr_identity::IdentityStatus::Review);
                }
            }
            // They are asked about already: the release waits for the answers only.
            let why = p.session.release_blocked().unwrap();
            assert!(!why.contains("count for one student"), "{why}");
        }
        // Answered for one of the two, only the other is asked about again; for both, neither is.
        let mut both = [("s02.png", "SYS-032"), ("s05.png", "IDN-005")];
        if own_keeps {
            both.reverse();
        }
        let [keeps, other] = both;
        give(&mut p, keeps.0, Some(5));
        add(&mut p, dir, "day1");
        assert_asked(&p, &[same, other]);
        give(&mut p, other.0, None);
        give(&mut p, same.0, None);
        add(&mut p, dir, "day1");
        assert_asked(&p, &[]);
        // One more sheet of the student, or a cleaner scan of the sheet that did not get the
        // student, is a new question on both sheets, and can have the student.
        add(&mut p, dir, "day3");
        let (more, again) = (
            ("s05-more.png", "IDN-005"),
            ("s01-same-again.png", "SYS-032"),
        );
        let given = [(keeps.0, "SYS-032"), ("s01.png", "SYS-032")];
        assert_asked(&p, &[more, again, given[0], given[1]]);
        // An older build left them as one group.
        let old = p.session.review.items.iter_mut();
        old.filter(|i| i.code == "SYS-032")
            .for_each(|i| i.group_key = 0);
        p.save().unwrap();
        let mut p = reopened(p);
        assert_asked(&p, &[more, again, given[0], given[1]]);
        give(&mut p, more.0, Some(5));
        give(&mut p, keeps.0, None);
        give(&mut p, again.0, Some(1));
        give(&mut p, "s01.png", None);
        let root = p.root().unwrap();
        p.close().unwrap();
        let p = ExamProject::open(&root, "principal:test").unwrap();
        for (bi, b) in p.session.booklets.iter().enumerate() {
            let sheet = source_of(&p, bi);
            let whose = match sheet.as_str() {
                "s01-same-again.png" => Some(student(1)),
                "s05-more.png" => Some(student(5)),
                _ => None,
            };
            assert_eq!(b.student(), whose.as_deref(), "{sheet}");
        }
    }
}

#[test]
fn a_student_given_by_hand_is_asked_about_again_while_another_sheet_can_have_them() {
    let exam = |sheets: &[(&str, Marks, u64)], roster: &[u16]| {
        let tmp = tempfile::tempdir().unwrap();
        put(&tmp.path().join("day1"), sheets);
        let mut def = definition();
        def.roster = (!roster.is_empty()).then(|| students(roster));
        let p = graded(&def, tmp.path());
        (tmp, p)
    };
    let two_and_blank = [
        ("s01.png", numbered(1, 1, false), 301),
        ("s01-same.png", numbered(3, 1, false), 303),
        ("s02.png", numbered(2, 2, true), 302),
    ];
    // Two open sheets have the number: as long as sheet 2 keeps the student, neither can.
    let (tmp, mut p) = exam(&two_and_blank, &[]);
    give(&mut p, "s02.png", Some(1));
    add(&mut p, tmp.path(), "day1");
    let two = [("s01.png", "IDN-005"), ("s01-same.png", "IDN-005")];
    assert_asked(&p, &[two[0], two[1], ("s02.png", "SYS-032")]);
    give(&mut p, "s01.png", Some(1));
    // Both are settled as nobody's: no question.
    let (tmp, mut p) = exam(&two_and_blank, &[]);
    give(&mut p, "s01.png", None);
    give(&mut p, "s01-same.png", None);
    give(&mut p, "s02.png", Some(1));
    add(&mut p, tmp.path(), "day1");
    assert_asked(&p, &[]);
    // Either of the two is given to student 5, the other to student 1. When student 5's own
    // sheet comes, the question is about student 5 only, run after run.
    for (five, one) in [("s01-same.png", "s01.png"), ("s01.png", "s01-same.png")] {
        let (tmp, mut p) = exam(&two_and_blank[..2], &[]);
        give(&mut p, five, Some(5));
        give(&mut p, one, Some(1));
        put(&tmp.path().join("day2"), &[("s05.png", marks(5), 305)]);
        for day in ["day2", "day1"] {
            add(&mut p, tmp.path(), day);
            assert_asked(&p, &[(five, "SYS-032"), ("s05.png", "IDN-005")]);
        }
        // Marked to be scanned again, it stays marked when one more sheet of student 5 comes.
        let again = |p: &ExamProject| {
            let q = p.queue(None);
            let i = q.iter().find(|i| i.code == "SYS-032").unwrap();
            (i.id, i.state)
        };
        // Another student needs a reason; the refusal shows no whole student number.
        let other = Action::Resolve {
            decision: Decision::Student(student(2)),
            accepted_suggestion: false,
            note: String::new(),
        };
        let e = p.apply(again(&p).0, other).unwrap_err().to_string();
        let shown = [2, 5].map(|k| e.contains(&student(k)));
        assert!(e.contains("give a reason") && shown == [false; 2], "{e}");
        p.apply(again(&p).0, Action::AddToRescan).unwrap();
        let more = ("s05-more.png", numbered(9, 5, false), 309);
        put(&tmp.path().join("day3"), &[more]);
        add(&mut p, tmp.path(), "day3");
        assert_eq!(again(&p).1, ItemState::Rescan);
    }
    // Only the student is asked about again: that the sheet is blank stays accepted.
    let mut blank = numbered(6, 6, true);
    blank.answers.fill(Vec::new());
    let (tmp, mut p) = exam(&[("s06.png", blank, 306)], &[]);
    let is_blank = |p: &ExamProject| {
        let q = p.queue(None);
        q.iter().find(|i| i.code == "MRK-015").map(|i| i.id)
    };
    let accept = Action::Resolve {
        decision: Decision::Acknowledge,
        accepted_suggestion: true,
        note: String::new(),
    };
    p.apply(is_blank(&p).unwrap(), accept).unwrap();
    give(&mut p, "s06.png", Some(5));
    put(&tmp.path().join("day2"), &[("s05.png", marks(5), 305)]);
    add(&mut p, tmp.path(), "day2");
    assert_asked(&p, &[("s06.png", "SYS-032"), ("s05.png", "IDN-005")]);
    assert_eq!(is_blank(&p), None);
    // The sheet that got the student is scanned again, cleaner, and another sheet has the number
    // too: the question says so and names both.
    let mut light = numbered(1, 1, false);
    light.light.push(bubble(&iau(), LegacyField::Answers, 0, 4));
    let sheets = [
        ("s01.png", light, 301),
        ("s01-same.png", numbered(3, 1, false), 303),
    ];
    let (tmp, mut p) = exam(&sheets, &[1]);
    give(&mut p, "s01.png", Some(1));
    give(&mut p, "s01-same.png", None);
    let cleaner = [("s01-again.png", numbered(1, 1, false), 401)];
    put(&tmp.path().join("day2"), &cleaner);
    add(&mut p, tmp.path(), "day2");
    assert_asked(&p, &[("s01-again.png", "SYS-032")]);
    let why = p.queue(Some(Lane::Identity))[0].detail.clone();
    for sheet in ["s01-again.png", "s01-same.png"] {
        let mut b = (0..p.session.booklets.len()).filter(|&b| source_of(&p, b) == sheet);
        let label = p.session.booklets[b.next().unwrap()].label();
        assert!(
            why.contains(&label) && why.contains("asks whose this booklet is"),
            "{why}"
        );
    }
    // Sheet 2's last digit is marked twice, 2 and 5, and the student's own sheet is there. With
    // only student 5 on the roster sheet 2 is given to them; the next roster reads it as
    // student 2's.
    let next_roster = |p: &mut ExamProject, dir: &Path| {
        let o = options(&dir.join("out"), 2);
        p.set_roster(students(&[2, 4, 5]), &o, &|_| {}).unwrap();
    };
    let mut twice = marks(2);
    twice.id[9].push(5);
    let sheets = [("s02.png", twice, 302), ("s05.png", marks(5), 305)];
    let (tmp, mut p) = exam(&sheets, &[5]);
    give(&mut p, "s02.png", Some(5));
    next_roster(&mut p, tmp.path());
    assert_asked(&p, &[("s02.png", "SYS-032"), ("s05.png", "IDN-005")]);
    // Student 2 is not on the first roster and sheet 2 is given to student 5. The next roster
    // has student 2, so the sheet is asked about, and meanwhile sheet 4 gets student 5 by hand.
    let sheets = [
        ("s02.png", marks(2), 302),
        ("s04.png", numbered(4, 4, true), 304),
    ];
    let (tmp, mut p) = exam(&sheets, &[5]);
    give(&mut p, "s02.png", Some(5));
    next_roster(&mut p, tmp.path());
    give(&mut p, "s04.png", Some(5));
    add(&mut p, tmp.path(), "day1");
    let both = [("s02.png", "SYS-032"), ("s04.png", "SYS-032")];
    assert_asked(&p, &both);
    // Student 5 leaves the roster: neither sheet can keep them, and both questions say so.
    let o = options(&tmp.path().join("out"), 2);
    p.set_roster(students(&[2, 4]), &o, &|_| {}).unwrap();
    assert_asked(&p, &both);
    // Given to nobody, it is asked about too, and the question says so.
    let (tmp, mut p) = exam(&sheets[..1], &[5]);
    give(&mut p, "s02.png", None);
    next_roster(&mut p, tmp.path());
    assert_asked(&p, &[("s02.png", "SYS-032")]);
    let why = &p.queue(Some(Lane::Identity))[0].detail;
    assert!(why.contains("and a reviewer gave it none"), "{why}");
    // So it is when this answer was already the second one, when two sheets have the number, and
    // when the number is a digit off. Regression: the answer from before the student was on the
    // roster settled it, and the student was released as absent.
    let (tmp, mut p) = exam(&sheets[..1], &[5]);
    give(&mut p, "s02.png", Some(5));
    put(&tmp.path().join("day2"), &[("s05.png", marks(5), 305)]);
    add(&mut p, tmp.path(), "day2");
    give(&mut p, "s02.png", None);
    give(&mut p, "s05.png", Some(5));
    next_roster(&mut p, tmp.path());
    assert_asked(&p, &[("s02.png", "SYS-032")]);
    let mut off = marks(2);
    off.id[8] = vec![1];
    for (number, same) in [(marks(2), numbered(4, 2, false)), (off, marks(4))] {
        let sheets = [("s02.png", number, 302), ("s02-same.png", same, 304)];
        let (tmp, mut p) = exam(&sheets, &[5]);
        for (sheet, _, _) in &sheets {
            give(&mut p, sheet, None);
        }
        next_roster(&mut p, tmp.path());
        assert_asked(&p, &[("s02.png", "SYS-032"), ("s02-same.png", "SYS-032")]);
        // Answered again, it is settled.
        for (sheet, _, _) in &sheets {
            give(&mut p, sheet, None);
        }
        add(&mut p, tmp.path(), "day1");
        assert_asked(&p, &[]);
    }
    // A number typed in an exam without a roster stands when the roster that comes has it; the
    // sheet, its last digit empty, could be any of the three students'. One that the roster does
    // not have is kept and asked about.
    for (typed, asked) in [(5, None), (7, Some(("s05.png", "SYS-032")))] {
        let (tmp, mut p) = exam(&[("s05.png", numbered(5, 5, true), 305)], &[]);
        give(&mut p, "s05.png", Some(typed));
        next_roster(&mut p, tmp.path());
        assert_asked(&p, asked.as_slice());
        let whose = p.session.booklets[0].student();
        assert_eq!(whose, Some(student(typed).as_str()));
    }
}

/// The next roster asks again about the decisions it changes: a student it does not have, a sheet
/// that was nobody's before students joined, and one that carries the number of a student who
/// joined. Regression: that student, or the one whose number was corrected, was released as absent.
/// While those questions are open, nothing else is asked about again.
#[test]
fn a_decision_the_next_roster_changes_is_asked_about_again() {
    // Sheets by their number, its last digit left out or not, and the student given; the roster
    // before and after; how many are asked about, from the first.
    type Sheets = &'static [(u16, bool, Option<u16>)];
    const NO_NUMBER: u16 = 99;
    let cases: [(Sheets, &[u16], &[u16], usize); 14] = [
        // Student 2's number is corrected to 12 on the list, or the student is taken off it, or
        // two students are.
        (&[(2, true, Some(2))], &[1, 2], &[1, 12], 1),
        (&[(2, true, Some(2))], &[1, 2], &[1], 1),
        (
            &[(1, true, Some(1)), (2, true, Some(2))],
            &[1, 2, 4],
            &[4],
            2,
        ),
        // Student 2 joins, and three sheets carry the number.
        (&[(2, false, None); 3], &[1, 4, 5], &[1, 2, 4, 5], 3),
        // Student 9 joins, and the sheet could be that student's as well as student 1's.
        (&[(2, true, None)], &[1, 4, 5], &[1, 4, 5, 9], 1),
        // Of two sheets that are nobody's, one carries the number of student 2, who joins.
        (
            &[(2, false, None), (3, false, None)],
            &[1, 4, 5],
            &[1, 2, 4, 5],
            2,
        ),
        // The first roster has student 3, whose number could be a national ID's, and both sheets
        // with it went to other students.
        (
            &[(3, false, Some(5)), (3, false, Some(7))],
            &[],
            &[3, 5, 7],
            2,
        ),
        // Of two sheets with the number, one went to student 2.
        (&[(2, false, Some(5)), (2, false, Some(2))], &[], &[2, 5], 1),
        // The sheet went to the only student a digit off; one who joins is as near.
        (&[(4, false, Some(5))], &[5], &[5, 7], 1),
        // So is a seventh to a number without its last digit, though only five are listed.
        (
            &[(2, true, Some(5))],
            &[1, 2, 3, 4, 5, 6],
            &[1, 2, 3, 4, 5, 6, 7],
            1,
        ),
        // A sheet without a number says nothing about who joins, and while it is asked about as
        // nobody's, student 3 stays the other sheet's.
        (&[(NO_NUMBER, false, Some(5))], &[5], &[1, 5], 0),
        (
            &[(NO_NUMBER, false, None), (2, true, Some(3))],
            &[1, 3, 5],
            &[1, 3, 5, 12],
            1,
        ),
        // Student 12 joins, whom neither the sheet's number nor the run points to.
        (&[(3, false, Some(5))], &[5], &[5, 12], 0),
        // Nobody joins.
        (&[(2, false, None)], &[1, 4, 5], &[1, 4], 0),
    ];
    for (sheets, before, after, asked) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let names = ["s0.png", "s1.png", "s2.png"];
        for (i, (number, blank, _)) in (1..).zip(sheets) {
            let mut sheet = numbered(i, *number, *blank);
            if *number == NO_NUMBER {
                sheet.id.iter_mut().for_each(Vec::clear);
            }
            let name = names[usize::from(i) - 1];
            put(
                &tmp.path().join("day1"),
                &[(name, sheet, 300 + u64::from(i))],
            );
        }
        let mut def = definition();
        def.roster = (!before.is_empty()).then(|| students(before));
        let mut p = graded(&def, tmp.path());
        for (name, (_, _, given)) in names.iter().zip(sheets) {
            give(&mut p, name, *given);
        }
        assert_asked(&p, &[]);
        let o = options(&tmp.path().join("out"), 2);
        for run in 1..3 {
            p.set_roster(students(after), &o, &|_| {}).unwrap();
            println!("{sheets:?}: {before:?}, then {after:?}, run {run}");
            assert_asked(&p, &names.map(|n| (n, "SYS-032"))[..asked]);
        }
    }
}

/// Regression: without a roster, a number typed in groups on the command line passed for another
/// student's, and two sheets counted for one student; so did any text that is no number. A
/// roster's number is typed as it stands there.
#[test]
fn a_number_typed_in_groups_is_the_same_student() {
    let tmp = tempfile::tempdir().unwrap();
    let day1 = [
        ("s02.png", numbered(2, 2, true), 302),
        ("s05.png", marks(5), 305),
    ];
    put(&tmp.path().join("day1"), &day1);
    let mut p = graded(&definition(), tmp.path());
    let id = p.queue(Some(Lane::Identity))[0].id;
    let (taken, no_number) = ("is already the student of", "is not a student number");
    for (typed, why_not) in [
        ("2210345805", taken),
        ("2210 3458 05", taken),
        ("2210-345-805", taken),
        ("2210\u{2013}345\u{2013}805", no_number),
        ("-", no_number),
    ] {
        let a = Action::Resolve {
            decision: Decision::Student(typed.into()),
            accepted_suggestion: false,
            note: String::new(),
        };
        let why = ReviewReason::code("ID_CORRECTION");
        let e = p
            .apply_with_reason(id, a, Some(why))
            .unwrap_err()
            .to_string();
        assert!(e.contains(why_not), "{typed}: {e}");
    }
    let mut on = students(&[7]);
    on[0].id = "2210-345-807".into();
    let o = options(&tmp.path().join("out"), 2);
    p.set_roster(on, &o, &|_| {}).unwrap();
    let a = Action::Resolve {
        decision: Decision::Student("2210-345-807".into()),
        accepted_suggestion: false,
        note: String::new(),
    };
    let why = ReviewReason::code("ID_CORRECTION");
    let id = p.queue(Some(Lane::Identity))[0].id;
    p.apply_with_reason(id, a, Some(why)).unwrap();
}

#[test]
fn of_two_scans_that_are_one_sheet_now_the_student_given_to_either_counts() {
    // Two scans with number 1 differ at question 6: one gets the student, the other nobody. A
    // third, in doubt there, agrees with both, so all three are one sheet, the student's. It has
    // another section than the roster: a note, which is no doubt.
    let doubt = |q: u16| (q, (answers(1)[usize::from(q)].unwrap() + 2) % 5);
    let scan = |light: &[(u16, u8)], seed: u64, first: bool| {
        let mut m = marks(1);
        if seed == 302 {
            m.answers[5] = vec![doubt(5).1];
        }
        let section = [(0, 2), (1, 0), (2, 2)];
        m.extra
            .extend(section.map(|(c, d)| bubble(&iau(), LegacyField::Section, c, d)));
        let light = light.iter();
        m.light
            .extend(light.map(|&(q, o)| bubble(&iau(), LegacyField::Answers, q, o)));
        placed(&png(&sheet(&iau(), &m, seed)), first)
    };
    for (whose, nobodys) in [("one.png", "two.png"), ("two.png", "one.png")] {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, two) = (tmp.path(), [doubt(0), doubt(3)]);
        write(&dir.join("day1"), "one.png", &scan(&two, 301, false));
        write(&dir.join("day1"), "two.png", &scan(&two, 302, false));
        write(
            &dir.join("day2"),
            "three.png",
            &scan(&[doubt(5)], 303, true),
        );
        let mut def = definition();
        def.roster = Some(students(&[1]));
        let mut p = graded(&def, dir);
        assert_eq!(p.session.booklets.len(), 2);
        give(&mut p, whose, Some(1));
        give(&mut p, nobodys, None);
        add(&mut p, dir, "day2");
        assert_asked(&p, &[]);
        let [b] = &p.session.booklets[..] else {
            panic!("one sheet");
        };
        assert_eq!(b.student(), Some(&*student(1)), "{whose}");
        let note = b
            .identity
            .exceptions
            .iter()
            .map(|e| e.sub_reason.as_deref());
        assert_eq!(note.collect::<Vec<_>>(), [Some("cross_section")]);
    }
}

#[test]
fn of_two_scans_that_are_one_sheet_now_other_decisions_are_asked_about_again() {
    // Two scans differ at question 6; their number is one digit off student 1's. One of them is
    // given student 1, the other nobody, and each another answer at question 4; so is a cleaner
    // copy of the second, where it is asked about. A scan in doubt at question 6 agrees with both,
    // so all are one sheet: the answers about the copy that is graded, the second's, do not settle
    // it. Regression: the student was dropped when it was this copy that had them.
    let other = |q: u16| (answers(1)[usize::from(q)].unwrap() + 2) % 5;
    let scan = |second: bool, light: u16, seed: u64, first: bool| {
        let mut m = marks(1);
        m.id[8] = vec![1];
        if second {
            m.answers[5] = vec![other(5)];
        }
        if light < N {
            let o = other(light);
            m.light.push(bubble(&iau(), LegacyField::Answers, light, o));
        }
        placed(&png(&sheet(&iau(), &m, seed)), first)
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (day, name, scan) in [
        ("day1", "one.png", scan(false, 3, 301, false)),
        ("day1", "two.png", scan(true, 3, 302, false)),
        ("day2", "two-clean.png", scan(true, N, 402, false)),
        ("day3", "three.png", scan(false, 5, 303, true)),
    ] {
        write(&dir.join(day), name, &scan);
    }
    let q4 = |p: &ExamProject, scan: &str| {
        let q = p.queue(Some(Lane::Marks));
        let mut q = q.iter().filter(|i| i.question == Some(3));
        let i = q.find(|i| source_of(p, i.booklet.unwrap()) == scan);
        i.map(|i| (i.id, i.detail.clone())).expect("asked about")
    };
    let mut def = definition();
    def.roster = Some(students(&[1]));
    let shown = Decision::Option(answers(1)[3].unwrap());
    // The question says what this run reads, which it reads for certain.
    let read = shown.text(&def.option_labels(), &def.forms);
    let says = format!("the re-run reads {read};");
    let unlike = Decision::Option(other(3));
    for (one, two, as_shown) in [(Some(1), None, "one.png"), (None, Some(1), "two.png")] {
        let mut p = graded(&def, dir);
        for scan in ["one.png", "two.png"] {
            let id = q4(&p, scan).0;
            let answer = if scan == as_shown { &shown } else { &unlike };
            resolve_with_truth(&mut p, id, answer.clone());
        }
        give(&mut p, "one.png", one);
        give(&mut p, "two.png", two);
        add(&mut p, dir, "day2");
        if as_shown == "one.png" {
            let again = q4(&p, "two-clean.png").0;
            resolve_with_truth(&mut p, again, unlike.clone());
        }
        give(&mut p, "two-clean.png", two);
        for day in ["day3", "day1"] {
            add(&mut p, dir, day);
            let [b] = &p.session.booklets[..] else {
                panic!("one sheet");
            };
            assert_eq!(b.student(), Some(&*student(1)));
            assert_asked(&p, &[("two-clean.png", "SYS-032")]);
            let why = q4(&p, "two-clean.png").1;
            assert!(why.starts_with(&says), "{why}");
        }
        let id = q4(&p, "two-clean.png").0;
        resolve_with_truth(&mut p, id, shown.clone());
        give(&mut p, "two-clean.png", Some(1));
        add(&mut p, dir, "day1");
        assert!(p.queue(None).is_empty());
        p.close().unwrap();
        std::fs::remove_dir_all(dir.join("out")).unwrap();
    }
}

#[test]
fn a_mark_on_an_option_the_exam_does_not_use_is_read_for_certain() {
    // The exam uses A to D, and the sheet marks E at question 8, which is decided as blank.
    let mut def = legacy_def("Four options", N, &["A"], KeySource::Inferred);
    def.options = 4;
    let mut marked: Vec<_> = (0..N).map(|q| Some((q % 4) as u8)).collect();
    marked[7] = Some(4);
    let m = Marks::new(&marked, &student(1), Some(0));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (day, seed, first) in [("day1", 301, false), ("day2", 302, true)] {
        let scan = placed(&png(&sheet(&iau(), &m, seed)), first);
        write(&dir.join(day), &format!("{day}.png"), &scan);
    }
    let mut p = graded(&def, dir);
    let id = p.queue(Some(Lane::Marks))[0].id;
    resolve_with_truth(&mut p, id, Decision::Blank);
    add(&mut p, dir, "day2");
    let why = &p.queue(Some(Lane::Marks))[0].detail;
    assert!(
        why.contains("the re-run reads") && !why.contains("not for certain"),
        "{why}"
    );
}

/// Regression: two marks that a reviewer had decided were proposed again when a cleaner scan came,
/// one of them on an option the exam does not use. Accepting the proposal was refused.
#[test]
fn an_option_the_exam_does_not_use_is_never_proposed() {
    let mut def = legacy_def("Four options", N, &["A"], KeySource::Inferred);
    def.options = 4;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let all: Vec<_> = (0..N).map(|q| Some((q % 4) as u8)).collect();
    let mut two = Marks::new(&all, &student(1), Some(0));
    put(&dir.join("day2"), &[("clean.png", two.clone(), 302)]);
    two.light.push(bubble(&iau(), LegacyField::Answers, 4, 4));
    put(&dir.join("day1"), &[("two.png", two, 301)]);
    let mut p = graded(&def, dir);
    let id = p.queue(Some(Lane::Marks))[0].id;
    resolve_with_truth(&mut p, id, Decision::Multi(Vec::new()));
    add(&mut p, dir, "day2");
    let asked = p.queue(Some(Lane::Marks));
    assert_eq!((asked.len(), asked[0].code.as_str()), (1, "SYS-032"));
    assert_eq!(asked[0].suggestion, None);
    let id = asked[0].id;
    let said = p.review_item_vm(id).unwrap().summary;
    assert!(
        said.ends_with("A reviewer decided multi A+5; this run reads A."),
        "{said}"
    );
    resolve_with_truth(&mut p, id, Decision::Multi(Vec::new()));
    let answer = &p.session.booklets[0].questions[4].current;
    assert_eq!(*answer, Response::Multi(vec![0, 4]), "as it was decided");
}

#[test]
fn an_exam_with_a_student_twice_or_a_sheet_without_one_is_not_released() {
    let day1 = [
        ("s01.png", marks(1), 301),
        ("s02.png", numbered(2, 2, true), 302),
    ];
    let asks_both = [("s01.png", "IDN-005"), ("s02.png", "SYS-032")];
    for (whose, says, asks) in [
        (Some(student(1)), "count for one student", &asks_both[..]),
        (None, "has no student", &[("s02.png", "IDN-004")]),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        put(&dir.join("day1"), &day1);
        let mut p = graded(&definition(), dir);
        give(&mut p, "s02.png", Some(2));
        p.judge_flags().unwrap();
        assert_eq!(p.session.release_blocked(), None);
        // As a run of an older build could leave it: sheet 2 has the student of sheet 1, whom a
        // reviewer gave it, or none, and nobody was asked.
        let s2 = (0..2).find(|&b| source_of(&p, b) == "s02.png").unwrap();
        let mut s = p.session.clone();
        s.booklets[s2].identity.student = None;
        assert_eq!(s.release_blocked(), None, "a reviewer gave it none");
        let sheet = &mut p.session.booklets[s2];
        sheet.identity.student = whose.clone();
        sheet.identity.confirmed = whose.is_some();
        let label = sheet.label();
        if whose.is_none() {
            p.session.review.items.clear();
        }
        let why = p.session.release_blocked().expect("release blocked");
        assert!(why.contains(&label) && why.contains(says), "{why}");
        // Adding its scans again, as the reason says, asks.
        let KeySource::Provided { forms } = provided_key() else {
            unreachable!()
        };
        p.replace_key(forms, None, None).unwrap();
        add(&mut p, dir, "day1");
        assert_asked(&p, asks);
    }
}

#[test]
fn a_group_decision_refused_part_way_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    // Two sheets with their last ID column left blank: one identity group (IDN-004 id_blank).
    for k in [0u16, 1] {
        let mut m = marks(k);
        m.id[9].clear();
        write(
            &scans,
            &format!("a-s{k:02}.png"),
            &png(&sheet(&iau(), &m, 60 + u64::from(k))),
        );
    }
    let mut def = definition();
    def.roster = Some(
        (0..4)
            .map(|k| RosterStudent {
                id: student(k),
                name: format!("Student {k}"),
                name_ar: String::new(),
                section: "101".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    def.validate().unwrap();
    let mut p = grade(&def, &[scans], &dir.path().join("out"), 2);
    let ids: Vec<u64> = p.queue(Some(Lane::Identity)).iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 2);
    let booklets = p.session.booklets.clone();
    let history = p.session.review.history.len();
    // One student for the whole group: the second booklet refuses (IDN-005), so the first is
    // reverted too.
    let err = p
        .apply_with_reason(
            ids[0],
            Action::ApplyToGroup {
                decision: Decision::Student(student(3)),
            },
            Some(ReviewReason::code("ID_CORRECTION")),
        )
        .unwrap_err();
    assert_eq!(err.exit_code(), 6);
    assert!(err.to_string().contains("nothing changed"), "{err}");
    assert_eq!(p.session.booklets, booklets);
    assert_eq!(p.queue(Some(Lane::Identity)).len(), 2);
    assert!(p.session.review.history[history..].iter().all(|r| r.undone));
    incremental_equals_rebuild(&p);
    p.store().unwrap().verify().unwrap();
    // One the store refuses part way (at the second booklet) says the store's reason, and leaves
    // the exam as it was when it opens again.
    let package = dir.path().join("out").join("project.omrproj");
    let sql = |s: &str| {
        let db = omr_store::db::open_writer(&package.join("project.db")).unwrap();
        db.execute_batch(s).unwrap();
    };
    let first = p.session.review.item(ids[0]).unwrap();
    let events = p.store().unwrap().events().unwrap();
    let resolved = events
        .iter()
        .filter(|e| e.event_type == "ExceptionResolved");
    let taken = resolved.count() + first.store_exceptions.len();
    sql(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON events WHEN NEW.type = 'ExceptionResolved' \
         AND (SELECT count(*) FROM events WHERE type = 'ExceptionResolved') >= {taken} \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;"
    ));
    let nobody = Action::ApplyToGroup {
        decision: Decision::NotOnRoster,
    };
    let why = Some(ReviewReason::code("ID_CORRECTION"));
    let err = p.apply_with_reason(ids[0], nobody, why).unwrap_err();
    assert!(err.to_string().contains("refused"), "{err}");
    drop(p);
    sql("DROP TRIGGER refused;");
    let mut p = ExamProject::open(&package, "principal:test").unwrap();
    assert_eq!(p.session.booklets, booklets);
    // One by one, each is accepted.
    for id in ids {
        let bi = p.session.review.item(id).unwrap().booklet.unwrap();
        let d = Decision::Student(student(sheet_no(&p, bi)));
        let reason = p
            .overrides_engine(id, &d)
            .then(|| ReviewReason::code("ID_CORRECTION"));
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
    assert!(p.queue(Some(Lane::Identity)).is_empty());
}

/// Decision files that must be byte-identical across runs (A5).
const DECISION_FILES: [&str; 6] = [
    "results.csv",
    "item_analysis.csv",
    "test_stats.csv",
    "booklets.json",
    "review_queue.json",
    "key.csv",
];

#[test]
fn hostile_batches_are_deterministic_across_threads_and_input_order() {
    let dir = tempfile::tempdir().unwrap();
    let scans = dir.path().join("scans");
    let e = iau();
    for k in 0..5u16 {
        write(&scans, &format!("a-s{k:02}.png"), &png(&page(k)));
    }
    write(&scans, "b-s01-rescan.png", &png(&sheet(&e, &marks(1), 901)));
    write(&scans, "c-s00-copy.png", &png(&page(0)));
    write(&scans, "d-empty.pdf", b"");
    write(&scans, "d-empty.jpg", b"");
    let j = jpeg(&page(5), 85);
    write(&scans, "e-cut.jpg", &j[..j.len() * 9 / 10]);
    write(&scans, "f-s06-batch.tif", &tiff(&[page(6), page(7)]));
    write(&scans, "g-blank.png", &png(&blank_page(1800, 1300, 4)));
    write(
        &scans,
        "h-s08-150dpi.jpg",
        &jpeg(&rescale(&page(8), 3, 4), 90),
    );
    write(&scans, "i-75dpi.jpg", &jpeg(&rescale(&page(9), 3, 8), 90));
    let mut files: Vec<PathBuf> = std::fs::read_dir(&scans)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let run = |name: &str, threads: usize, inputs: &[PathBuf]| -> (ExamProject, PathBuf) {
        let out = dir.path().join(name);
        (grade(&definition(), inputs, &out, threads), out)
    };
    let (a, da) = run("t1", 1, &files);
    // Sheets 0–4, 6, 7 (TIFF) and 8; the rescan, the copy, the blank page and the four
    // refused files are not booklets.
    assert_eq!(a.session.booklets.len(), 8);
    let mut reversed = files.clone();
    reversed.reverse();
    let mut shuffled = files.clone();
    let mut r = omr_imaging::SplitMix64::new(42);
    for i in (1..shuffled.len()).rev() {
        shuffled.swap(i, (r.next_u64() % (i as u64 + 1)) as usize);
    }
    for (name, threads, inputs) in [
        ("t3", 3, &files),
        ("t2-reversed", 2, &reversed),
        ("t4-shuffled", 4, &shuffled),
    ] {
        let (b, db) = run(name, threads, inputs);
        assert_eq!(a.session.pages, b.session.pages, "{name}");
        assert_eq!(a.session.booklets, b.session.booklets, "{name}");
        for f in DECISION_FILES {
            assert!(
                std::fs::read(da.join(f)).unwrap() == std::fs::read(db.join(f)).unwrap(),
                "{name}: {f} differs"
            );
        }
    }
}

// ---- Own-form fixtures.

const OWN_Q: u16 = 40;
const OWN_KEY: [u8; 32] = [0x6b; 32];

fn own_spec() -> TemplateSpec {
    let mut s = TemplateSpec::standard(
        ExamId(uuid::Uuid::from_u128(
            0x0190_aaaa_bbbb_7ccc_8ddd_0000_0000_0099,
        )),
        OWN_Q,
        4,
        CancelMode::EraseOnly,
    );
    s.forms = 2;
    s.title = "Adversarial own form".into();
    s
}

fn own_roster() -> Vec<String> {
    (0..40).map(|i| format!("4210{:05}", 100 + i * 7)).collect()
}

fn own_definition() -> ExamDefinition {
    let mut d = ExamDefinition::new(
        "Adversarial own form",
        TemplateChoice::Generated(Box::new(own_spec())),
        OWN_Q,
        4,
        vec!["A".into(), "B".into()],
        CancelMode::EraseOnly,
    );
    d.page_code_key_hex = Some(hex::encode(OWN_KEY));
    d.key = KeySource::Provided {
        forms: ["A", "B"]
            .iter()
            .map(|f| FormKey {
                form: (*f).into(),
                answers: (0..OWN_Q)
                    .map(|q| ["A", "B", "C", "D"][usize::from(q % 4)].to_string())
                    .collect(),
            })
            .collect(),
    };
    d.roster = Some(
        own_roster()
            .into_iter()
            .map(|id| RosterStudent {
                id,
                name: "Student".into(),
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

/// The same exam on sheets of two pages, without a key.
fn own_two_pages() -> (TemplateSpec, ExamDefinition) {
    let (mut spec, mut def) = (own_spec(), own_definition());
    spec.questions = 140;
    let forms = def.forms.clone();
    let template = TemplateChoice::Generated(Box::new(spec.clone()));
    let two = ExamDefinition::new("Two pages", template, 140, 4, forms, CancelMode::EraseOnly);
    (def.template, def.questions, def.points) = (two.template, two.questions, two.points);
    def.key = KeySource::Inferred;
    (spec, def)
}

/// The scanned pages of own-form sheet `k` of version `form` (1 = A): every answer is A, but the
/// questions in `marked` have the first option filled and the others lightly.
fn own_pages(
    spec: TemplateSpec,
    (form, k): (u16, u32),
    id: String,
    marked: &[(usize, &[u8])],
    seed: u64,
) -> Vec<Vec<u8>> {
    use omr_model::MarkClass::{Filled, LightFill};
    let answers = vec![Response::Single(0); usize::from(spec.questions)];
    let t = Template::build(spec).unwrap();
    let clean = omr_sim::MarkRates::clean();
    let mut s = omr_sim::SheetScript::from_responses(
        &t,
        form,
        k,
        Some(id),
        &answers,
        &clean,
        &mut rng(u64::from(k)),
    );
    let mark = |option: u8, light: bool| omr_sim::script::BubbleMark {
        option,
        class: if light { LightFill } else { Filled },
        darkness: if light { 0.3 } else { 0.85 },
        coverage: if light { 0.8 } else { 0.97 },
        instrument: omr_sim::Instrument::Pencil,
    };
    for (q, options) in marked {
        let marks = options.iter().enumerate().map(|(i, &o)| mark(o, i > 0));
        s.questions[*q].marks = marks.collect();
    }
    let pages = omr_sim::Simulator::new(&t, &ExamKey::from_bytes(OWN_KEY), 200)
        .simulate(&s, omr_sim::Profile::Standard, &mut rng(seed))
        .unwrap();
    pages.iter().map(|p| png(&to_gray(&p.image))).collect()
}

/// A scan of the one-page own-form sheet `k` (of student `k` on the roster), marked `q4` at
/// question 4 and `q11` at question 11 ([`own_pages`]). The last digit of the student's number is
/// left out when `blank`. The file comes first or last ([`placed`]).
fn own_scan(k: u32, q4: &[u8], q11: u8, blank: bool, seed: u64, first: bool) -> Vec<u8> {
    let mut id = own_roster()[k as usize].clone();
    if blank {
        id.pop();
    }
    placed(
        &own_pages(own_spec(), (1, k), id, &[(3, q4), (10, &[q11])], seed)[0],
        first,
    )
}

/// `scan` first or last in the order of the exam's scans, which is by their content (a reader
/// skips the tail).
fn placed(scan: &[u8], first: bool) -> Vec<u8> {
    let mut tails = (0u32..).map(|n| [scan, &n.to_le_bytes()].concat());
    let placed = |b: &Vec<u8>| match omr_store::jcs::sha384_hex(b).as_bytes()[0] {
        b'0' | b'1' => first,
        b'e' | b'f' => !first,
        _ => false,
    };
    tails.find(placed).unwrap()
}

#[test]
fn a_first_page_that_comes_later_keeps_the_answers_decided_on_the_second() {
    // A booklet is known by its first page, and a decided answer by its own: the first page of
    // this two-page form was left behind and comes on day 2.
    let (spec, def) = own_two_pages();
    let (id, q) = (own_roster()[1].clone(), 138);
    let pages = own_pages(spec, (1, 1), id, &[(q, &[0, 2])], 1);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(&dir.join("day1"), "second.png", &pages[1]);
    write(&dir.join("day2"), "first.png", &pages[0]);
    let mut p = graded(&def, dir);
    let queue = p.queue(Some(Lane::Marks));
    let mut doubts = queue.iter().filter(|i| i.question == Some(q as u16));
    let doubt = doubts.next().unwrap().id;
    resolve_with_truth(&mut p, doubt, Decision::Option(2));
    let answer = |p: &ExamProject| {
        let b = &p.session.booklets[0];
        (b.pages.len(), b.questions[q].current.clone())
    };
    assert_eq!(answer(&p), (1, Response::Single(2)));
    assert_eq!(add(&mut p, dir, "day2"), (1, 0));
    assert_eq!(answer(&p), (2, Response::Single(2)));
}

#[test]
fn sheets_of_two_versions_with_one_number_are_never_mixed() {
    // As older builds printed them: sheet 3 of version A is student 1's, whose number is not
    // whole, and sheet 3 of version B is student 2's.
    let (spec, def) = own_two_pages();
    let (whole, two) = (own_roster()[1].clone(), own_roster()[2].clone());
    let number = whole[..8].to_string();
    let a = own_pages(spec.clone(), (1, 3), number, &[(3, &[0, 2])], 1);
    let b = own_pages(spec, (2, 3), two.clone(), &[], 2);
    let tmp = tempfile::tempdir().unwrap();
    let (mixed, dir) = (tmp.path().join("mixed"), tmp.path().join("days"));
    // The first page of one sheet and the second of the other come first: one sheet is graded,
    // with its own pages.
    for (name, scan, first) in [
        ("a1.png", &a[0], true),
        ("a2.png", &a[1], false),
        ("b1.png", &b[0], false),
        ("b2.png", &b[1], true),
    ] {
        write(&mixed.join("day1"), name, &placed(scan, first));
    }
    let pages = |p: &ExamProject| {
        let [sheet] = &p.session.booklets[..] else {
            panic!("one sheet");
        };
        let name = |i: &usize| p.session.sources[p.session.pages[*i].source].name.clone();
        sheet.pages.iter().map(name).collect::<Vec<_>>()
    };
    let graded_pages = pages(&graded(&def, &mixed));
    let whole_sheets = [["a1.png", "a2.png"], ["b1.png", "b2.png"]];
    assert!(
        whole_sheets.iter().any(|s| graded_pages == s),
        "{graded_pages:?}"
    );
    // B's sheet comes later and takes the place of A's: what was decided about A's is not put on
    // it.
    for (day, name, scan, first) in [
        ("day1", "a1.png", &a[0], false),
        ("day1", "a2.png", &a[1], false),
        ("day2", "b1.png", &b[0], true),
        ("day2", "b2.png", &b[1], true),
    ] {
        write(&dir.join(day), name, &placed(scan, first));
    }
    let mut p = graded(&def, &dir);
    let mark = p.queue(Some(Lane::Marks))[0].id;
    resolve_with_truth(&mut p, mark, Decision::Option(2));
    let whose = p.queue(Some(Lane::Identity))[0].id;
    resolve_with_truth(&mut p, whose, Decision::Student(whole));
    assert_eq!(add(&mut p, &dir, "day2"), (0, 0));
    assert_eq!(pages(&p), whole_sheets[1]);
    let sheet = &p.session.booklets[0];
    assert_eq!(sheet.student(), Some(&*two));
    assert_eq!(sheet.questions[3].current, Response::Single(0));
}

#[test]
fn a_student_given_by_hand_is_asked_about_when_the_doubt_goes_away() {
    // Two own-form sheets carry student 1's number, and a reviewer gives the first to student 7.
    // Another scan of the second shows student 2's: the first alone reads as student 1's now,
    // and does not go back to them unasked.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let own = |k: usize| own_roster()[k].clone();
    let second = own_pages(own_spec(), (1, 2), own(1), &[(10, &[1])], 2);
    for (day, name, scan) in [
        ("day1", "s1.png", own_scan(1, &[0], 0, false, 1, false)),
        ("day1", "s2.png", placed(&second[0], false)),
        ("day2", "s2-again.png", own_scan(2, &[0], 1, false, 3, true)),
    ] {
        write(&dir.join(day), name, &scan);
    }
    // The student of sheet `k` and the questions about it.
    let sheet = |p: &ExamProject, k: u32| {
        let mut b = p.session.booklets.iter();
        let bi = b.position(|b| b.serial == k).unwrap();
        let queue = p.queue(None);
        let asked = queue.iter().filter(|i| i.booklet == Some(bi));
        let asked: Vec<_> = asked.map(|i| (i.code.clone(), i.id)).collect();
        (p.session.booklets[bi].student().map(str::to_string), asked)
    };
    let mut p = graded(&own_definition(), dir);
    let (code, id) = sheet(&p, 1).1.remove(0);
    assert_eq!(code, "IDN-005");
    resolve_with_truth(&mut p, id, Decision::Student(own(7)));
    add(&mut p, dir, "day2");
    let (student, asked) = sheet(&p, 1);
    assert_eq!((student, asked.len()), (Some(own(7)), 1));
    assert_eq!(asked[0].0, "SYS-032");
    assert_eq!(sheet(&p, 2), (Some(own(2)), Vec::new()));
}

#[test]
fn a_later_copy_of_an_own_form_never_silently_replaces_a_reviewers_decision() {
    // Copies of one own-form page whose marks differ: the first in content order is graded and
    // the others are held out (COL-004), so a later scan can take the place of the one a
    // reviewer decided about.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let days: [&[(&str, Vec<u8>)]; 4] = [
        &[
            ("s1.png", own_scan(1, &[0, 2], 0, false, 1, false)),
            ("s2.png", own_scan(2, &[0, 2], 0, false, 2, false)),
            ("s3.png", own_scan(3, &[0], 0, true, 3, false)),
            ("s4.png", own_scan(4, &[0], 0, false, 4, false)),
        ],
        &[("s4-again.png", own_scan(4, &[0], 0, false, 14, true))],
        &[
            ("s1-clean.png", own_scan(1, &[0], 0, false, 21, false)),
            ("s2-other.png", own_scan(2, &[0, 2], 1, false, 22, true)),
            ("s3-other.png", own_scan(3, &[0], 1, true, 23, true)),
        ],
        &[
            ("s1-other.png", own_scan(1, &[1, 2], 1, false, 31, true)),
            ("s2-clean.png", own_scan(2, &[0], 1, false, 32, false)),
        ],
    ];
    for (d, scans) in days.iter().enumerate() {
        for (name, bytes) in *scans {
            write(&dir.join(format!("day{}", d + 1)), name, bytes);
        }
    }
    let of = |p: &ExamProject, k: u32| {
        let mut b = p.session.booklets.iter();
        b.position(|b| b.serial == k).unwrap()
    };
    // The scan sheet `k` is graded from, its answer to question 4, its student and what is asked.
    let sheet = |p: &ExamProject, k: u32| {
        let bi = of(p, k);
        let b = &p.session.booklets[bi];
        let q = p.queue(None);
        let asked = q.iter().filter(|i| i.booklet == Some(bi));
        (
            source_of(p, bi),
            b.questions[3].current.clone(),
            b.student().map(str::to_string),
            asked.map(|i| i.code.clone()).collect::<Vec<_>>(),
        )
    };
    let own = |k: u32| Some(own_roster()[k as usize].clone());
    let counts = |scan: &str, q4: &[u8], student: Option<String>, asked: &[&str]| {
        let asked = asked.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let q4 = match q4 {
            [one] => Response::Single(*one),
            marks => Response::Multi(marks.into()),
        };
        (scan.to_string(), q4, student, asked)
    };
    let decide = |p: &mut ExamProject, k: u32, d: Decision| {
        let bi = of(p, k);
        let q = p.queue(None);
        let id = q.iter().find(|i| i.booklet == Some(bi)).unwrap().id;
        resolve_with_truth(p, id, d);
    };
    let mut p = graded(&own_definition(), dir);
    // Sheet 1 as a clean scan reads it, sheet 2 otherwise, and sheet 3 to another student.
    decide(&mut p, 1, Decision::Option(0));
    decide(&mut p, 2, Decision::Multi(vec![0, 2]));
    decide(&mut p, 3, Decision::Student(own(7).unwrap()));
    // A clean rescan that changes nothing but the order of the sheets is accepted.
    assert_eq!(add(&mut p, dir, "day2"), (3, 0));
    assert_eq!(sheet(&p, 4), counts("s4-again.png", &[0], own(4), &[]));
    // Read as decided there is no question. Another scan, as doubtful as the first, is asked
    // about, and what the reviewer decided is kept, also over one more run of the same scans.
    let asked: &[&str] = &["SYS-032"];
    for more in ["day3", "day1"] {
        add(&mut p, dir, more);
        assert_eq!(sheet(&p, 1), counts("s1-clean.png", &[0], own(1), &[]));
        assert_eq!(sheet(&p, 2), counts("s2-other.png", &[0, 2], own(2), asked));
        assert_eq!(sheet(&p, 3), counts("s3-other.png", &[0], own(7), asked));
    }
    // The history names no other sheet for a decision whose question is gone.
    for (decided, k) in p.history_vm().iter().zip(["0001", "0002", "0003"]) {
        assert!(["", k].contains(&&*decided.serial), "{decided:?}");
    }
    // So it is on the next scans, also after a scan that read it as decided.
    add(&mut p, dir, "day4");
    let kept = |p: &ExamProject, asked: &[&str]| {
        assert_eq!(sheet(p, 1), counts("s1-other.png", &[0], own(1), asked));
        assert_eq!(sheet(p, 2), counts("s2-clean.png", &[0, 2], own(2), asked));
        assert_eq!(sheet(p, 3), counts("s3-other.png", &[0], own(7), asked));
    };
    kept(&p, asked);
    // Answered (a multi without its marks takes the proposal's), it stands, and the exam opens
    // again as it was saved.
    decide(&mut p, 1, Decision::Option(0));
    decide(&mut p, 2, Decision::Multi(vec![]));
    decide(&mut p, 3, Decision::Student(own(7).unwrap()));
    add(&mut p, dir, "day1");
    kept(&p, &[]);
    let (root, booklets) = (p.root().unwrap(), p.session.booklets.clone());
    p.close().unwrap();
    let p = ExamProject::open(&root, "principal:test").unwrap();
    assert_eq!(p.session.booklets, booklets);
}

/// Peak resident memory of this process in KiB (Linux `/proc/self/status`), after resetting
/// the high-water mark when `reset` (writing 5 to `clear_refs`).
fn peak_rss_kib(reset: bool) -> Option<u64> {
    if reset {
        std::fs::write("/proc/self/clear_refs", "5").ok()?;
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// A 500-page scanner PDF (`omr-sim` own forms, 200-dpi JPEG pages) graded through the whole
/// application at 4 threads, store and exports included: decoded pages are not retained (the
/// peak memory grows far less than one decoded page per page), throughput holds (≥ the A2
/// floor in release) and nothing is read silently wrong. `scripts/acceptance.sh` runs it in
/// release, alone.
#[test]
#[ignore = "500-page corpus: release build, run by scripts/acceptance.sh"]
fn req_a2_a_500_page_pdf_keeps_memory_bounded_and_throughput() {
    let dir = tempfile::tempdir().unwrap();
    let t = Template::build(own_spec()).unwrap();
    let key = ExamKey::from_bytes(OWN_KEY);
    let corpus = dir.path().join("corpus");
    let mut cfg = omr_sim::CorpusConfig::standard(500, 20_261_017);
    cfg.roster = (0..500)
        .map(|i| format!("43{:07}", 1_000 + i * 13))
        .collect();
    omr_sim::corpus::write_corpus(&t, &key, &cfg, &corpus).unwrap();
    let truth: BTreeMap<u32, omr_sim::PageTruth> =
        omr_sim::corpus::read_truth(&corpus.join("truth.jsonl"))
            .unwrap()
            .into_iter()
            .map(|p| (p.booklet, p))
            .collect();
    // One PDF holding every page's JPEG as it is (DCTDecode, not re-encoded).
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus.join("images"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let pages: Vec<PdfImage> = files
        .iter()
        .map(|f| {
            let (w, h) = image::image_dimensions(f).unwrap();
            PdfImage {
                width: w as usize,
                height: h as usize,
                bits: 8,
                data: std::fs::read(f).unwrap(),
                filter: Some("DCTDecode"),
                dpi: 200.0,
                components: 1,
            }
        })
        .collect();
    let bytes = pdf(&pages);
    drop(pages);
    let scans = dir.path().join("scans");
    write(&scans, "batch-500.pdf", &bytes);
    let pdf_mib = bytes.len() as f64 / f64::from(1u32 << 20);
    drop(bytes);
    std::fs::remove_dir_all(corpus.join("images")).unwrap();

    let mut def = own_definition();
    def.roster = Some(
        cfg.roster
            .iter()
            .map(|id| RosterStudent {
                id: id.clone(),
                name: "Student".into(),
                name_ar: String::new(),
                section: "101".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    def.validate().unwrap();
    let base = peak_rss_kib(true);
    let t0 = std::time::Instant::now();
    let out = dir.path().join("out");
    let mut p = ExamProject::grade(&def, &[scans], &options(&out, 4), &|_| {}).unwrap();
    let grade_s = t0.elapsed().as_secs_f64();
    p.export(&out).unwrap();
    let wall_s = t0.elapsed().as_secs_f64();
    let peak = peak_rss_kib(false);
    let s = &p.session;
    assert_eq!((s.pages.len(), s.booklets.len()), (500, 500));
    let (mut auto, mut silent, mut total) = (0usize, 0usize, 0usize);
    for b in &s.booklets {
        for qt in &truth[&b.serial].questions {
            total += 1;
            let qs = &b.questions[usize::from(qt.question)];
            if qs.status == ResponseStatus::Auto {
                auto += 1;
                if !matches!(&qt.expected, omr_sim::Expected::Auto(r) if *r == qs.current) {
                    silent += 1;
                }
            }
        }
    }
    let whole_pps = 500.0 / grade_s;
    // A decoded 200-dpi A4 page is about 3.9 MB: retaining them would cost about 1.9 GB.
    let growth_mib = base
        .zip(peak)
        .map(|(b, p)| p.saturating_sub(b) as f64 / 1024.0);
    let v = serde_json::json!({
        "pages": 500,
        "pdf_mib": pdf_mib,
        "threads": 4,
        "grade_s": grade_s,
        "grade_and_export_s": wall_s,
        "page_stage_pages_per_s": 500.0 / (s.timings.page_stage_ms / 1e3),
        "whole_app_pages_per_s": whole_pps,
        "peak_rss_mib": peak.map(|k| k as f64 / 1024.0),
        "peak_rss_growth_mib": growth_mib,
        "questions": total,
        "auto_accepted": auto,
        "silent_errors": silent,
        "release_build": !cfg!(debug_assertions),
    });
    println!("{v}");
    if let Ok(dir) = std::env::var("OMR_ACCEPT_OUT") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            Path::new(&dir).join("a2-large-pdf-500.json"),
            serde_json::to_vec_pretty(&v).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(silent, 0);
    if let Some(g) = growth_mib {
        assert!(g < 1024.0, "peak memory grew by {g:.0} MiB");
    }
    if !cfg!(debug_assertions) {
        assert!(whole_pps >= 40.0, "{whole_pps:.1} pages/s");
    }
}
