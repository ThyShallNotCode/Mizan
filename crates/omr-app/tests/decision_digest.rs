//! The same decisions on every system (spec §23.6, the decision identity of CI-3, at the size of
//! one test; docs/IMPLEMENTATION.md §2 defers the full gate). CI runs the workspace tests on
//! Linux, Windows and macOS (Intel and Apple silicon): each grades the same synthetic pages here
//! and must reach the decisions whose SHA-384 is committed below.
//!
//! The pages, synthetic only:
//! - six IAU sheets drawn by this test on the committed blank form, three as 200-dpi gray PNG
//!   files and three as one 600-dpi bitonal PDF, as the real IAU scans come. The drawing uses
//!   integer arithmetic and IEEE sums, products and quotients only, never a maths-library
//!   function (sine, logarithm and the like), whose last bit may differ between systems, so
//!   every system draws the same pixels, which their own digest checks;
//! - three own-form sheets as `omr-sim` drew and scanned them (standard profile, 200-dpi JPEG),
//!   committed in `tests/fixtures/decision-digest/`. `omr-sim` draws with such functions, so
//!   its pixels are kept in files, not drawn again on each system; the digest of the pixels they
//!   decode to checks the JPEG decoding.
//!
//! What is hashed: one line per decision, sorted, each naming the exam, the file and the page.
//! Each page's status and capture; each sheet's version and how it was found, its hold, section
//! and exam type with its codes, its student-number read, the student, the identity status and
//! its codes; each answer and whether it was accepted or waits for review, with its codes; each
//! review item and the engine's suggestion; each student's exact score and status; the exam's
//! and the batch's codes. A code is the exception code, its sub-reason and its severity. Nothing
//! else: no path, clock time, serial or other internal ID, thread count, log-odds, posterior,
//! measurement or free text, and no number written from a float, so only a changed decision
//! changes the digest.
//!
//! The three digests are compared together, so a failing system reports all three. If the
//! decisions' digest differs on one system only, that system decides differently: its test
//! output holds the listing, to set beside
//! `cargo test -p omr-app --test decision_digest -- --nocapture` on another system. If a page
//! digest differs there too, that system drew or decoded other pixels and decided on them. If a
//! digest differs everywhere, the pipeline or the pages changed: check the listing, then commit
//! the new digest with the change, as a golden.

mod common;

use common::{Marks, PdfImage};
use omr_app::model::{PageStatus, ResponseStatus};
use omr_app::{
    ExamDefinition, ExamProject, FormKey, IdSchemeChoice, KeySource, RosterStudent, TemplateChoice,
};
use omr_forms::legacy::LegacyField;
use omr_forms::{ExamKey, Template, TemplateSpec};
use omr_imaging::{Affine, GrayImage, SplitMix64, Warp, bilinear};
use omr_model::{CancelMode, ExamId, Exception, PointPx, Response};
use omr_recog::LegacyEngine;
use std::path::{Path, PathBuf};

/// SHA-384 of the decision listing.
const DECISIONS_SHA384: &str = "f301712881a588b959644fdbafe138eae2d429be1953ed1ab37697e4745f061dc6b7015a7174bbb71aa49bdeff2d1785";

/// SHA-384 of the drawn IAU pages (size and pixels of each, in sheet order).
const IAU_PAGES_SHA384: &str = "4945141ccd1e5323ad6e574f3f5323c07c973ef17733b9edddc68e76274cca4cdcb0985eada1bfdf83a572c19b2e0e32";

/// SHA-384 of the committed own-form pages as decoded (size and pixels of each, in order).
const OWN_PAGES_SHA384: &str = "4068c62b4ec175766fa70241e6381e831e86a8f378a0425f667ddc2e11c46ef9974ada89083b256f400d1f1ae6555bf2";

/// Questions on the IAU sheets (all five blocks; versions A and B, five options).
const IAU_QUESTIONS: u16 = 100;

/// IAU sheets: 0–2 go in PNG files, 3–5 in one PDF.
const IAU_SHEETS: u16 = 6;

/// Questions on the own-form sheets (versions A and B, four options).
const OWN_QUESTIONS: u16 = 100;

/// Own-form sheets.
const OWN_SHEETS: u32 = 3;

/// The seed `omr-sim` drew the own-form sheets with.
const OWN_SEED: u64 = 8;

