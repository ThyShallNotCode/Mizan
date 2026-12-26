//! The `omr` binary end to end on generated sheets (no real data): templates, sheet rendering,
//! `grade` with a key, roster and CLO file, `review list|resolve` (+ undo), `bench`, and the
//! documented exit codes for bad input.

mod support;

use omr_forms::{ExamKey, Template, TemplateSpec};
use omr_model::{CancelMode, ExamId};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::Unkeepable;

const KEY: [u8; 32] = [0x33; 32];

thread_local! {
    /// This test's private key folder (device key, external checkpoints, exam registry), so
    /// tests that grade the same sheets in parallel never see each other's projects.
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

fn spec() -> TemplateSpec {
    let mut s = TemplateSpec::standard(
        ExamId(uuid::Uuid::from_u128(
            0x0190_1111_2222_7333_8444_0000_0000_0005,
        )),
        30,
        4,
        CancelMode::EraseOnly,
    );
    s.forms = 1;
    s
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// 6 simulated sheets + spec, key, roster and CLO files.
fn fixture(dir: &Path) -> (PathBuf, PathBuf) {
    let t = Template::build(spec()).unwrap();
    let mut cfg = omr_sim::CorpusConfig::standard(6, 5);
    let ids: Vec<String> = (0..6).map(|i| format!("31000{:04}", i * 3 + 1)).collect();
    cfg.roster = ids.clone();
    cfg.threads = 2;
    let corpus = dir.join("corpus");
    omr_sim::corpus::write_corpus(&t, &ExamKey::from_bytes(KEY), &cfg, &corpus).unwrap();
    let specf = dir.join("spec.json");
    std::fs::write(
        &specf,
        serde_json::to_vec(&json!({"template": spec(), "exam_key_hex": hex::encode(KEY)})).unwrap(),
    )
    .unwrap();
    let mut key = String::from("question,A\n");
    for q in 1..=30 {
        key.push_str(&format!("{q},{}\n", ["A", "B", "C", "D"][q % 4]));
    }
    std::fs::write(dir.join("key.csv"), key).unwrap();
    let mut roster = String::from("student_id,name,section\n");
    for (i, id) in ids.iter().enumerate() {
        roster.push_str(&format!("{id},Test {i},10{}\n", i % 2));
    }
    std::fs::write(dir.join("roster.csv"), roster).unwrap();
    std::fs::write(
        dir.join("clo.csv"),
        "clo,domain,title,plo,questions,weight\nCLO1,K,Know,K1,1-15,1\nCLO2,S,Do,S1,16-30,1\n",
    )
    .unwrap();
    // A corrupt scan joins the batch: CAP-001 on that page, the batch continues.
    std::fs::write(
        corpus.join("images").join("zz-broken.jpg"),
        b"\xff\xd8 broken",
    )
    .unwrap();
    (corpus.join("images"), specf)
}

#[test]
fn omr_cli_grades_reviews_and_benches() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = ok(&omr(&["templates"]));
    assert!(out.contains("iau-ccsit-v1"));
    let ex: Value = serde_json::from_str(&ok(&omr(&["templates", "--example-spec"]))).unwrap();
    assert!(ex["template"]["questions"].is_number());
    let (images, specf) = fixture(d);

    // Sheet rendering.
    let pdf = d.join("sheets.pdf");
    ok(&omr(&[
        "sheet",
        "render",
        "--spec",
        p(&specf),
        "--out",
        p(&pdf),
        "--copies",
        "2",
    ]));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));

    // Grading.
    let outd = d.join("out");
    let g = ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--roster",
        p(&d.join("roster.csv")),
        "--clo",
        p(&d.join("clo.csv")),
        "--id-scheme",
        "digits:9",
        "--out",
        p(&outd),
        "--threads",
        "2",
        "--snapshot-time",
        "2026-10-16T09:00:00Z",
        "--quiet",
    ]));
    assert!(g.contains("7 page(s) → 6 booklet(s)"), "{g}");
    // The page held out is named with its reason and what to do (R10).
    assert!(g.contains("1 page(s) not graded"), "{g}");
    let held = g
        .lines()
        .find(|l| l.contains("zz-broken.jpg"))
        .unwrap_or_else(|| panic!("no line for the broken scan: {g}"));
    assert!(
        held.contains("CAP-001") && held.contains("rescan"),
        "{held}"
    );
    for f in [
        "results.csv",
        "results.xlsx",
        "item_analysis.csv",
        "tp154_a1.csv",
        "tp154_b1.csv",
        "report.html",
        "review_queue.json",
        "manifest.json",
    ] {
        assert!(outd.join(f).is_file(), "{f}");
    }
    // Grading into the same folder again is refused (exit 3).
    let again = omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--out",
        p(&outd),
    ]);
    assert_eq!(again.status.code(), Some(3));

    // Review.
    let list: Value = serde_json::from_str(&ok(&omr(&[
        "review",
        "list",
        "--project",
        p(&outd),
        "--json",
    ])))
    .unwrap();
    let items: Vec<Value> = list["lanes"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|v| v.as_array().unwrap().clone())
        .collect();
    let open_before = list["open"].as_u64().unwrap();
    let cap = items
        .iter()
        .find(|i| i["code"] == "CAP-001")
        .expect("the corrupt scan is a Capture item");
    assert_eq!(cap["lane"], "Capture");
    let first = items.iter().find(|i| i["kind"] == "Mark").unwrap_or(cap);
    {
        let id = first["id"].as_u64().unwrap().to_string();
        let decision = if first["kind"] == "Mark" {
            let s = first["suggestion"].as_str().unwrap_or("blank").to_string();
            if s.starts_with("multi") {
                s.replace("multi ", "multi:")
            } else {
                s
            }
        } else {
            "ack".to_string()
        };
        ok(&omr(&[
            "review",
            "resolve",
            "--project",
            p(&outd),
            "--item",
            &id,
            "--decision",
            &decision,
        ]));
        let after: Value = serde_json::from_str(&ok(&omr(&[
            "review",
            "list",
            "--project",
            p(&outd),
            "--json",
        ])))
        .unwrap();
        assert_eq!(after["open"].as_u64().unwrap(), open_before - 1);
        ok(&omr(&[
            "review",
            "resolve",
            "--project",
            p(&outd),
            "--undo",
        ]));
        let undone: Value = serde_json::from_str(&ok(&omr(&[
            "review",
            "list",
            "--project",
            p(&outd),
            "--json",
        ])))
        .unwrap();
        assert_eq!(undone["open"].as_u64().unwrap(), open_before);
        // A decision the item cannot take is a review error (exit 6).
        let bad = omr(&[
            "review",
            "resolve",
            "--project",
            p(&outd),
            "--item",
            &id,
            "--decision",
            "student:123",
            "--no-export",
        ]);
        assert_eq!(
            bad.status.code(),
            Some(6),
            "{}",
            String::from_utf8_lossy(&bad.stderr)
        );
    }
    let txt = ok(&omr(&["review", "list", "--project", p(&outd)]));
    assert!(txt.contains("open item(s)"));

    // Benchmark (small).
    let bench_json = d.join("bench.json");
    ok(&omr(&[
        "bench",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--threads",
        "1,2",
        "--first",
        "3",
        "--scratch",
        p(&d.join("scratch")),
        "--out",
        p(&bench_json),
    ]));
    let b: Value = serde_json::from_slice(&std::fs::read(&bench_json).unwrap()).unwrap();
    assert_eq!(b["runs"].as_array().unwrap().len(), 2);
    assert!(b["ttfr"]["seconds"].as_f64().unwrap() > 0.0);
}

#[test]
fn omr_cli_exit_codes_for_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("o");
    // Unknown template: definition error (2).
    let o = omr(&[
        "grade",
        p(d),
        "--template",
        "nope",
        "--questions",
        "5",
        "--out",
        p(&out),
    ]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("unknown legacy template"));
    // Missing input: input error (3).
    let o = omr(&[
        "grade",
        p(&d.join("missing.pdf")),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "29",
        "--out",
        p(&out),
    ]);
    assert_eq!(o.status.code(), Some(3));
    // Too many questions for the sheet (2).
    let o = omr(&[
        "grade",
        p(d),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "120",
        "--out",
        p(&out),
    ]);
    assert_eq!(o.status.code(), Some(2));
    // Review of a folder without a graded exam: not found (7).
    let o = omr(&["review", "list", "--project", p(d)]);
    assert_eq!(o.status.code(), Some(7));
    // A bad snapshot time is refused before any work (2), leaving no project behind.
    let o = omr(&[
        "grade",
        p(d),
        "--template",
        "iau-ccsit-v1",
        "--questions",
        "29",
        "--snapshot-time",
        "17/10/2026",
        "--out",
        p(&out),
    ]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!out.join("project.omrproj").exists());
    // A form the legacy sheet cannot bubble (2); an ID scheme of 0 digits (2).
    for extra in [["--forms", "A,E"], ["--id-scheme", "digits:0"]] {
        let mut args = vec![
            "grade",
            p(d),
            "--template",
            "iau-ccsit-v1",
            "--questions",
            "29",
            "--out",
            p(&out),
        ];
        args.extend(extra);
        assert_eq!(omr(&args).status.code(), Some(2), "{extra:?}");
    }
    // clap usage errors exit 2, also for review flags that exclude each other.
    assert_eq!(omr(&["grade"]).status.code(), Some(2));
    assert_eq!(
        omr(&[
            "review",
            "resolve",
            "--project",
            p(d),
            "--undo",
            "--item",
            "1"
        ])
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        omr(&[
            "review",
            "resolve",
            "--project",
            p(d),
            "--item",
            "1",
            "--defer",
            "--decision",
            "A"
        ])
        .status
        .code(),
        Some(2)
    );
}