/// The own-form exam's page-code key (synthetic).
const OWN_KEY: [u8; 32] = [0x6d; 32];

/// Each IAU sheet's turn on the scanner glass, as the cosine and sine of its angle written out
/// (0°, then about +0.23° and −0.23°): computing them would call the maths library.
const TURNS: [(f64, f64); 3] = [(1.0, 0.0), (0.999_992, 0.004), (0.999_992, -0.004)];

/// The key of IAU version `v` (0 = A) for question `q` (0-based).
fn iau_key(v: u16, q: u16) -> u8 {
    ((q * 3 + v) % 5) as u8
}

/// The invented student number IAU sheet `k` bubbles: on sheets 0–2 one the IAU scheme does
/// not allow (it starts with 9), on sheets 3–5 one in its format with an intake year no student
/// has yet (2029). Sheet 5's also passes the national-ID check, as about one IAU number in ten
/// does, so its read is kept masked.
fn iau_student(k: u16) -> String {
    if k < 3 {
        format!("91000000{k:02}")
    } else {
        format!("22900000{k:02}")
    }
}

/// What IAU sheet `k` shows: the key of its version, a wrong answer on some questions and a
/// blank on others, its student number. Sheet 1 also fills A on question 5 (two answers), sheet
/// 2 answers question 9 faintly, sheet 4 leaves its version blank.
fn iau_marks(e: &LegacyEngine, k: u16) -> Marks {
    let v = k % 2;
    let answers: Vec<Option<u8>> = (0..IAU_QUESTIONS)
        .map(|q| {
            if (q + k) % 11 == 7 {
                None
            } else if (q + 2 * k) % 7 == 3 {
                Some((iau_key(v, q) + 1) % 5)
            } else {
                Some(iau_key(v, q))
            }
        })
        .collect();
    let mut m = Marks::new(&answers, &iau_student(k), (k != 4).then_some(v as u8));
    if k == 1 {
        m.answers[4].push(0);
    }
    if k == 2 {
        let o = m.answers[8].pop().expect("question 9 is answered");
        m.light.push(common::bubble(e, LegacyField::Answers, 8, o));
    }
    m
}

/// IAU sheet `k` at 200 dpi: the blank form turned and shifted, with pencil fills of seeded
/// darkness, and its faint marks.
fn iau_page(e: &LegacyEngine, m: &Marks, k: u16) -> GrayImage {
    let t = e.template();
    let (tw, th) = t.frame_size();
    let (w, h) = (tw as usize + 40, th as usize + 30);
    let (c, s) = TURNS[usize::from(k) % TURNS.len()];
    let fwd = Affine::new(c, -s, 21.0, s, c, 14.0);
    let inv = fwd.inverse().expect("invertible");
    let mut img = GrayImage::from_fn(w, h, |x, y| {
        let p = inv.map(PointPx {
            x: x as f64 + 0.5,
            y: y as f64 + 0.5,
        });
        bilinear(e.blank(), p.x, p.y, 255)
    });
    let mut rng = SplitMix64::new(u64::from(k) + 1);
    let r = t.bubble_radius_px() * 0.82;
    let marks = m.fills(e).into_iter().map(|j| (j, 25));
    for (j, darkest) in marks.chain(m.light.iter().map(|&j| (j, 150))) {
        let centre = fwd.map(t.bubbles()[j].centre);
        for y in (centre.y - r).floor() as isize..=(centre.y + r).ceil() as isize {
            for x in (centre.x - r).floor() as isize..=(centre.x + r).ceil() as isize {
                let (dx, dy) = (x as f64 + 0.5 - centre.x, y as f64 + 0.5 - centre.y);
                if dx * dx + dy * dy > r * r || x < 0 || y < 0 {
                    continue;
                }
                let (x, y) = (x as usize, y as usize);
                if x >= w || y >= h {
                    continue;
                }
                let ink = darkest + (rng.next_u64() % 31) as u32;
                img.set(x, y, (u32::from(img.get(x, y)) * ink / 255) as u8);
            }
        }
    }
    img
}

/// Size and pixels of a page, hashed.
fn page_digest(img: &GrayImage) -> String {
    let sha = omr_store::jcs::sha384_hex(img.as_raw());
    format!("{} {} {sha}\n", img.width(), img.height())
}