/// Own-form first use with default flags (SEC-04, SEC-06, CR-12): `--example-spec` names a
/// fresh exam each time with the IAU 10-digit ID grid; rendering a spec without a key mints a
/// new exam ID and key into a private file (never beside the PDF, never overwritten); grading
/// with that file and no `--id-scheme` reads the grid under the matching scheme; and a second
/// project for the same exam is refused unless `--reuse-exam-id`.
#[test]
fn own_form_first_use_with_default_flags() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a: Value = serde_json::from_str(&ok(&omr(&["templates", "--example-spec"]))).unwrap();
    let b: Value = serde_json::from_str(&ok(&omr(&["templates", "--example-spec"]))).unwrap();
    assert_ne!(a["template"]["exam"], b["template"]["exam"]);
    assert_eq!(a["template"]["id_digits"], 10);
    let mut spec: TemplateSpec = serde_json::from_value(a["template"].clone()).unwrap();
    spec.questions = 20;
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec})).unwrap(),
    )
    .unwrap();

    // Render: a new exam ID and key in the private key folder; nothing beside the PDF.
    let pdfs = d.join("print");
    std::fs::create_dir_all(&pdfs).unwrap();
    let r = omr(&[
        "sheet",
        "render",
        "--spec",
        p(&bare),
        "--out",
        p(&pdfs.join("sheets.pdf")),
    ]);
    ok(&r);
    let names: Vec<String> = std::fs::read_dir(&pdfs)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["sheets.pdf".to_string()]);
    let keys = KEY_DIR.with(|k| k.path().join("exam-keys"));
    let keyf = std::fs::read_dir(&keys)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&keyf).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }
    let kj: Value = serde_json::from_slice(&std::fs::read(&keyf).unwrap()).unwrap();
    assert_ne!(
        kj["template"]["exam"], a["template"]["exam"],
        "a fresh exam ID"
    );
    assert!(String::from_utf8_lossy(&r.stderr).contains(p(&keyf)));
    // An explicit key file is never overwritten without --new-key.
    let mine = d.join("mine.json");
    let again_pdf = pdfs.join("again.pdf");
    let render_to = |extra: &[&str]| {
        let mut args = vec![
            "sheet",
            "render",
            "--spec",
            p(&bare),
            "--out",
            p(&again_pdf),
            "--key-out",
            p(&mine),
        ];
        args.extend_from_slice(extra);
        omr(&args)
    };
    ok(&render_to(&[]));
    let first = std::fs::read(&mine).unwrap();
    let again = render_to(&[]);
    assert_eq!(again.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&again.stderr).contains("--new-key"));
    assert_eq!(std::fs::read(&mine).unwrap(), first);
    ok(&render_to(&["--new-key"]));
    assert_ne!(std::fs::read(&mine).unwrap(), first);

    // Scans of the rendered exam, students with IAU numbers, graded with default flags.
    let t = Template::build(serde_json::from_value(kj["template"].clone()).unwrap()).unwrap();
    let key: [u8; 32] = hex::decode(kj["exam_key_hex"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let mut cfg = omr_sim::CorpusConfig::standard(4, 9);
    cfg.roster = (0..4).map(|i| format!("22210{:05}", i * 7 + 3)).collect();
    cfg.threads = 2;
    omr_sim::corpus::write_corpus(&t, &ExamKey::from_bytes(key), &cfg, &d.join("c")).unwrap();
    let images = d.join("c").join("images");
    let grade = |out: &str, extra: &[&str]| {
        let mut args = vec![
            "grade",
            p(&images),
            "--spec",
            p(&keyf),
            "--questions",
            "20",
            "--infer-key",
            "--out",
            out,
            "--quiet",
        ];
        args.extend_from_slice(extra);
        omr(&args)
    };
    let out1 = d.join("g1");
    let g = ok(&grade(p(&out1), &[]));
    assert!(g.contains("4 page(s) → 4 booklet(s)"), "{g}");
    let s: Value =
        serde_json::from_slice(&std::fs::read(out1.join("summary-INFERRED.json")).unwrap())
            .unwrap();
    assert!(
        s["open_items_by_code"].get("IDN-004").is_none(),
        "the 10-digit grid is read under the IAU scheme: {s}"
    );
    // The page-code secret is kept apart from the session snapshot, private to the user.
    let pkg = out1.join("project.omrproj");
    let khex = kj["exam_key_hex"].as_str().unwrap();
    let session = std::fs::read_to_string(pkg.join("cache").join("session.json")).unwrap();
    assert!(
        !session.contains(khex),
        "the snapshot holds the page-code key"
    );
    let secret = pkg.join("secrets").join("page-code-key.hex");
    assert_eq!(std::fs::read_to_string(&secret).unwrap().trim(), khex);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }
    // Reopened, the exam still verifies its pages (crops re-read them with the secret).
    ok(&omr(&[
        "review",
        "list",
        "--project",
        p(&out1),
        "--crops",
        p(&d.join("crops")),
    ]));
    // The same exam's sheets into a second project: refused, then allowed on purpose.
    let out2 = d.join("g2");
    let e = grade(p(&out2), &[]);
    assert_eq!(e.status.code(), Some(2));
    let msg = String::from_utf8_lossy(&e.stderr);
    assert!(
        msg.contains("already graded into") && msg.contains("omr add"),
        "{msg}"
    );
    assert!(!out2.join("project.omrproj").exists());
    ok(&grade(p(&out2), &["--reuse-exam-id"]));
    // An explicit scheme that disagrees with the printed grid is refused before grading.
    let e = grade(
        p(&d.join("g3")),
        &["--id-scheme", "digits:9", "--reuse-exam-id"],
    );
    assert_eq!(e.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&e.stderr).contains("ID grid has 10 digits"));
}

/// A spec saved by Windows PowerShell 5.1, whose `>` writes `omr templates --example-spec >
/// spec.json` as UTF-16 with a byte-order mark and Windows line ends, renders as the spec it
/// holds: the exam's key file keeps that spec, under the new exam's ID.
#[test]
fn sheet_render_reads_a_utf16_spec() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let example = ok(&omr(&["templates", "--example-spec"]));
    let mut utf16 = vec![0xFF, 0xFE];
    for unit in example.replace('\n', "\r\n").encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    let specf = d.join("spec.json");
    std::fs::write(&specf, utf16).unwrap();
    let (pdf, keyf) = (d.join("sheets.pdf"), d.join("exam.json"));
    ok(&omr(&[
        "sheet",
        "render",
        "--spec",
        p(&specf),
        "--out",
        p(&pdf),
        "--key-out",
        p(&keyf),
    ]));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    let mut given: Value = serde_json::from_str(&example).unwrap();
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&keyf).unwrap()).unwrap();
    given["template"]["exam"] = Value::Null;
    kept["template"]["exam"] = Value::Null;
    assert_eq!(kept["template"], given["template"]);
}

/// `omr --version` (and `-V`) names the build: its version, then whether it is a test build and
/// its commit, or that it was built from source; the desktop's Settings name it the same way.
#[test]
fn version_names_the_build() {
    let build = omr_app::build::current();
    for flag in ["--version", "-V"] {
        assert_eq!(ok(&omr(&[flag])), format!("omr {}\n", build.version_text()));
    }
}

/// Without a private key folder (no `OMR_KEY_DIR`, and the variable the user's data folder comes
/// from not set) a bare spec is refused before anything is written: the refusal names that
/// variable, `APPDATA` on Windows and `HOME` elsewhere (a Mac included), and says to pass
/// `--key-out`.
#[test]
fn render_without_a_key_folder_names_the_missing_variable() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let pdf = d.join("sheets.pdf");
    let o = Command::new(env!("CARGO_BIN_EXE_omr"))
        .args(["sheet", "render", "--spec", p(&bare), "--out", p(&pdf)])
        .env_remove("OMR_KEY_DIR")
        .env_remove("APPDATA")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .output()
        .expect("run omr");
    assert_eq!(o.status.code(), Some(2));
    let msg = String::from_utf8_lossy(&o.stderr);
    let var = if cfg!(windows) { "APPDATA" } else { "HOME" };
    assert!(
        msg.contains(&format!("({var} is not set)")) && msg.contains("--key-out"),
        "{msg}"
    );
    assert!(!pdf.exists());
}