/// Draws the IAU sheets into `dir` and returns the files and the SHA-384 of the pages drawn.
fn draw_iau(e: &LegacyEngine, dir: &Path) -> (Vec<PathBuf>, String) {
    let (mut files, mut pdf_pages, mut digests) = (Vec::new(), Vec::new(), String::new());
    for k in 0..IAU_SHEETS {
        let page = iau_page(e, &iau_marks(e, k), k);
        if k < 3 {
            digests.push_str(&page_digest(&page));
            let name = format!("iau-{k}.png");
            files.push(common::write(dir, &name, &common::png(&page)));
        } else {
            let fine = common::rescale(&page, 3, 1);
            digests.push_str(&page_digest(&fine));
            pdf_pages.push(PdfImage::bitonal(&fine, 600.0));
        }
    }
    let pdf = common::pdf(&pdf_pages);
    files.push(common::write(dir, "iau-600dpi.pdf", &pdf));
    (files, omr_store::jcs::sha384_hex(digests.as_bytes()))
}

/// The IAU exam: the key of each version given.
fn iau_definition() -> ExamDefinition {
    let forms = (0..2u16)
        .map(|v| FormKey {
            form: ["A", "B"][usize::from(v)].into(),
            answers: (0..IAU_QUESTIONS)
                .map(|q| char::from(b'A' + iau_key(v, q)).to_string())
                .collect(),
        })
        .collect();
    common::legacy_def(
        "Decision digest",
        IAU_QUESTIONS,
        &["A", "B"],
        KeySource::Provided { forms },
    )
}

/// The own-form sheet.
fn own_spec() -> TemplateSpec {
    let exam = ExamId(uuid::Uuid::from_u128(
        0x0190_d1d1_0000_7000_8000_0000_0000_0056,
    ));
    let mut s = TemplateSpec::standard(exam, OWN_QUESTIONS, 4, CancelMode::EraseOnly);
    s.forms = 2;
    s.title = "Decision digest".into();
    s
}

/// The own-form roster's student numbers (invented: nine digits starting with 9).
fn own_roster() -> Vec<String> {
    (1..=OWN_SHEETS).map(|i| format!("9100000{i:02}")).collect()
}

/// The own-form exam: its key, its page-code key and its roster.
fn own_definition() -> ExamDefinition {
    let mut d = ExamDefinition::new(
        "Decision digest",
        TemplateChoice::Generated(Box::new(own_spec())),
        OWN_QUESTIONS,
        4,
        vec!["A".into(), "B".into()],
        CancelMode::EraseOnly,
    );
    d.page_code_key_hex = Some(hex::encode(OWN_KEY));
    d.key = KeySource::Provided {
        forms: (0..2u16)
            .map(|v| FormKey {
                form: ["A", "B"][usize::from(v)].into(),
                answers: (0..OWN_QUESTIONS)
                    .map(|q| char::from(b'A' + ((q * 7 + v * 3) % 4) as u8).to_string())
                    .collect(),
            })
            .collect(),
    };
    d.roster = Some(
        own_roster()
            .into_iter()
            .enumerate()
            .map(|(i, id)| RosterStudent {
                id,
                name: format!("Student {}", i + 1),
                name_ar: String::new(),
                section: "101".into(),
                numeric_cell: false,
            })
            .collect(),
    );
    d.id_scheme = IdSchemeChoice::Digits(9);
    d.validate().unwrap();
    d
}

/// Where the committed own-form pages are.
fn own_pages_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/decision-digest")
}

/// The committed own-form pages, by name.
fn own_pages() -> Vec<PathBuf> {
    (1..=OWN_SHEETS)
        .map(|i| own_pages_dir().join(format!("own-{i}.jpg")))
        .collect()
}

/// Grades `inputs` at two threads into a project below `out`.
fn grade(def: &ExamDefinition, inputs: &[PathBuf], out: &Path) -> ExamProject {
    ExamProject::grade(def, inputs, &common::options(out, 2), &|_| {}).unwrap()
}