/// A file where the private key folder goes (`OMR_KEY_DIR` names a file) is named, with what to
/// do about it, in words: `grade` stops before anything is graded (exit 4), never saying the
/// system's error number or the advice for a folder that cannot be written.
#[test]
fn a_file_where_the_key_folder_goes_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let scans = d.join("scans");
    std::fs::create_dir(&scans).unwrap();
    std::fs::write(scans.join("a.jpg"), b"\xff\xd8 broken").unwrap();
    let keys = d.join("keys");
    std::fs::write(&keys, b"").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_omr"))
        .args([
            "grade",
            p(&scans),
            "--template",
            "iau-ccsit-v1",
            "--questions",
            "29",
            "--out",
            p(&d.join("out")),
            "--quiet",
        ])
        .env("OMR_KEY_DIR", &keys)
        .output()
        .expect("run omr");
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(4), "{err}");
    assert_eq!(
        err.trim_end(),
        format!(
            "omr: project store: device checkpoint key in {0}: {0} is a file, not a folder; move \
             or rename that file",
            keys.display()
        )
    );
}

/// A file where the private key folder keeps its checkpoints (`checkpoints` in `OMR_KEY_DIR`)
/// is named, with what to do about it, in words: `grade` stops as it keeps the graded exam's
/// checkpoint (exit 4), and so does `export` of an exam graded with another key folder, as it
/// opens the exam on Linux and macOS, and as it keeps the checkpoint on Windows (which finds no
/// file below a file: it reads that no checkpoint is held). Never the system's error number, nor
/// the advice for a folder that cannot be written; the file is left as it was.
#[test]
fn a_file_where_the_checkpoints_folder_goes_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let keys = d.join("keys");
    std::fs::create_dir(&keys).unwrap();
    let file = keys.join("checkpoints");
    std::fs::write(&file, b"notes").unwrap();
    let with_file = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_omr"))
            .args(args)
            .env("OMR_KEY_DIR", &keys)
            .output()
            .expect("run omr")
    };
    let grade = |run: &dyn Fn(&[&str]) -> Output, out: &Path| {
        run(&[
            "grade",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--out",
            p(out),
            "--quiet",
        ])
    };
    // The one line the command says, checked whole; the project whose checkpoint file it names
    // (`checkpoints/<project>.json`) is returned.
    let said = |o: &Output, what: &str| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(4), "{err}");
        let project = err
            .trim_end()
            .strip_prefix(&format!(
                "omr: project store: {what} in {}{}",
                file.display(),
                std::path::MAIN_SEPARATOR
            ))
            .and_then(|rest| {
                rest.strip_suffix(&format!(
                    ".json: {} is a file, not a folder; move or rename that file",
                    file.display()
                ))
            })
            .unwrap_or_else(|| panic!("{err}"))
            .to_string();
        assert!(
            uuid::Uuid::parse_str(&project).is_ok(),
            "{project} is no project: {err}"
        );
        project
    };
    said(
        &grade(&with_file, &d.join("out")),
        "cannot keep the checkpoint",
    );
    let graded = d.join("graded");
    ok(&grade(&omr, &graded));
    let marker: Value = serde_json::from_slice(
        &std::fs::read(graded.join("project.omrproj").join("project.omr")).unwrap(),
    )
    .unwrap();
    let what = if cfg!(windows) {
        "cannot keep the checkpoint"
    } else {
        "cannot read the checkpoint"
    };
    assert_eq!(
        said(&with_file(&["export", "--project", p(&graded)]), what),
        marker["project_uuid"].as_str().unwrap()
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"notes", "the file changed");
}

/// A file where the private key folder keeps the keys of new exams (`exam-keys` in
/// `OMR_KEY_DIR`) is named, with what to do about it, in words, as a file where its `exams` or
/// `checkpoints` folder goes is: `sheet render` of a spec without a key stops before it writes any
/// sheet (exit 8), naming the new exam's key file, then that file, never saying only that a file
/// or folder of that name is already there. The file is left as it was.
#[test]
fn a_file_where_the_exam_keys_folder_goes_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let keys = d.join("keys");
    std::fs::create_dir(&keys).unwrap();
    let file = keys.join("exam-keys");
    std::fs::write(&file, b"notes").unwrap();
    let pdf = d.join("sheets.pdf");
    let o = Command::new(env!("CARGO_BIN_EXE_omr"))
        .args(["sheet", "render", "--spec", p(&bare), "--out", p(&pdf)])
        .env("OMR_KEY_DIR", &keys)
        .output()
        .expect("run omr");
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    let exam = err
        .trim_end()
        .strip_prefix(&format!(
            "omr: i/o: {}{}",
            file.display(),
            std::path::MAIN_SEPARATOR
        ))
        .and_then(|rest| {
            rest.strip_suffix(&format!(
                ".json: {} is a file, not a folder; move or rename that file",
                file.display()
            ))
        })
        .unwrap_or_else(|| panic!("{err}"));
    assert!(
        uuid::Uuid::parse_str(exam).is_ok_and(|id| id != spec().exam.0),
        "{exam} is no new exam: {err}"
    );
    assert!(!pdf.exists(), "sheets without their key");
    assert_eq!(std::fs::read(&file).unwrap(), b"notes", "the file changed");
}

/// A scan saved under a student's number (an invented one) that cannot be read: `grade` and
/// `add` list its page as not graded with the number masked to its last three digits, as
/// `review list` shows it, so neither the terminal nor a log of it holds the full number.
#[test]
fn grade_and_add_mask_a_student_number_in_a_scan_name() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let (first, second) = ("2210345601", "2210345602");
    std::fs::write(images.join(format!("{first}.jpg")), b"\xff\xd8 cut short").unwrap();
    // Both streams, progress lines included: what the terminal shows and what a log keeps.
    let shown = |o: &Output| format!("{}{}", ok(o), String::from_utf8_lossy(&o.stderr));
    let outd = d.join("out");
    let g = shown(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--out",
        p(&outd),
    ]));
    assert!(!g.contains(first), "a full student number is shown: {g}");
    let held = g
        .lines()
        .find(|l| l.contains("•••••••601.jpg"))
        .unwrap_or_else(|| panic!("no line for the scan saved under a number: {g}"));
    assert!(
        held.contains("CAP-001") && held.contains("rescan"),
        "{held}"
    );
    // A later batch lists every page held out again, the first batch's too.
    let late = d.join("late");
    std::fs::create_dir_all(&late).unwrap();
    std::fs::write(
        late.join(format!("{second}.jpg")),
        b"\xff\xd8 cut short too",
    )
    .unwrap();
    let a = shown(&omr(&["add", p(&late), "--project", p(&outd)]));
    assert!(
        !a.contains(first) && !a.contains(second),
        "a full student number is shown: {a}"
    );
    for masked in ["•••••••601.jpg", "•••••••602.jpg"] {
        assert!(
            a.lines()
                .any(|l| l.contains("CAP-001") && l.contains(masked)),
            "no line for {masked}: {a}"
        );
    }
}

/// A file error names the file or folder it happened on: the system's text alone ("The system
/// cannot find the path specified") does not say which of a command's paths it means. Sheets
/// written into a folder that does not exist, an output folder below a file, review crops whose
/// manifest cannot be replaced, and an exam registry the private key folder cannot hold are each
/// still a file error (exit 8).
#[test]
fn a_file_error_names_the_path_it_happened_on() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let fails_at = |o: &Output, path: &Path| {
        let msg = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(8), "{msg}");
        assert!(
            msg.contains(p(path)),
            "{} is not named: {msg}",
            path.display()
        );
    };
    let pdf = d.join("no-such-dir").join("sheets.pdf");
    fails_at(
        &omr(&["sheet", "render", "--spec", p(&specf), "--out", p(&pdf)]),
        &pdf,
    );
    let grade = |out: &Path| {
        omr(&[
            "grade",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--out",
            p(out),
            "--quiet",
        ])
    };
    let below_a_file = d.join("key.csv").join("out");
    fails_at(&grade(&below_a_file), &below_a_file);
    // A folder stands in for a manifest that cannot be replaced.
    let outd = d.join("out");
    ok(&grade(&outd));
    let manifest = d.join("crops").join("manifest.json");
    std::fs::create_dir_all(&manifest).unwrap();
    fails_at(
        &omr(&[
            "review",
            "list",
            "--project",
            p(&outd),
            "--crops",
            p(&d.join("crops")),
        ]),
        &manifest,
    );
    // A file stands where the key folder keeps the exams graded on this computer.
    let keys = d.join("keys");
    let registry = keys.join("exams");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(&registry, b"").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_omr"))
        .args([
            "grade",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--out",
            p(&d.join("out2")),
            "--quiet",
        ])
        .env("OMR_KEY_DIR", &keys)
        .output()
        .expect("run omr");
    fails_at(&o, &registry);
}

/// A key file that is not there is said with the path given and what went wrong in words, never
/// with the system's error number: `grade` refuses it as an input it cannot use (exit 3), and
/// `survey` asks for another key file (exit 2).
#[test]
fn a_missing_key_file_is_said_with_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let missing = d.join("keys").join("key.csv");
    // a long number in the temporary folder's name is masked in one of the two
    let masked = omr_app::export::mask_numbers;
    let path = masked(p(&missing));
    let said = |text: &str| {
        assert!(
            masked(text).contains(&format!("{path}: no such file or folder")),
            "{text}"
        );
        assert!(!text.contains("(os error"), "{text}");
    };
    let o = omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&missing),
        "--out",
        p(&d.join("out")),
        "--quiet",
    ]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    said(&err);
    let o = omr(&[
        "survey",
        p(&images),
        "--spec",
        p(&specf),
        "--key",
        p(&missing),
        "--workspace",
        p(d),
        "--quiet",
    ]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(2), "{out}");
    let asked = out
        .lines()
        .find(|l| l.starts_with("question ") && l.contains("(Answer key)"))
        .unwrap_or_else(|| panic!("no question on the key: {out}"));
    said(asked);
}