/// Codes, sorted: `CODE/sub_reason:Severity`.
fn codes<'a>(xs: impl IntoIterator<Item = &'a Exception>) -> String {
    let mut v: Vec<String> = xs
        .into_iter()
        .map(|x| match &x.sub_reason {
            Some(r) => format!("{}/{r}:{:?}", x.code, x.severity),
            None => format!("{}:{:?}", x.code, x.severity),
        })
        .collect();
    v.sort();
    if v.is_empty() {
        "-".into()
    } else {
        v.join(" ")
    }
}

/// Options as letters (`A+C`).
fn letters(v: &[u8]) -> String {
    v.iter()
        .map(|&o| char::from(b'A' + o).to_string())
        .collect::<Vec<_>>()
        .join("+")
}

/// A response in words.
fn response(r: &Response) -> String {
    match r {
        Response::Single(o) => letters(&[*o]),
        Response::Blank => "blank".into(),
        Response::Multi(v) => format!("multi {}", letters(v)),
        Response::Set(v) => format!("set {}", letters(v)),
        Response::Unreadable { bubbles } => format!("unreadable {}", letters(bubbles)),
    }
}

/// `-` for nothing.
fn or_dash(s: &str) -> &str {
    if s.is_empty() { "-" } else { s }
}

/// The decisions of `p`, one line each, sorted (see the module comment).
fn decisions(exam: &str, p: &ExamProject) -> Vec<String> {
    let s = &p.session;
    let at = |page: usize| {
        let pg = &s.pages[page];
        format!("{exam} {} p{}", s.sources[pg.source].name, pg.index + 1)
    };
    let form = |f: Option<usize>| f.map_or("-", |f| s.definition.forms[f].as_str());
    let mut lines = vec![
        format!("{exam} exam {}", codes(&s.exam_exceptions)),
        format!("{exam} batch {}", codes(&s.batch_exceptions)),
    ];
    for (i, pg) in s.pages.iter().enumerate() {
        let capture = pg.capture.map_or("-".into(), |c| format!("{c:?}"));
        lines.push(format!("{} page {:?} {capture}", at(i), pg.status));
    }
    for (bi, b) in s.booklets.iter().enumerate() {
        let at = at(b.pages[0]);
        lines.push(format!(
            "{at} version {} {} {:?}",
            or_dash(&b.declared_text),
            form(b.form),
            b.form_source
        ));
        let id = &b.identity;
        lines.push(format!(
            "{at} identity {} {} {:?} {}",
            or_dash(&id.read),
            id.student.as_deref().unwrap_or("-"),
            id.status,
            codes(&id.exceptions)
        ));
        lines.push(format!(
            "{at} sheet {} section {} type {} {}",
            b.hold.as_deref().unwrap_or("-"),
            or_dash(&b.sheet_section),
            or_dash(&b.exam_type),
            codes(&b.exceptions)
        ));
        for (q, qs) in b.questions.iter().enumerate() {
            let status = match qs.status {
                ResponseStatus::Auto => "accepted",
                ResponseStatus::Pending => "review",
                ResponseStatus::Confirmed => "confirmed",
                ResponseStatus::Changed => "changed",
            };
            lines.push(format!(
                "{at} q{:03} {} {status} {}",
                q + 1,
                response(&qs.current),
                codes(&qs.recognized.exceptions)
            ));
        }
        let row = p.scoring.as_ref().and_then(|sc| {
            let run = sc.run.as_ref().ok()?;
            Some(&run.students[sc.row_of[bi]?])
        });
        if let Some(r) = row {
            lines.push(format!("{at} score {} of {} {:?}", r.raw, r.max, r.status));
        }
    }
    for item in p.queue(None) {
        let page = item.booklet.map(|b| s.booklets[b].pages[0]).or(item.page);
        let question = item
            .question
            .map_or("-".into(), |q| format!("q{:03}", q + 1));
        let code = match &item.sub_reason {
            Some(r) => format!("{}/{r}:{:?}", item.code, item.severity),
            None => format!("{}:{:?}", item.code, item.severity),
        };
        let suggestion = item
            .suggestion
            .as_ref()
            .map_or("-".into(), |d| format!("{d:?}"));
        lines.push(format!(
            "{} review {:?} {:?} {code} {question} {suggestion}",
            page.map_or(format!("{exam} -"), at),
            item.lane,
            item.kind
        ));
    }
    lines.sort();
    lines
}