/// A spec file that is not there is said with the path given and what went wrong in words, never
/// with the system's error number, as an input the command cannot use (exit 3); no sheets are
/// written.
#[test]
fn a_missing_spec_file_is_said_with_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let missing = d.join("specs").join("spec.json");
    let pdf = d.join("sheets.pdf");
    let o = omr(&["sheet", "render", "--spec", p(&missing), "--out", p(&pdf)]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(
        err.contains(&format!("{}: no such file or folder", p(&missing))),
        "{err}"
    );
    assert!(!err.contains("(os error"), "{err}");
    assert!(!pdf.exists());
}

/// A folder given for the spec file (a path completed one step short) is said as a folder, with
/// the path given, on every system: never as a file Mizan is not allowed to use, which is how
/// Windows refuses to read a folder as a file. It is an input the command cannot use (exit 3); no
/// sheets are written.
#[test]
fn a_folder_given_for_the_spec_file_is_said_as_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let specs = d.join("specs");
    std::fs::create_dir(&specs).unwrap();
    let pdf = d.join("sheets.pdf");
    let o = omr(&["sheet", "render", "--spec", p(&specs), "--out", p(&pdf)]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(
        err.contains(&format!("{}: a folder, not a file", p(&specs))),
        "{err}"
    );
    assert!(!err.contains("(os error"), "{err}");
    assert!(!pdf.exists());
}

/// Every command that records who acts checks the name first, as the desktop app checks it: a
/// name the audit log cannot hold (a colon separates the parts of the recorded actor) is a usage
/// error (exit 2) that names the flag, before the command reads, creates or opens anything.
#[test]
fn a_name_the_audit_log_cannot_hold_is_refused_before_anything_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // No exam here and no such file: a command that got that far would say so (exit 7 or 3).
    let exam = d.join("no-exam");
    let file = d.join("no-file.csv");
    let out = d.join("out");
    let commands: [(&str, Vec<&str>); 11] = [
        (
            "--operator",
            vec![
                "grade",
                p(d),
                "--template",
                "iau-ccsit-v1",
                "--questions",
                "29",
                "--out",
                p(&out),
            ],
        ),
        ("--operator", vec!["add", p(d), "--project", p(&exam)]),
        ("--operator", vec!["release", "--project", p(&exam)]),
        (
            "--reviewer",
            vec!["review", "resolve", "--project", p(&exam), "--undo"],
        ),
        ("--operator", vec!["key", "confirm", "--project", p(&exam)]),
        (
            "--operator",
            vec!["key", "replace", "--project", p(&exam), "--key", p(&file)],
        ),
        (
            "--operator",
            vec![
                "key",
                "set",
                "--project",
                p(&exam),
                "--question",
                "1",
                "--answer",
                "B",
            ],
        ),
        (
            "--operator",
            vec![
                "clo",
                "approve",
                "--project",
                p(&exam),
                "--approver",
                "Dr. A",
            ],
        ),
        ("--approver", vec!["clo", "approve", "--project", p(&exam)]),
        (
            "--operator",
            vec!["clo", "replace", "--project", p(&exam), "--clo", p(&file)],
        ),
        (
            "--operator",
            vec![
                "compare",
                "remark",
                "--project",
                p(&exam),
                p(&file),
                "--out",
                p(&out),
            ],
        ),
    ];
    for (flag, mut args) in commands {
        args.extend([flag, "Huda: A"]);
        let o = omr(&args);
        let msg = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {msg}");
        assert!(
            msg.contains(&format!("{flag}: a name cannot hold a colon")),
            "{args:?}: {msg}"
        );
    }
    assert!(!out.exists(), "the output folder was made before the check");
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
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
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
    let _ = Command::new("icacls").arg(dir).args(args).output();
}

/// A folder of scans can hold what a run never reads: a folder this user may not open, and files
/// of other types, such as a phone's HEIC photo or a BMP. Every command that reads scans says so
/// on stderr before its run, also with --quiet, the folder named as given and what was found in
/// it masked as `review list` masks it (a folder or a file saved under a student number never
/// shows it), and the run goes on without them; the files a system keeps beside a user's are not
/// named.
#[test]
fn commands_that_read_scans_say_what_a_folder_leaves_out() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    // The folder as the operator named it, after the exam's date: shown as given.
    let scans = d.join("scans-20261208");
    std::fs::rename(&images, &scans).unwrap();
    for f in ["photo.bmp", "2210345601.heic", "Thumbs.db", ".DS_Store"] {
        std::fs::write(scans.join(f), b"not a scan").unwrap();
    }
    // A student's own folder, saved under an invented number, that this user may not open.
    let theirs = scans.join("2210345602");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("late.jpg"), b"\xff\xd8 cut short").unwrap();
    let locked = Locked::new(&theirs);
    let warning = format!(
        "warning: {} could not be read (",
        scans.join("•••••••602").display()
    );
    let left_out =
        "left out 2 file(s) that are not PDF, JPEG, PNG or TIFF: •••••••601.heic, photo.bmp";
    let says = |o: &Output| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains(left_out), "{err}");
        for hidden in ["2210345601", "2210345602", "Thumbs.db", ".DS_Store"] {
            assert!(!err.contains(hidden), "{hidden} is shown: {err}");
        }
        if locked.is_some() {
            let line = err
                .lines()
                .find(|l| l.starts_with(&warning))
                .unwrap_or_else(|| panic!("no warning for {}: {err}", theirs.display()));
            assert!(
                line.ends_with("): any scans in it are not in this run"),
                "{line}"
            );
        }
    };
    let exam = ["--spec", p(&specf), "--questions", "30"];
    says(&omr(&[
        "survey",
        p(&scans),
        "--spec",
        p(&specf),
        "--workspace",
        p(d),
        "--quiet",
    ]));
    let outd = d.join("out");
    let grade = omr(&[
        &["grade", p(&scans), "--out", p(&outd), "--quiet"][..],
        &exam,
    ]
    .concat());
    says(&grade);
    let g = ok(&grade);
    if locked.is_some() {
        assert!(g.contains("7 page(s) → 6 booklet(s)"), "{g}");
    }
    // Every other command that reads scans, given a folder of files it does not read: it says
    // so, then refuses the folder as one without scans (exit 3).
    let only = d.join("only");
    std::fs::create_dir(&only).unwrap();
    std::fs::write(only.join("photo.bmp"), b"BM").unwrap();
    let one = "left out 1 file(s) that are not PDF, JPEG, PNG or TIFF: photo.bmp";
    let (keys, out2, scratch) = (d.join("keys"), d.join("out2"), d.join("scratch"));
    for args in [
        vec!["add", p(&only), "--project", p(&outd)],
        vec![
            "key",
            "replace",
            "--project",
            p(&outd),
            "--from-key-sheets",
            p(&only),
        ],
        [&["key", "read", p(&only), "--out", p(&keys)][..], &exam].concat(),
        [&["bench", p(&only), "--scratch", p(&scratch)][..], &exam].concat(),
        [
            &[
                "grade",
                p(&scans),
                "--key-sheet",
                p(&only),
                "--out",
                p(&out2),
            ][..],
            &["--reuse-exam-id", "--quiet"],
            &exam,
        ]
        .concat(),
        vec![
            "survey",
            p(&scans),
            "--key-sheet",
            p(&only),
            "--spec",
            p(&specf),
            "--quiet",
        ],
    ] {
        let o = omr(&args);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(3), "{args:?}: {err}");
        assert!(
            err.contains(one) && err.contains("no input files"),
            "{args:?}: {err}"
        );
    }
}

/// A render that fails leaves no exam key behind, so that every key file has its sheets: `--copies
/// 0` is a usage error, and so is a spec without a marking convention (exit 2), both refused before
/// anything is written; sheets that cannot be written (into a folder that does not exist, exit 8)
/// take back the key file written for them, in the private key folder or at `--key-out`, and put
/// back the one `--new-key` was to replace.
#[test]
fn a_render_that_fails_leaves_no_exam_key() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let mut unset = spec();
    unset.cancel_mode = None;
    let no_convention = d.join("no-convention.json");
    std::fs::write(
        &no_convention,
        serde_json::to_vec(&json!({"template": unset})).unwrap(),
    )
    .unwrap();
    let pdf = d.join("sheets.pdf");
    let unwritable = d.join("no-such-dir").join("sheets.pdf");
    let render = |spec: &Path, out: &Path, extra: &[&str]| {
        let mut args = vec!["sheet", "render", "--spec", p(spec), "--out", p(out)];
        args.extend_from_slice(extra);
        omr(&args)
    };
    let keys = KEY_DIR.with(|k| k.path().join("exam-keys"));
    for (o, code) in [
        (render(&bare, &pdf, &["--copies", "0"]), 2),
        (render(&no_convention, &pdf, &[]), 2),
        (render(&bare, &unwritable, &[]), 8),
    ] {
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(code), "{err}");
        assert!(
            std::fs::read_dir(&keys).map_or(true, |mut k| k.next().is_none()),
            "a key file without its sheets: {err}"
        );
    }
    assert!(!pdf.exists() && !unwritable.exists());
    let mine = d.join("mine.json");
    let o = render(&bare, &unwritable, &["--key-out", p(&mine)]);
    assert_eq!(o.status.code(), Some(8));
    assert!(!mine.exists(), "a key file without its sheets");
    ok(&render(&bare, &pdf, &["--key-out", p(&mine)]));
    let printed = std::fs::read(&mine).unwrap();
    let o = render(&bare, &unwritable, &["--key-out", p(&mine), "--new-key"]);
    assert_eq!(o.status.code(), Some(8));
    assert_eq!(
        std::fs::read(&mine).unwrap(),
        printed,
        "the key of the printed sheets was replaced by one without sheets"
    );
}

/// A command that a notice or a refusal of `sheet render` and `grade` names quotes a path the
/// system's shell would split, as their next commands do, so that it can be pasted for a folder
/// with a space (`OMR Exams`): `--spec` of a new exam's key file, and `omr add --project` of an
/// exam already graded into the `--out` folder or of the exam the same sheets were graded into.
#[test]
fn the_commands_render_and_grade_name_quote_a_folder_with_a_space() {
    use omr_app::export::shell_arg;
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().join("OMR Exams");
    std::fs::create_dir(&d).unwrap();
    let named = |o: &Output, code: i32, command: &str| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(code), "{err}");
        assert!(
            err.contains(command),
            "{command} is not named as it pastes: {err}"
        );
    };
    let bare = d.join("bare.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let key = d.join("exam key.json");
    let render = || {
        omr(&[
            "sheet",
            "render",
            "--spec",
            p(&bare),
            "--out",
            p(&d.join("sheets.pdf")),
            "--key-out",
            p(&key),
        ])
    };
    let spec_arg = format!("`--spec {}`", shell_arg(&key));
    named(&render(), 0, &format!("grade with {spec_arg}"));
    named(&render(), 3, &format!("Render more copies with {spec_arg}"));
    let (images, specf) = fixture(&d);
    let grade = |out: &Path| {
        omr(&[
            "grade",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--key",
            p(&d.join("key.csv")),
            "--out",
            p(out),
            "--quiet",
        ])
    };
    let graded = d.join("cs211 midterm");
    ok(&grade(&graded));
    named(
        &grade(&graded),
        3,
        &format!("`omr add --project {}`", shell_arg(&graded)),
    );
    let package = std::path::absolute(graded.join("project.omrproj")).unwrap();
    named(
        &grade(&d.join("cs211 again")),
        2,
        &format!("`omr add --project {}`", shell_arg(&package)),
    );
}

/// The key that `--new-key` replaces is replaced in one step, never taken away first: a new key
/// that cannot be written leaves the key of the printed sheets in its place, and nothing beside
/// it. A folder that lets a file be deleted but none be added (a deny entry set with `icacls`)
/// stands in for a write that fails; elsewhere a folder that lets one go lets the other.
#[cfg(windows)]
#[test]
fn a_new_key_that_cannot_be_written_leaves_the_key_it_was_to_replace() {
    /// Files may be added to the folder again once dropped.
    struct NoAdding<'a>(&'a Path);
    impl Drop for NoAdding<'_> {
        fn drop(&mut self) {
            icacls(self.0, &["/remove:d", "*S-1-1-0"]);
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let keys = d.join("keys");
    std::fs::create_dir(&keys).unwrap();
    let key = keys.join("exam-key.json");
    let render = |pdf: &Path, extra: &[&str]| {
        let mut args = vec![
            "sheet",
            "render",
            "--spec",
            p(&bare),
            "--out",
            p(pdf),
            "--key-out",
            p(&key),
        ];
        args.extend_from_slice(extra);
        omr(&args)
    };
    ok(&render(&d.join("printed.pdf"), &[]));
    let printed = std::fs::read(&key).unwrap();
    let again = d.join("again.pdf");
    let o = {
        let _no_adding = NoAdding(&keys);
        icacls(&keys, &["/deny", "*S-1-1-0:(WD)"]);
        if std::fs::write(keys.join("probe"), b"").is_ok() {
            eprintln!("skipped: this user adds a file to the folder even so");
            return;
        }
        render(&again, &["--new-key"])
    };
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    assert!(err.contains(p(&key)), "the key file is not named: {err}");
    let now = std::fs::read(&key);
    assert!(
        now.as_ref().is_ok_and(|k| *k == printed),
        "the key of the printed sheets was lost: {:?}",
        now.map(|k| k.len())
    );
    let left: Vec<String> = std::fs::read_dir(&keys)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["exam-key.json"]);
    assert!(!again.exists());
}

/// Runs `omr` under a limit on the size of the files it may write, of `blocks` blocks: a write
/// past it fails, as on a disk that fills (the signal that would stop `omr` there is ignored).
#[cfg(unix)]
fn omr_with_size_limit(blocks: u64, args: &[&str]) -> Output {
    Command::new("sh")
        .arg("-c")
        .arg(format!(
            "trap '' XFSZ; ulimit -f {blocks} && exec \"$0\" \"$@\""
        ))
        .arg(env!("CARGO_BIN_EXE_omr"))
        .args(args)
        .env("OMR_KEY_DIR", KEY_DIR.with(|d| d.path().to_path_buf()))
        .output()
        .expect("run omr under a file size limit")
}

/// A limit for [`omr_with_size_limit`] that lets a file of `small` bytes be written and stops one
/// of `large` bytes: `ulimit -f` counts blocks of 512 bytes in a POSIX shell, of 1024 bytes in
/// bash outside POSIX mode, and the limit holds for either.
#[cfg(unix)]
fn size_limit(small: u64, large: u64) -> u64 {
    let blocks = small / 512 + 1;
    assert!(
        blocks * 1024 < large,
        "{large} bytes are too few to stop beside {small}"
    );
    blocks
}

/// A sheets PDF is written whole or not at all. A render stopped partway through its PDF (a limit
/// on the size of the files it may write lets the key file be written and stops the PDF, as a
/// disk that fills would) exits 8 naming the PDF, and leaves nothing at `--out`, no copy beside
/// it and no key file without its sheets.
#[cfg(unix)]
#[test]
fn sheet_render_never_leaves_a_cut_off_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
    // A render without a limit gives the sizes of a key file and of its sheets.
    let whole = d.join("whole.pdf");
    let whole_key = d.join("whole.json");
    ok(&omr(&[
        "sheet",
        "render",
        "--spec",
        p(&bare),
        "--out",
        p(&whole),
        "--key-out",
        p(&whole_key),
    ]));
    let blocks = size_limit(size(&whole_key), size(&whole));
    let pdf = d.join("sheets.pdf");
    let key = d.join("key.json");
    let o = omr_with_size_limit(
        blocks,
        &[
            "sheet",
            "render",
            "--spec",
            p(&bare),
            "--out",
            p(&pdf),
            "--key-out",
            p(&key),
        ],
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    assert!(err.contains(p(&pdf)), "the PDF is not named: {err}");
    assert!(
        !pdf.exists(),
        "a cut-off PDF was left: {} of {} bytes",
        size(&pdf),
        size(&whole)
    );
    assert!(
        !d.join("sheets.pdf.tmp").exists(),
        "a copy of the PDF was left beside it"
    );
    assert!(!key.exists(), "a key file without its sheets: {err}");
}

/// A `--new-key` render whose sheets cannot be written puts back the key file it replaced; when
/// that cannot be done either, it says so, naming the key file, which then holds the new key.
/// A limit on the size of the files the render may write stands in for a disk that fills: it lets
/// the new key be written, and stops the PDF and the key to put back (its file is made larger
/// with spaces, which a key file may end with).
#[cfg(unix)]
#[test]
fn a_replaced_key_that_cannot_be_put_back_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bare = d.join("spec.json");
    std::fs::write(
        &bare,
        serde_json::to_vec(&json!({"template": spec()})).unwrap(),
    )
    .unwrap();
    let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
    let key = d.join("key.json");
    let printed_pdf = d.join("printed.pdf");
    ok(&omr(&[
        "sheet",
        "render",
        "--spec",
        p(&bare),
        "--out",
        p(&printed_pdf),
        "--key-out",
        p(&key),
    ]));
    let blocks = size_limit(size(&key), size(&printed_pdf));
    let mut printed = std::fs::read(&key).unwrap();
    printed.resize(printed.len() + 1024 * blocks as usize, b' ');
    std::fs::write(&key, &printed).unwrap();
    let pdf = d.join("sheets.pdf");
    let o = omr_with_size_limit(
        blocks,
        &[
            "sheet",
            "render",
            "--spec",
            p(&bare),
            "--out",
            p(&pdf),
            "--key-out",
            p(&key),
            "--new-key",
        ],
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    assert!(
        err.contains(&format!(
            "omr: {}: the old key could not be put back",
            key.display()
        )),
        "the key file that was not put back is not named: {err}"
    );
    let exam = |bytes: &[u8]| {
        let v: Value = serde_json::from_slice(bytes).unwrap();
        v["template"]["exam"].clone()
    };
    assert_ne!(
        exam(&std::fs::read(&key).unwrap()),
        exam(&printed),
        "the key file does not hold the new key it was said to"
    );
    assert!(!pdf.exists());
}