/// The IAU answers the drawing makes plain read as drawn and are accepted: a full fill is that
/// answer, a question left alone is blank, two fills are both (a confident double answer is
/// scored, not reviewed, by default). Every sheet's student number reads as bubbled and every
/// page is read.
fn check_iau(e: &LegacyEngine, p: &ExamProject) {
    let s = &p.session;
    assert_eq!(s.booklets.len(), usize::from(IAU_SHEETS));
    assert!(s.pages.iter().all(|pg| pg.status == PageStatus::Read));
    for b in &s.booklets {
        let pg = &s.pages[b.pages[0]];
        let name = &s.sources[pg.source].name;
        let png = name
            .strip_prefix("iau-")
            .and_then(|n| n.strip_suffix(".png"));
        let k = png.map_or(3 + pg.index as u16, |n| n.parse().unwrap());
        let m = iau_marks(e, k);
        let id = iau_student(k);
        let shown = if omr_identity::is_national_id(&id) {
            omr_identity::mask_digits(&id)
        } else {
            id
        };
        assert_eq!(b.identity.read, shown, "sheet {k}");
        for (q, qs) in b.questions.iter().enumerate() {
            let faint = !m.light.is_empty() && q == 8;
            let want = match m.answers[q].as_slice() {
                [o] => Response::Single(*o),
                [] if !faint => Response::Blank,
                [a, b] => Response::Multi(vec![*a.min(b), *a.max(b)]),
                _ => continue,
            };
            let got = (qs.current.clone(), qs.status);
            assert_eq!(got, (want, ResponseStatus::Auto), "sheet {k} q{}", q + 1);
        }
    }
}

/// Every system grades the synthetic pages to the decisions whose digest is committed here.
#[test]
fn synthetic_pages_get_the_same_decisions_on_every_system() {
    let dir = tempfile::tempdir().unwrap();
    let e = common::iau();
    let (iau_files, iau_pages) = draw_iau(&e, &dir.path().join("scans"));
    let own_files = own_pages();
    let decoded: String = own_files
        .iter()
        .map(|f| omr_imaging::decode(&std::fs::read(f).unwrap()).unwrap())
        .map(|d| page_digest(&d.image))
        .collect();
    let iau = grade(&iau_definition(), &iau_files, &dir.path().join("iau"));
    check_iau(&e, &iau);
    let own = grade(&own_definition(), &own_files, &dir.path().join("own"));
    assert_eq!(own.session.booklets.len(), OWN_SHEETS as usize);
    let mut listing = decisions("iau", &iau);
    listing.extend(decisions("own", &own));
    let listing = listing.join("\n") + "\n";
    println!("{listing}");
    let got = [
        iau_pages,
        omr_store::jcs::sha384_hex(decoded.as_bytes()),
        omr_store::jcs::sha384_hex(listing.as_bytes()),
    ];
    assert_eq!(
        got,
        [IAU_PAGES_SHA384, OWN_PAGES_SHA384, DECISIONS_SHA384],
        "the digests of the drawn IAU pages, the decoded own-form pages and the decisions, in \
         that order, differ from the committed ones (the listing is in the output above): on one \
         system only, that system draws or decodes other pixels or decides differently; \
         everywhere, check the listing and commit the new digests with the change"
    );
}

/// Writes the committed own-form pages again, with `OMR_WRITE_DECISION_PAGES=1`. Their pixels
/// depend on the system and the `omr-sim` that draws them: replace them only from one system,
/// together with the digests of their pixels and of the decisions.
#[test]
#[ignore = "writes the committed own-form pages: run it only to replace them"]
fn write_the_own_form_pages() {
    if std::env::var_os("OMR_WRITE_DECISION_PAGES").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = omr_sim::CorpusConfig::standard(OWN_SHEETS, OWN_SEED);
    cfg.roster = own_roster();
    cfg.threads = 1;
    let template = Template::build(own_spec()).unwrap();
    omr_sim::corpus::write_corpus(&template, &ExamKey::from_bytes(OWN_KEY), &cfg, dir.path())
        .unwrap();
    std::fs::create_dir_all(own_pages_dir()).unwrap();
    for (i, to) in own_pages().iter().enumerate() {
        let from = dir.path().join(format!("images/sheet_{i:06}_p1.jpg"));
        std::fs::copy(from, to).unwrap();
    }
}