/// `grade` and `key read` make their output folder before they look for the scans: a run that
/// fails takes away the folders it made, so that nothing is left to tidy up, and leaves a folder
/// that was there before.
#[test]
fn a_run_that_fails_takes_away_the_output_folder_it_made() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let scans = d.join("scans");
    let there = d.join("there");
    std::fs::create_dir(&scans).unwrap();
    std::fs::create_dir(&there).unwrap();
    let made = d.join("new").join("out");
    let exam = ["--template", "iau-ccsit-v1", "--questions", "29"];
    for cmd in [&["grade"][..], &["key", "read"][..]] {
        for out in [&made, &there] {
            let args = [cmd, &[p(&scans), "--out", p(out)][..], &exam[..]].concat();
            let o = omr(&args);
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(3), "{args:?}: {err}");
            assert!(err.contains("no input files"), "{args:?}: {err}");
        }
        assert!(!d.join("new").exists(), "{cmd:?} left the folders it made");
        assert!(there.is_dir(), "{cmd:?} took away a folder it did not make");
    }
}

/// `export --out` and `review list --crops` into a sync folder are refused before their folder
/// is made, so nothing is made there: also when the folder is named from a folder inside the sync
/// folder (`--out results`), which is checked where it will be.
#[test]
fn an_export_refused_in_a_sync_folder_makes_no_folder_there() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    // a sync client's marker, as the location check's own tests fake one, above the folder the
    // commands run in
    let sync = d.join("sync");
    let here = sync.join("exams");
    std::fs::create_dir_all(&here).unwrap();
    std::fs::write(sync.join(".sync_1234.db"), b"").unwrap();
    let new = sync.join("new");
    let (results, crops) = (new.join("results"), new.join("crops"));
    for args in [
        &["export", "--project", p(&outd), "--out", p(&results)][..],
        &["export", "--project", p(&outd), "--out", "results"][..],
        &[
            "review",
            "list",
            "--project",
            p(&outd),
            "--crops",
            p(&crops),
        ][..],
        &["review", "list", "--project", p(&outd), "--crops", "crops"][..],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_omr"))
            .args(args)
            .current_dir(&here)
            .env("OMR_KEY_DIR", KEY_DIR.with(|k| k.path().to_path_buf()))
            .output()
            .expect("run omr");
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(4), "{args:?}: {err}");
        assert!(err.contains("SYS-015"), "{args:?}: {err}");
    }
    let made: Vec<PathBuf> = [new, here.join("results"), here.join("crops")]
        .into_iter()
        .filter(|f| f.exists())
        .collect();
    assert!(
        made.is_empty(),
        "the refused exports made these folders: {made:?}"
    );
}

/// The sequence number of the latest checkpoint this computer keeps, outside the exam folder, of
/// the one exam this test graded.
fn device_checkpoint_seq() -> u64 {
    checkpoint_seq(&KEY_DIR.with(|k| k.path().to_path_buf()))
}

/// The sequence number of the latest checkpoint kept in the key folder `keys`, outside the exam
/// folder, of the one exam graded with it.
fn checkpoint_seq(keys: &Path) -> u64 {
    let dir = keys.join("checkpoints");
    let files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|f| f.extension().is_some_and(|x| x == "json"))
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let cp: Value = serde_json::from_slice(&std::fs::read(&files[0]).unwrap()).unwrap();
    cp["seq"].as_u64().unwrap()
}

/// What `review list` records, the student numbers shown in full (`--reveal`) or the crops written
/// (`--crops`), is signed into a checkpoint that the computer keeps outside the exam folder, as
/// every change is, so that taking the record out of the audit log is found; a plain listing
/// records nothing and signs nothing.
#[test]
fn what_review_list_records_is_signed_into_a_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    let list = |extra: &[&str]| {
        let mut args = vec!["review", "list", "--project", p(&outd)];
        args.extend_from_slice(extra);
        ok(&omr(&args));
        device_checkpoint_seq()
    };
    let graded = device_checkpoint_seq();
    assert_eq!(list(&[]), graded, "a plain listing signed a checkpoint");
    let revealed = list(&["--reveal"]);
    assert!(revealed > graded, "the reveal is not in a checkpoint");
    let crops = d.join("crops");
    assert!(
        list(&["--crops", p(&crops)]) > revealed,
        "the crops are not in a checkpoint"
    );
}

/// A change is saved before its result files are written. When they cannot be written (a folder
/// stands where a file goes, as a workbook open in Excel stands in the way on Windows), the
/// command fails (exit 8) saying that the change is kept, so that it is not made a second time,
/// and how to write the files once the cause is fixed; the same for a graded exam.
#[test]
fn a_saved_change_whose_files_cannot_be_written_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    let xlsx = outd.join("results.xlsx");
    std::fs::create_dir_all(&xlsx).unwrap();
    let next = format!(
        "Fix the cause below, then run: omr export --project {}",
        omr_app::export::shell_arg(&outd)
    );
    let saved = |o: &Output, what: &str| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(8), "{err}");
        assert!(
            err.contains(&format!(
                "omr: {what} is saved; only the result files were not written. {next}"
            )) && err.contains("results.xlsx could not be written"),
            "{err}"
        );
    };
    let g = omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--out",
        p(&outd),
        "--quiet",
    ]);
    saved(&g, "the graded exam");
    let open = || {
        let list: Value = serde_json::from_str(&ok(&omr(&[
            "review",
            "list",
            "--project",
            p(&outd),
            "--json",
        ])))
        .unwrap();
        let cap = list["lanes"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|v| v.as_array().unwrap().clone())
            .find(|i| i["code"] == "CAP-001")
            .map(|i| i["id"].as_u64().unwrap());
        (list["open"].as_u64().unwrap(), cap)
    };
    let (before, cap) = open();
    let cap = cap.expect("the corrupt scan is a Capture item").to_string();
    let r = omr(&[
        "review",
        "resolve",
        "--project",
        p(&outd),
        "--item",
        &cap,
        "--decision",
        "ack",
    ]);
    saved(&r, "the change");
    assert_eq!(open(), (before - 1, None), "the decision was not kept");
    std::fs::remove_dir(&xlsx).unwrap();
    let out = ok(&omr(&["export", "--project", p(&outd)]));
    assert!(xlsx.is_file());
    // the files to open to read or print are named; the CSVs are for other programs
    assert!(
        out.contains(
            "to read or print: results.xlsx, report.html (the .csv files are for other programs)"
        ),
        "{out}"
    );
}

/// Scans added while this computer cannot keep the exam's checkpoint outside the exam folder: the
/// run is saved whole before the checkpoint is kept, so `add` fails (exit 4) saying what was added
/// and saved, so that the scans are not added a second time, that the result files were not
/// written, and how to write them once the cause, said below it, is fixed. Then the exam is the
/// one the run saved: exported, its results hold the students added.
#[test]
fn scans_added_whose_checkpoint_cannot_be_kept_are_said_to_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    // Two students' sheets come later.
    let late = d.join("late");
    std::fs::create_dir(&late).unwrap();
    for f in std::fs::read_dir(&images).unwrap() {
        let f = f.unwrap().path();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("sheet_000004") || name.starts_with("sheet_000005") {
            std::fs::rename(&f, late.join(name)).unwrap();
        }
    }
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    let rows = || {
        std::fs::read_to_string(outd.join("results.csv"))
            .unwrap()
            .lines()
            .count()
    };
    let graded = rows();
    let keys = KEY_DIR.with(|k| k.path().to_path_buf());
    let Some(unkeepable) = Unkeepable::new(&keys) else {
        return;
    };
    let o = omr(&["add", p(&late), "--project", p(&outd), "--quiet"]);
    drop(unkeepable);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(4), "{err}");
    let said: Vec<&str> = err.lines().collect();
    assert_eq!(said.len(), 2, "{err}");
    assert!(
        said[0].starts_with("omr: the scans are added and saved as batch-2 (booklets 4 → 6, ")
            && said[0].ends_with(&format!(
                "), but the result files were not written. Fix the cause below, then run: omr \
                 export --project {}",
                omr_app::export::shell_arg(&outd)
            )),
        "{err}"
    );
    assert!(
        said[1].starts_with(
            "omr: project store: the scans were added and saved, but this computer's copy of the \
             exam's checkpoint was not kept: cannot keep the checkpoint in "
        ),
        "{err}"
    );
    ok(&omr(&["export", "--project", p(&outd)]));
    assert_eq!(
        rows(),
        graded + 2,
        "the students added are not in the results"
    );
}

/// The sheets of an own exam are claimed for it on this computer once it is graded, so that a
/// second exam that reuses their spec and key is refused. A claim that cannot be recorded (a file
/// stands where the key folder keeps the exams graded on this computer) stops nothing: the exam
/// is exported and closed, its checkpoint signed as for an exam whose claim is recorded, and the
/// command fails (exit 8) saying that the exam is saved, what goes unchecked, and the cause,
/// naming that file and what to do about it, in words. When the result files cannot be written
/// either, both are said.
#[test]
fn a_failed_claim_still_leaves_a_saved_exam() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let keys = d.join("keys");
    std::fs::create_dir(&keys).unwrap();
    let registry = keys.join("exams");
    std::fs::write(&registry, b"").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_omr"))
            .args(args)
            .env("OMR_KEY_DIR", &keys)
            .output()
            .expect("run omr")
    };
    let grade_with = |run: &dyn Fn(&[&str]) -> Output, out: &Path| {
        run(&[
            "grade",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--key",
            p(&d.join("key.csv")),
            "--out",
            p(out),
            "--quiet",
        ])
    };
    let grade = |out: &Path| grade_with(&run, out);
    let not_claimed = |out: &Path| {
        format!(
            "omr: the graded exam is saved, but this computer could not record that its sheets \
             were graded into {}, so grading them into another folder would not be refused. Fix \
             the cause below",
            out.display()
        )
    };
    // The cause names the record of the exam that the key folder was to hold, then the file that
    // stands where the folder of these records goes, with what to do about it.
    let cause = format!(
        "omr: i/o: {}: {} is a file, not a folder; move or rename that file",
        registry.join(format!("{}.json", spec().exam)).display(),
        registry.display()
    );
    let outd = d.join("out");
    let o = grade(&outd);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    assert_eq!(
        err.lines().collect::<Vec<_>>(),
        [not_claimed(&outd).as_str(), cause.as_str()]
    );
    assert!(
        outd.join("results.xlsx").is_file(),
        "the result files were not written: {err}"
    );
    // The same sheets graded with this test's own key folder, where the claim is recorded, give
    // the checkpoint of an exam exported and closed: closing signs one after the export's.
    ok(&grade_with(&omr, &d.join("control")));
    assert_eq!(
        checkpoint_seq(&keys),
        device_checkpoint_seq(),
        "the exam was not exported and closed: the checkpoint kept of it is not the one a grade \
         whose claim is recorded leaves"
    );
    ok(&run(&["review", "list", "--project", p(&outd)]));
    let out2 = d.join("out2");
    std::fs::create_dir_all(out2.join("results.xlsx")).unwrap();
    let o = grade(&out2);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(8), "{err}");
    assert!(
        err.contains(&not_claimed(&out2))
            && err.lines().any(|l| l == cause)
            && err.contains("the graded exam is saved; only the result files were not written")
            && err.contains("results.xlsx could not be written"),
        "{err}"
    );
}

/// Takes away the right to add a file or a folder to a folder until dropped, while what it holds
/// can still be read and written: its write permission on Unix, a deny entry for everyone on
/// Windows (where a read-only folder still takes new files). `None` where something can be added
/// to it even so (as root).
struct Unwritable(PathBuf);

impl Unwritable {
    fn new(dir: &Path) -> Option<Self> {
        let made = Unwritable(dir.to_path_buf());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        }
        #[cfg(windows)]
        icacls(dir, &["/deny", "*S-1-1-0:(AD,WD)"]);
        let probe = dir.join("probe");
        let added = std::fs::write(&probe, b"").is_ok() || std::fs::create_dir(&probe).is_ok();
        let _ = std::fs::remove_file(&probe);
        let _ = std::fs::remove_dir(&probe);
        (!added).then_some(made)
    }
}

impl Drop for Unwritable {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
        }
        #[cfg(windows)]
        icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
    }
}

/// A claim that the private key folder cannot hold for another reason than a file in the way is
/// said as a checkpoint that cannot be kept there is: the system's reason in words, then what to
/// do about the folder. It names the folder that keeps the exams graded on this computer when
/// Mizan may not make it (where the system lets the test take that right away) or may not write
/// in it, never the copy a record is written to first, and the exam's record when it cannot be
/// put in place (a folder stands there). Each time the exam is saved and its result files
/// written, and the command fails as for any file error (exit 8), saying that the exam is saved
/// and what goes unchecked.
#[test]
fn a_claim_the_key_folder_cannot_hold_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let keys = d.join("keys");
    let registry = keys.join("exams");
    let record = registry.join(format!("{}.json", spec().exam));
    // Grades the sheets into `out` and checks what the command says: that the exam is saved but
    // its claim not recorded, then the cause, which names `at` and ends with what to do about the
    // folder. The system's reason, between the two, is returned.
    let reason = |out: &Path, at: &Path| {
        let o = Command::new(env!("CARGO_BIN_EXE_omr"))
            .args([
                "grade",
                p(&images),
                "--spec",
                p(&specf),
                "--questions",
                "30",
                "--key",
                p(&d.join("key.csv")),
                "--out",
                p(out),
                "--quiet",
            ])
            .env("OMR_KEY_DIR", &keys)
            .output()
            .expect("run omr");
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(8), "{err}");
        assert!(
            out.join("results.xlsx").is_file(),
            "the result files were not written: {err}"
        );
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(lines.len(), 2, "{err}");
        assert_eq!(
            lines[0],
            format!(
                "omr: the graded exam is saved, but this computer could not record that its \
                 sheets were graded into {}, so grading them into another folder would not be \
                 refused. Fix the cause below",
                out.display()
            )
        );
        lines[1]
            .strip_prefix(&format!("omr: i/o: {}: ", at.display()))
            .and_then(|rest| {
                rest.strip_suffix(
                    "; make the folder writable by this user only, or set OMR_KEY_DIR to a \
                     private local folder (not a sync or network folder)",
                )
            })
            .unwrap_or_else(|| panic!("{err}"))
            .to_string()
    };
    // A folder where the exam's record goes: the record is named.
    std::fs::create_dir_all(&record).unwrap();
    let why = reason(&d.join("out1"), &record);
    assert!(
        !why.is_empty() && !why.ends_with('.') && !why.contains("(os error"),
        "{why}"
    );
    assert_eq!(
        std::fs::read_dir(&registry).unwrap().count(),
        1,
        "a copy of the record was left"
    );
    std::fs::remove_dir_all(&registry).unwrap();
    // A folder of records that Mizan may not make: named, though it is not there.
    if let Some(_unwritable) = Unwritable::new(&keys) {
        assert_eq!(
            reason(&d.join("out2"), &registry),
            "Mizan is not allowed to use it"
        );
    }
    // One that Mizan may not write in: named, never the copy of the record written first.
    std::fs::create_dir(&registry).unwrap();
    if let Some(_unwritable) = Unwritable::new(&registry) {
        assert_eq!(
            reason(&d.join("out3"), &registry),
            "Mizan is not allowed to use it"
        );
    }
}

/// Every command that writes the result files names the ones to open to read or print, as
/// `export` does: `grade`, and a change that writes them again, such as a key replaced.
#[test]
fn grade_and_a_replaced_key_name_the_files_to_read_or_print() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    let key = d.join("key.csv");
    let read =
        "to read or print: results.xlsx, report.html (the .csv files are for other programs)";
    let g = ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&key),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    assert!(g.contains(read), "{g}");
    let r = ok(&omr(&[
        "key",
        "replace",
        "--project",
        p(&outd),
        "--key",
        p(&key),
    ]));
    assert!(r.contains("re-exported"), "{r}");
    assert!(r.contains(read), "{r}");
}

/// An own sheet prints its marking convention, which its spec names: `grade` takes it from the
/// spec, as the desktop app's New exam does, so a cross-out sheet is graded without
/// `--cancel-mode`. A different one typed is refused naming both, and a spec that names none is
/// refused (exit 2), before the scans are read.
#[test]
fn an_own_sheet_is_graded_under_the_convention_its_spec_prints() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut cross = spec();
    cross.cancel_mode = Some(CancelMode::CrossCancels);
    let t = Template::build(cross.clone()).unwrap();
    let mut cfg = omr_sim::CorpusConfig::standard(3, 11);
    cfg.threads = 2;
    omr_sim::corpus::write_corpus(&t, &ExamKey::from_bytes(KEY), &cfg, &d.join("c")).unwrap();
    let images = d.join("c").join("images");
    let write_spec = |name: &str, spec: &TemplateSpec| {
        let f = d.join(name);
        std::fs::write(
            &f,
            serde_json::to_vec(&json!({"template": spec, "exam_key_hex": hex::encode(KEY)}))
                .unwrap(),
        )
        .unwrap();
        f
    };
    let crossf = write_spec("cross.json", &cross);
    let grade = |scans: &Path, spec: &Path, out: &str, extra: &[&str]| {
        let mut args = vec![
            "grade",
            p(scans),
            "--spec",
            p(spec),
            "--questions",
            "30",
            "--infer-key",
            "--out",
            out,
            "--quiet",
        ];
        args.extend_from_slice(extra);
        omr(&args)
    };
    let outd = d.join("g1");
    ok(&grade(&images, &crossf, p(&outd), &[]));
    let session: Value = serde_json::from_slice(
        &std::fs::read(
            outd.join("project.omrproj")
                .join("cache")
                .join("session.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(session["definition"]["cancel_mode"], "CrossCancels");
    let refused = |o: &Output, why: &str| {
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{err}");
        assert!(err.contains(why), "{err}");
    };
    let g2 = d.join("g2");
    refused(
        &grade(&images, &crossf, p(&g2), &["--cancel-mode", "erase_only"]),
        "--cancel-mode erase_only: the sheets print cross_cancels; leave --cancel-mode out",
    );
    let mut unset = spec();
    unset.cancel_mode = None;
    let unsetf = write_spec("unset.json", &unset);
    refused(
        &grade(&images, &unsetf, p(&g2), &[]),
        "the sheet spec sets no cancel_mode",
    );
    assert!(!g2.exists());
    // The same convention typed is taken: the run goes on to look for the scans.
    let empty = d.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let o = grade(
        &empty,
        &crossf,
        p(&g2),
        &["--cancel-mode", "cross_cancels", "--reuse-exam-id"],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// `omr --help` names the program as it is typed, `omr`, also where its file is `omr.exe`, and
/// ends with the exit codes and examples; a command's help names it the same way.
#[test]
fn help_names_the_program_omr_and_ends_with_the_exit_codes_and_examples() {
    let h = ok(&omr(&["--help"]));
    assert!(h.contains("Usage: omr <COMMAND>"), "{h}");
    assert!(h.contains("Exit codes:") && h.contains("Examples:"), "{h}");
    let g = ok(&omr(&["grade", "--help"]));
    assert!(g.contains("Usage: omr grade "), "{g}");
}

/// A flag or a value a command cannot use is a usage mistake (exit 2), said after `omr: ` with
/// what to write, never as a refused exam definition. A value outside the ones a flag takes,
/// and a sheet given neither by name nor by spec, are refused by the parser, which lists what
/// it takes; nothing is made.
#[test]
fn a_usage_mistake_says_what_to_write_and_is_no_exam_definition() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("o");
    let grade = |extra: &[&str]| {
        let mut args = vec!["grade", p(d), "--questions", "29", "--out", p(&out)];
        args.extend_from_slice(extra);
        omr(&args)
    };
    let refused = |o: &Output| {
        let e = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(2), "{e}");
        assert!(!e.contains("exam definition"), "{e}");
        e
    };
    let e = refused(&grade(&[
        "--template",
        "iau-ccsit-v1",
        "--id-scheme",
        "xyz",
    ]));
    assert_eq!(
        e.trim_end(),
        "omr: --id-scheme xyz: use iau, pnu, ksu or digits:N"
    );
    let e = refused(&grade(&[
        "--template",
        "iau-ccsit-v1",
        "--cancel-mode",
        "xyz",
    ]));
    assert!(
        e.contains("erase_only, cross_cancels, fill_cancels_check"),
        "{e}"
    );
    let e = refused(&grade(&[]));
    assert!(e.contains("--template") && e.contains("--spec"), "{e}");
    assert!(!out.exists());
}

/// A mistake the parser finds starts as every other refusal of the command does, `omr: `,
/// never clap's own `error: `, and keeps clap's words and the usage line after it (exit 2).
#[test]
fn an_unknown_flag_is_said_as_omr_and_exits_2() {
    let o = omr(&["grade", "--frobnicate"]);
    let e = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{e}");
    assert!(
        e.starts_with("omr: unexpected argument '--frobnicate' found"),
        "{e}"
    );
    assert!(!e.contains("error:"), "{e}");
    assert!(e.contains("Usage: omr grade "), "{e}");
}

/// On a graded exam a refusal says what the command takes: a decision `review resolve` does not
/// know lists the decisions it does (exit 2), and a question the exam does not have names the
/// exam's questions (exit 7).
#[test]
fn a_refusal_on_a_graded_exam_says_what_the_command_takes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    let fails = |o: &Output, code: i32| {
        let e = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(code), "{e}");
        e
    };
    let e = fails(
        &omr(&[
            "review",
            "resolve",
            "--project",
            p(&outd),
            "--item",
            "1",
            "--decision",
            "xyz",
            "--no-export",
        ]),
        2,
    );
    assert!(
        e.contains(
            "omr: --decision xyz: use a letter (A, B…), blank, multi:A+C, unreadable, \
             student:ID, not-on-roster, form:B, ack or void"
        ),
        "{e}"
    );
    let e = fails(
        &omr(&[
            "key",
            "set",
            "--project",
            p(&outd),
            "--question",
            "99",
            "--answer",
            "B",
            "--no-export",
        ]),
        7,
    );
    assert!(
        e.contains("question 99: this exam has questions 1 to 30"),
        "{e}"
    );
}

/// `add` grades the exam again over every page and says how it goes, as `grade` does: the pages
/// and workers, every 25th page and the last with the share done, and each step after the
/// pages in words; `--quiet` leaves those lines out.
#[test]
fn add_says_how_the_grading_goes_unless_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--out",
        p(&outd),
        "--quiet",
    ]));
    // A later batch of one scan cut short, other bytes each time.
    let batch = |name: &str| {
        let b = d.join(name);
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(
            b.join(format!("{name}.jpg")),
            [b"\xff\xd8 cut short ".as_slice(), name.as_bytes()].concat(),
        )
        .unwrap();
        b
    };
    let o = omr(&[
        "add",
        p(&batch("late")),
        "--project",
        p(&outd),
        "--no-export",
    ]);
    ok(&o);
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        e.contains("grading the exam again: ") && e.contains(" page(s) on "),
        "{e}"
    );
    assert!(
        e.lines()
            .any(|l| l.starts_with("  ") && l.ends_with(" pages (100 %)")),
        "{e}"
    );
    assert!(e.contains("  matching sheets to students…"), "{e}");
    let o = omr(&[
        "add",
        p(&batch("later")),
        "--project",
        p(&outd),
        "--no-export",
        "--quiet",
    ]);
    ok(&o);
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        !e.contains(" page(s) on ") && !e.contains(" pages ("),
        "{e}"
    );
}

/// `clo approve` checks the approver's name as it checks the operator's: an empty name, or one
/// the audit log cannot hold, is a usage error (exit 2) naming `--approver`, and nothing is
/// recorded, so every imported row still waits. A name it takes is recorded as the desktop app
/// records it.
#[test]
fn clo_approve_checks_the_approver_before_anything_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    // The CLO file of an import: every row waits for the coordinator's approval.
    let clo = d.join("clo-imported.csv");
    std::fs::write(
        &clo,
        "clo,domain,title,plo,questions,weight,status\n\
         CLO1,K,Know,K1,1-15,1,\"imported, needs review\"\n\
         CLO2,S,Do,S1,16-30,1,\"imported, needs review\"\n",
    )
    .unwrap();
    let outd = d.join("out");
    ok(&omr(&[
        "grade",
        p(&images),
        "--spec",
        p(&specf),
        "--questions",
        "30",
        "--key",
        p(&d.join("key.csv")),
        "--clo",
        p(&clo),
        "--out",
        p(&outd),
        "--quiet",
    ]));
    let approve = |name: &str| {
        omr(&[
            "clo",
            "approve",
            "--project",
            p(&outd),
            "--approver",
            name,
            "--no-export",
        ])
    };
    let graded = device_checkpoint_seq();
    for (name, why) in [
        ("", "type the name to record (1 to 64 characters)"),
        ("Dr: A", "a name cannot hold a colon"),
    ] {
        let o = approve(name);
        let e = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{name:?}: {e}");
        assert!(
            e.contains(&format!("omr: --approver: {why}")),
            "{name:?}: {e}"
        );
    }
    assert_eq!(
        device_checkpoint_seq(),
        graded,
        "a refused approval was recorded"
    );
    let a = ok(&approve("  Dr.   A  Coordinator "));
    assert!(
        a.contains("approved 30 imported CLO mapping row(s) as principal:Dr. A Coordinator "),
        "{a}"
    );
}

/// `omr bench` saves its test exam, with copies of the scans, only in the folder `--scratch`
/// names: without it the command is a usage mistake (exit 2) that names the flag, and nothing
/// goes to the system's temporary folder, where a run cut short would leave the copies.
#[test]
fn bench_without_a_scratch_folder_is_refused_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (images, specf) = fixture(d);
    let temp = d.join("temp");
    std::fs::create_dir(&temp).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_omr"))
        .args([
            "bench",
            p(&images),
            "--spec",
            p(&specf),
            "--questions",
            "30",
            "--threads",
            "1",
            "--first",
            "1",
        ])
        .env("OMR_KEY_DIR", KEY_DIR.with(|k| k.path().to_path_buf()))
        .env("TMP", &temp)
        .env("TEMP", &temp)
        .env("TMPDIR", &temp)
        .output()
        .expect("run omr");
    let e = String::from_utf8_lossy(&o.stderr);
    let left: Vec<_> = std::fs::read_dir(&temp)
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    assert!(
        left.is_empty(),
        "the system's temporary folder holds {left:?}: {e}"
    );
    assert_eq!(o.status.code(), Some(2), "{e}");
    assert!(
        e.starts_with("omr: the following required arguments were not provided")
            && e.contains("--scratch <SCRATCH>"),
        "{e}"
    );
}
