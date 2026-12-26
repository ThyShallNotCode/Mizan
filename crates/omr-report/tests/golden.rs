//! Golden and oracle tests of every export on the hand-made fixture (no real data).
//!
//! Goldens live in `tests/golden/`; regenerate with `OMR_UPDATE_GOLDEN=1` only together with
//! evidence that the change is intended (docs/IMPLEMENTATION.md §4). Hand-computed values are
//! asserted separately so a regenerated golden cannot hide a wrong number.

mod fixture;

use fixture::*;
use omr_report::text::is_canonical_number;
use omr_report::{
    AbetSummary, CourseInput, Headers, HtmlReport, ItemAnalysis, Language, Tp154, Tp154Labels,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn golden(name: &str, actual: &[u8]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var_os("OMR_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let want = std::fs::read(&path)
        .unwrap_or_else(|_| panic!("missing golden {name}; run with OMR_UPDATE_GOLDEN=1"));
    if want != actual {
        let a = String::from_utf8_lossy(actual);
        let w = String::from_utf8_lossy(&want);
        let line = a
            .lines()
            .zip(w.lines())
            .position(|(x, y)| x != y)
            .unwrap_or(0);
        panic!(
            "{name} differs from its golden at line {}:\n  got:  {:?}\n  want: {:?}",
            line + 1,
            a.lines().nth(line),
            w.lines().nth(line)
        );
    }
}

fn csv_rows(bytes: &[u8]) -> Vec<Vec<String>> {
    assert!(
        bytes.starts_with(b"\xEF\xBB\xBF"),
        "CSV must start with a UTF-8 BOM"
    );
    let mut r = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(&bytes[3..]);
    r.records()
        .map(|x| x.unwrap().iter().map(str::to_owned).collect())
        .collect()
}

fn row<'a>(rows: &'a [Vec<String>], id: &str) -> &'a Vec<String> {
    rows.iter().find(|r| r[0] == id).unwrap()
}

#[test]
fn req_a8_results_csv_letters_on_the_saudi_scale() {
    let f = fixture();
    let mut out = Vec::new();
    f.results.write_csv(&mut out).unwrap();
    golden("results_en.csv", &out);
    let text = String::from_utf8(out[3..].to_vec()).unwrap();
    // IDs are quoted text; names are formula-guarded; commas quoted.
    assert!(text.contains("\"220000001\",,Sara Al-Harbi,,\"101\",1,A,scored,10.00,10.00,100.00,A+,أ+,5.00,4.00,A,B,C,D,A\r\n"));
    assert!(text.contains("'@Noura Test"));
    assert!(text.contains("\"Omar Saleh, Jr.\""));
    let rows = csv_rows(&out);
    assert_eq!(
        rows[0][..15].join("|"),
        "Student ID|ID read on the sheet|Name|Name (Arabic)|Section|Booklet|Form|Status|Raw score|Maximum|Percent|Letter|Letter (Arabic)|GPA (5)|GPA (4)"
    );
    assert_eq!(rows[0][15..].join(" "), "Q1 Q2 Q3 Q4 Q5");
    let pick = |id: &str| {
        let r = row(&rows, id);
        (
            r[7].clone(),
            r[10].clone(),
            r[11].clone(),
            r[12].clone(),
            r[13].clone(),
            r[14].clone(),
        )
    };
    let s = |a: &str, b: &str, c: &str, d: &str, e: &str, f: &str| {
        (
            a.to_string(),
            b.to_string(),
            c.to_string(),
            d.to_string(),
            e.to_string(),
            f.to_string(),
        )
    };
    assert_eq!(
        pick("220000001"),
        s("scored", "100.00", "A+", "أ+", "5.00", "4.00")
    );
    assert_eq!(
        pick("220000002"),
        s("scored", "80.00", "B", "ب", "4.00", "3.00")
    );
    assert_eq!(
        pick("220000003"),
        s("scored", "80.00", "B", "ب", "4.00", "3.00")
    );
    assert_eq!(
        pick("220000004"),
        s("scored", "60.00", "D", "د", "2.00", "1.00")
    );
    assert_eq!(
        pick("220000005"),
        s("scored", "40.00", "F", "هـ", "1.00", "0.00")
    );
    assert_eq!(
        pick("220000006"),
        s("provisional", "80.00", "B", "ب", "4.00", "3.00")
    );
    assert_eq!(pick("220000007"), s("absent_excused", "", "", "", "", ""));
    // Master-space positional responses (form B is mapped back to master order).
    assert_eq!(row(&rows, "220000003")[15..].join(" "), "A B C D B");
    assert_eq!(row(&rows, "220000004")[15..].join("|"), "A|B|C||AC");
    assert_eq!(row(&rows, "220000006")[15..].join("|"), "A|?|C|D|A");
    assert_eq!(row(&rows, "220000007")[15..].join(""), "");
}

#[test]
fn results_csv_in_arabic() {
    let f = fixture();
    let mut t = f.results.clone();
    t.meta.language = Language::Ar;
    let mut out = Vec::new();
    t.write_csv(&mut out).unwrap();
    golden("results_ar.csv", &out);
    let rows = csv_rows(&out);
    assert_eq!(rows[0][0], "الرقم الجامعي");
    assert_eq!(rows[0][11], "التقدير");
}

#[test]
fn the_results_and_the_report_carry_the_arabic_name_beside_the_name() {
    // A roster gives both names, or the Arabic name alone: the results keep each in a column of
    // its own, and the report shows them in one cell, the Arabic name marked as Arabic.
    let f = fixture();
    let mut info = students();
    for (id, name, arabic) in [
        ("220000001", Some("Reem Example"), "ريم المثال"),
        ("220000002", None, "هند النموذج"),
    ] {
        let i = info.get_mut(&omr_model::StudentKey(id.into())).unwrap();
        i.name = name.map(str::to_owned);
        i.name_ar = Some(arabic.into());
    }
    let mut t = omr_report::ResultsTable::from_run(
        meta(),
        &f.run,
        &f.matrix,
        &f.scale,
        &omr_scoring::RoundingPolicy::default(),
        &info,
    )
    .unwrap();
    let mut out = Vec::new();
    t.write_csv(&mut out).unwrap();
    let rows = csv_rows(&out);
    assert_eq!(
        rows[0][..5].join("|"),
        "Student ID|ID read on the sheet|Name|Name (Arabic)|Section"
    );
    assert_eq!(
        row(&rows, "220000001")[2..5].join("|"),
        "Reem Example|ريم المثال|101"
    );
    assert_eq!(row(&rows, "220000002")[2..5].join("|"), "|هند النموذج|101");
    assert_eq!(row(&rows, "220000005")[2..5].join("|"), "خالد||101");
    let h = HtmlReport {
        results: &t,
        ..html_report(&f)
    }
    .render();
    for cell in [
        "<td dir=\"auto\">Reem Example · <span lang=\"ar\" dir=\"auto\">ريم المثال</span></td>",
        "<td dir=\"auto\"><span lang=\"ar\" dir=\"auto\">هند النموذج</span></td>",
        "<td dir=\"auto\">خالد</td>",
    ] {
        assert!(h.contains(cell), "the report misses {cell}");
    }
    t.meta.language = Language::Ar;
    let mut out = Vec::new();
    t.write_csv(&mut out).unwrap();
    assert_eq!(
        csv_rows(&out)[0][..4].join("|"),
        "الرقم الجامعي|الرقم المقروء من الورقة|الاسم|الاسم العربي"
    );
}

#[test]
fn item_analysis_csv() {
    let f = fixture();
    let meta = meta();
    let ia = ItemAnalysis {
        meta: &meta,
        report: &f.analytics,
        show_key: false,
    };
    let mut items = Vec::new();
    ia.write_items_csv(&mut items).unwrap();
    golden("items.csv", &items);
    let mut tests = Vec::new();
    ia.write_tests_csv(&mut tests).unwrap();
    golden("tests.csv", &tests);
    let rows = csv_rows(&items);
    assert!(
        !rows[0].contains(&"Key".to_string()),
        "key hidden by default"
    );
    assert_eq!(rows.len(), 1 + 5);
    // p of Q1 = 5 of the 6 present students reached and got it right: S1–S5 and Lina all chose
    // A, so p = 6/6 = 1.000; Q3 = 5/6 (S5 chose A) = 0.833.
    let q = |l: &str| rows.iter().find(|r| r[0] == l).unwrap().clone();
    assert_eq!(q("Q1")[1], "6");
    assert_eq!(q("Q1")[3], "1.000");
    assert_eq!(q("Q3")[3], "0.833");
    // Shown on request.
    let ia = ItemAnalysis {
        show_key: true,
        ..ia
    };
    let mut out = Vec::new();
    ia.write_items_csv(&mut out).unwrap();
    let rows = csv_rows(&out);
    let k = rows[0].iter().position(|h| h == "Key").unwrap();
    let keys: Vec<&str> = rows[1..].iter().map(|r| r[k].as_str()).collect();
    assert_eq!(keys, vec!["A", "B", "C", "D", "A"]);
}

#[test]
fn flag_messages_naming_the_key_stay_hidden_with_the_key() {
    let f = fixture();
    let meta = meta();
    let mut report = f.analytics.clone();
    let flag = |rule, message: &str| omr_analytics::ItemFlag {
        item: 4,
        master: 4,
        label: "Q5".into(),
        rule,
        option: Some(1),
        message: message.into(),
        confidence: omr_analytics::Confidence::Normal,
        stability: None,
    };
    report.flags = vec![
        flag(
            omr_analytics::Rule::MiskeyedOption,
            "Probable mis-keyed option: A (r = -0.20) keyed, B (r = 0.31) not",
        ),
        flag(
            omr_analytics::Rule::TwoCorrect,
            "Possibly two correct answers: A and B",
        ),
        flag(
            omr_analytics::Rule::DistractorOutperformsKey,
            "Distractor outperforms key: B (p = 0.33, key p = 0.30)",
        ),
    ];
    let ia = ItemAnalysis {
        meta: &meta,
        report: &report,
        show_key: false,
    };
    let sheet = ia.flags_sheet();
    let msg = |s: &omr_report::Sheet, k: usize| match &s.rows[k].cells[7] {
        omr_report::Cell::Text(t) => t.clone(),
        other => panic!("{other:?}"),
    };
    for k in 0..2 {
        assert!(!msg(&sheet, k).contains("keyed, B") && !msg(&sheet, k).contains("A and B"));
        assert!(msg(&sheet, k).contains("shown only with the key"));
    }
    // A message that names only the distractor stays.
    assert!(msg(&sheet, 2).starts_with("Distractor outperforms key: B"));
    let shown = ItemAnalysis {
        show_key: true,
        ..ia
    }
    .flags_sheet();
    assert!(msg(&shown, 0).contains("A (r = -0.20) keyed"));
}

#[test]
fn req_a9_tp154_a1_and_b1_csv_with_bilingual_headers() {
    let f = fixture();
    let meta = meta();
    let labels = Tp154Labels::default();
    let tp = Tp154 {
        meta: &meta,
        labels: &labels,
        headers: Headers::Both,
    };
    let mut a1 = Vec::new();
    tp.write_a1_csv(&mut a1, &f.a1).unwrap();
    golden("tp154_a1.csv", &a1);
    let rows = csv_rows(&a1);
    assert_eq!(
        rows[0].join("|"),
        "Grade|A+|A|B+|B|C+|C|D+|D|F|Denied Entry|In Progress|Incomplete|Pass|Fail|Withdrawn"
    );
    assert_eq!(
        rows[1].join("|"),
        "التقدير|أ+|أ|ب+|ب|ج+|ج|د+|د|هـ|محروم|مستمر|غير مكتمل|ناجح|راسب|منسحب"
    );
    // 6 letters + DN + W = 8 listed: A+ 1, B 3, D 1, F 1, DN 1, W 1.
    assert_eq!(
        rows[2].join("|"),
        "Number of Students / عدد الطلاب|1|0|0|3|0|0|0|1|1|1|0|0|0|0|1"
    );
    assert_eq!(
        rows[3].join("|"),
        "Percentage / النسبة المئوية|12.5|0.0|0.0|37.5|0.0|0.0|0.0|12.5|12.5|12.5|0.0|0.0|0.0|0.0|12.5"
    );
    let mut b1 = Vec::new();
    tp.write_b1_csv(&mut b1, &f.b1).unwrap();
    golden("tp154_b1.csv", &b1);
    let rows = csv_rows(&b1);
    assert_eq!(rows[0][1], "Course Learning Outcomes");
    assert_eq!(rows[1][1], "نواتج تعلم المقرر");
    let numbers: Vec<&str> = rows[2..].iter().map(|r| r[0].as_str()).collect();
    assert_eq!(numbers, vec!["1.0", "1.1", "2.0", "2.1", "3.0", "3.1"]);
    assert_eq!(rows[2][1], "Knowledge and understanding / المعرفة والفهم");
    assert!(rows[3][1].starts_with("CLO1: "));
    assert_eq!(rows[3][2], "K1");
    assert_eq!(rows[3][3], "Quiz 1 Q1–2");
    assert_eq!(rows[3][4], "70.0%");
    // English-only and Arabic-only header variants.
    let tp_en = Tp154 {
        headers: Headers::English,
        ..tp.clone()
    };
    let mut out = Vec::new();
    tp_en.write_a1_csv(&mut out, &f.a1).unwrap();
    let rows = csv_rows(&out);
    assert_eq!(rows[1][0], "Number of Students");
}

/// What a note or a cell names that its readers cannot read: a section of the design (`§12.1`,
/// `spec`), a program's name for a value (`GradeConsistent`: a capital inside a word) and, with
/// `codes`, an exception code (`SCO-032`).
fn program_words(t: &str, codes: bool) -> Vec<String> {
    let mut found = Vec::new();
    if t.contains('§') {
        found.push("§".to_string());
    }
    if codes && t.contains("SCO-") {
        found.push("SCO-".to_string());
    }
    for w in t.split(|c: char| !c.is_alphanumeric()) {
        let b = w.as_bytes();
        let lower = b
            .iter()
            .skip(1)
            .take_while(|c| c.is_ascii_lowercase())
            .count();
        let camel = b.first().is_some_and(u8::is_ascii_uppercase)
            && lower > 0
            && b.get(1 + lower).is_some_and(u8::is_ascii_uppercase);
        if w == "spec" || camel {
            found.push(w.to_string());
        }
    }
    found
}

#[test]
fn workbook_notes_and_footnotes_are_in_plain_words() {
    // The item-analysis notes are read beside Remark's item analysis, and the TP-154 tables go
    // to the quality committee: their notes and footnotes name no section of the design, no
    // exception code and no program's name for a value, in the normal and the draft B.1.
    let f = fixture();
    let meta = meta();
    let ia = ItemAnalysis {
        meta: &meta,
        report: &f.analytics,
        show_key: false,
    };
    let labels = Tp154Labels::default();
    let tp = Tp154 {
        meta: &meta,
        labels: &labels,
        headers: Headers::Both,
    };
    let mut draft = f.b1.clone();
    draft.draft_watermark = true;
    let mut found = Vec::new();
    for s in [
        ia.items_sheet(),
        ia.tests_sheet(),
        tp.a1_sheet(&f.a1),
        tp.b1_sheet(&f.b1),
        tp.b1_sheet(&draft),
    ] {
        for n in &s.notes {
            found.extend(
                program_words(n, true)
                    .into_iter()
                    .map(|w| format!("{} note: {w} in {n:?}", s.name)),
            );
        }
        // a flag label in a cell keeps its code, as the Flags sheet's Code column does
        for c in s.rows.iter().flat_map(|r| &r.cells) {
            if let omr_report::Cell::Text(t) = c {
                found.extend(
                    program_words(t, false)
                        .into_iter()
                        .map(|w| format!("{} cell: {w} in {t:?}", s.name)),
                );
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
    // A CSV carries no footnote, so its actual levels carry no mark that refers to one.
    let mut b1 = Vec::new();
    tp.write_b1_csv(&mut b1, &f.b1).unwrap();
    let b1 = String::from_utf8(b1).unwrap();
    assert!(!b1.contains('*'), "{b1}");
    assert!(b1.contains("Average 91.7%; 83.3% of students ≥ 60.0% (provisional)"));
}

#[test]
fn abet_criterion_3_summary_csv() {
    let f = fixture();
    let mut meta = meta();
    meta.title = "Computer Engineering — ABET Criterion 3 summary".into();
    let s = AbetSummary::build(
        meta,
        &f.framework,
        &[CourseInput {
            course: "CS 101",
            term: "1448/1",
            crosswalk: &f.crosswalk,
            attainment: &f.attainment,
            b1: Some(&f.b1),
        }],
        &f.so_values,
        omr_scoring::exact(7, 10),
        &BTreeMap::from([(
            "SO1".to_string(),
            "Add tracing practice in week 5".to_string(),
        )]),
        5,
    );
    let mut out = Vec::new();
    s.write_csv(&mut out).unwrap();
    golden("abet_c3.csv", &out);
    let rows = csv_rows(&out);
    // SO1 has two indicators (CLO1 via K1, CLO2 via S1); SO4 one (CLO3 via V1); SO6 one
    // (CLO2 via S1); SO2, SO3, SO5, SO7 are "not assessed".
    let so = |c: &str| rows.iter().filter(|r| r[0] == c).count();
    assert_eq!((so("SO1"), so("SO4"), so("SO6"), so("SO2")), (2, 1, 1, 1));
    let so2 = rows.iter().find(|r| r[0] == "SO2").unwrap();
    assert_eq!(so2[13], "not assessed");
    // N = 6 present students ≥ 5: not suppressed; no student identifiers anywhere.
    let text = String::from_utf8_lossy(&out);
    for id in ["220000001", "Sara", "خالد"] {
        assert!(!text.contains(id), "{id} leaked into the ABET export");
    }
    let so1 = rows.iter().find(|r| r[0] == "SO1").unwrap();
    assert_eq!(so1[18], "Add tracing practice in week 5");
}

#[test]
fn abet_small_groups_disclose_no_statistics() {
    let f = fixture();
    // Threshold 10 > N = 6: every indicator is a small group.
    let s = AbetSummary::build(
        meta(),
        &f.framework,
        &[CourseInput {
            course: "CS 101",
            term: "1448/1",
            crosswalk: &f.crosswalk,
            attainment: &f.attainment,
            b1: Some(&f.b1),
        }],
        &f.so_values,
        omr_scoring::exact(7, 10),
        &BTreeMap::new(),
        10,
    );
    let mut out = Vec::new();
    s.write_csv(&mut out).unwrap();
    let rows = csv_rows(&out);
    let assessed: Vec<_> = rows
        .iter()
        .skip(1)
        .filter(|r| r[13] != "not assessed")
        .collect();
    assert_eq!(assessed.len(), 4);
    for r in assessed {
        assert_eq!(r[8], "< 10");
        assert_eq!(r[9], "70.0", "the target is policy, not data");
        assert_eq!(
            (r[10].as_str(), r[11].as_str(), r[12].as_str()),
            ("", "", "")
        );
        assert_eq!(r[13], "suppressed (N < 10)");
        assert_eq!(r[14], "");
        // The SO roll-up rests only on small groups: suppressed as well.
        assert_eq!(
            (r[15].as_str(), r[17].as_str()),
            ("", "suppressed (N < 10)")
        );
    }
    // None of the small-group statistics of the unsuppressed export survive.
    let text = String::from_utf8_lossy(&out);
    for v in ["83.3", "66.7", "33.3", "43.6", "76.7", "yellow"] {
        assert!(
            !text.contains(v),
            "{v} disclosed for a group below the threshold"
        );
    }
}

/// The fixture's HTML report, as the golden holds it.
fn html_report(f: &Fixture) -> HtmlReport<'_> {
    HtmlReport {
        results: &f.results,
        scale: &f.scale,
        test: f.analytics.tests.first(),
        items: Some(&f.analytics),
        show_key: false,
        clos: Some((&f.attainment, &f.clos)),
        open_exceptions: Some(f.run.exceptions.len()),
    }
}

/// What a reader of the page sees or hears: the text between its tags (the style sheet left
/// out) and its `aria-label` and `title` attributes, one piece a line.
fn shown_text(h: &str) -> String {
    let (a, b) = (h.find("<style>").unwrap(), h.find("</style>").unwrap());
    let page = format!("{}{}", &h[..a], &h[b..]);
    let mut out = String::new();
    let mut rest = page.as_str();
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        out.push('\n');
        let gt = lt + rest[lt..].find('>').unwrap();
        let tag = &rest[lt..gt];
        for attr in ["aria-label=\"", "title=\""] {
            if let Some(at) = tag.find(attr) {
                let v = &tag[at + attr.len()..];
                out.push_str(&v[..v.find('"').unwrap()]);
                out.push('\n');
            }
        }
        rest = &rest[gt + 1..];
    }
    out.push_str(rest);
    out
}

/// The value and the caption of the stat tile labelled `label`.
fn tile<'a>(h: &'a str, label: &str) -> (&'a str, &'a str) {
    fn part<'a>(tile: &'a str, class: &str) -> &'a str {
        let open = format!("<div class=\"{class}\">");
        let s = &tile[tile.find(&open).unwrap() + open.len()..];
        &s[..s.find("</div>").unwrap()]
    }
    let at = h
        .find(&format!("<div class=\"k\">{label}</div>"))
        .unwrap_or_else(|| panic!("no tile labelled {label}"));
    (part(&h[at..], "v mono"), part(&h[at..], "s"))
}

#[test]
fn html_report_is_self_contained_and_labelled() {
    let f = fixture();
    let report = html_report(&f);
    let mut out = Vec::new();
    report.write(&mut out).unwrap();
    let h = String::from_utf8(out).unwrap();
    // The golden holds the page of any version of the program.
    let version = concat!("Mizan ", env!("CARGO_PKG_VERSION"));
    golden(
        "report.html",
        h.replace(version, "Mizan {version}").as_bytes(),
    );
    assert!(h.starts_with("<!DOCTYPE html>\n<html lang=\"en\" dir=\"ltr\">"));
    // No external assets, no scripts.
    for bad in [
        "http://", "https://", "<script", " src=", "@import", "<link",
    ] {
        assert!(!h.contains(bad), "external or active content: {bad}");
    }
    // Classification label heads and closes the page.
    let first = h.find("Restricted / مقيد").unwrap();
    assert!(first < h.find("<h1").unwrap());
    assert!(h.rfind("Restricted / مقيد").unwrap() > h.find("<footer").unwrap());
    // Palette (light and dark), F hatched with the word "Fail", Arabic letters, dir=auto.
    for token in [
        "#08856A",
        "#16A384",
        "#B3261E",
        "#F5F0E6",
        "prefers-color-scheme:dark",
    ] {
        assert!(h.contains(token), "missing {token}");
    }
    assert!(h.contains("class=\"bar-fail\""));
    assert!(h.contains(">Fail</text>"));
    assert!(h.contains(">هـ</text>"));
    assert!(h.contains("<td dir=\"auto\">محمد العتيبي</td>"));
    assert!(
        h.contains("<td dir=\"auto\">@Noura Test</td>"),
        "HTML escapes, it does not formula-guard"
    );
    // Hand-computed statistics: mean 440/6, median 80, pass 5 of 6.
    assert!(h.contains(">73.3 %<"));
    assert!(h.contains(">80 %<"));
    assert!(h.contains(">83.3 %<"));
    // Distribution: A+ 1, B 3, D 1, F 1.
    assert!(h.contains(
        "aria-label=\"Grade distribution: A+ 1, A 0, B+ 0, B 3, C+ 0, C 0, D+ 0, D 1, F 1\""
    ));
    // The key is hidden by default: no option bar uses the keyed colour.
    assert!(!h.contains("style=\"fill:var(--series-1)\""));
    // Deterministic.
    let mut again = Vec::new();
    report.write(&mut again).unwrap();
    assert_eq!(again, h.as_bytes());
}

#[test]
fn html_report_in_arabic_is_rtl() {
    let f = fixture();
    let mut t = f.results.clone();
    t.meta.language = Language::Ar;
    let report = HtmlReport {
        results: &t,
        scale: &f.scale,
        test: None,
        items: None,
        show_key: false,
        clos: None,
        open_exceptions: None,
    };
    let h = report.render();
    assert!(h.starts_with("<!DOCTYPE html>\n<html lang=\"ar\" dir=\"rtl\">"));
    assert!(h.contains("توزيع التقديرات"));
    assert!(h.contains(">راسب</text>"));
}

#[test]
fn html_tile_labels_are_capitals_with_a_lowercase_alpha() {
    // A style sheet that upper-cases the labels turns α into a capital alpha, read as
    // "CRONBACH A": the labels are written in capitals instead, α kept, as the window writes
    // them.
    let f = fixture();
    let h = html_report(&f).render();
    assert!(!h.contains("text-transform:uppercase"));
    for label in [
        "STUDENTS",
        "MEAN",
        "MEDIAN",
        "SD",
        "PASS RATE",
        "CRONBACH α",
        "SEM",
        "OPEN EXCEPTIONS",
    ] {
        assert!(
            h.contains(&format!("<div class=\"k\">{label}</div>")),
            "{label}"
        );
    }
}

#[test]
fn html_report_prints_its_tables_whole() {
    // Printed, no table is cut at the page's edge: the scrolling boxes let their tables out and
    // the flag pills wrap. On screen and in print, a question label and a number keep to one
    // line.
    let f = fixture();
    let h = html_report(&f).render();
    let css = &h[h.find("<style>").unwrap()..h.find("</style>").unwrap()];
    let (screen, print) = css.split_at(css.find("@media print{").unwrap());
    assert!(screen.contains("td.num,td.q{white-space:nowrap}"));
    assert!(print.contains(".scroll{overflow:visible}"));
    assert!(print.contains("td.flags .pill{white-space:normal;overflow-wrap:anywhere}"));
    let items = &h[h.find("aria-labelledby=\"items-h\"").unwrap()
        ..h.find("aria-labelledby=\"res-h\"").unwrap()];
    // the header row, then one row per item
    let rows: Vec<&str> = items.split("<tr>").skip(2).collect();
    assert_eq!(rows.len(), 5);
    for r in rows {
        assert!(r.starts_with("<td class=\"q\">Q"), "{r}");
        assert!(r.contains("<td class=\"flags\">"), "{r}");
    }
}

#[test]
fn html_report_writes_numbers_and_times_as_the_window_does() {
    let f = fixture();
    let h = html_report(&f).render();
    // One percent form, the window's: "72.8 %", never "72.8%".
    let shown = shown_text(&h);
    let glued: Vec<&str> = shown
        .lines()
        .filter(|l| {
            l.as_bytes()
                .windows(2)
                .any(|w| w[0].is_ascii_digit() && w[1] == b'%')
        })
        .collect();
    assert!(glued.is_empty(), "{glued:?}");
    // The window's decimals: mean 1, median 0, SD 1, SEM 1.
    assert_eq!(tile(&h, "MEAN").0, "73.3 %");
    assert_eq!(tile(&h, "MEDIAN").0, "80 %");
    assert_eq!(tile(&h, "SD").0, "18.9");
    assert_eq!(tile(&h, "PASS RATE").0, "83.3 %");
    assert_eq!(tile(&h, "CRONBACH α").1, "Feldt 95 % CI -1.52–0.88");
    let sem = tile(&h, "SEM").0;
    assert_eq!(sem.split_once('.').map(|(_, d)| d.len()), Some(1), "{sem}");
    // The time as the window writes it; the attribute keeps the RFC 3339 time.
    assert!(h.contains(
        "<time class=\"mono\" datetime=\"2026-10-15T09:00:00Z\">2026-10-15 09:00 UTC</time>"
    ));
    // Scores in points without trailing zeros, as the Blackboard upload writes them.
    let res = &h[h.find("aria-labelledby=\"res-h\"").unwrap()..];
    let scores: Vec<&str> = res
        .split("<td class=\"num\">")
        .skip(1)
        .map(|c| &c[..c.find("</td>").unwrap()])
        .filter(|c| c.contains(" / "))
        .collect();
    assert!(
        scores.contains(&"10 / 10") && scores.contains(&"8 / 10"),
        "{scores:?}"
    );
    for s in &scores {
        let (raw, max) = s.split_once(" / ").unwrap();
        for x in [raw, max] {
            assert!(
                is_canonical_number(x) && !(x.contains('.') && x.ends_with('0')),
                "{s}"
            );
        }
    }
    assert!(h.contains(" · GPA out of 5</div>"));
}

#[test]
fn the_test_summary_and_the_report_name_the_version_of_each_item_set() {
    let meta = meta();
    let two = two_versions();
    assert_eq!(two.tests.len(), 2, "one item set per version");
    let ia = ItemAnalysis {
        meta: &meta,
        report: &two,
        show_key: false,
    };
    let mut out = Vec::new();
    ia.write_tests_csv(&mut out).unwrap();
    let rows = csv_rows(&out);
    assert_eq!(rows[0][..2].join("|"), "Version|Items");
    let versions: Vec<&str> = rows[1..].iter().map(|r| r[0].as_str()).collect();
    assert_eq!(versions, ["A", "B"]);
    // The report's α and SEM are the first item set's, version A's, and say so.
    let f = fixture();
    let h = HtmlReport {
        results: &f.results,
        scale: &f.scale,
        test: two.tests.first(),
        items: Some(&two),
        show_key: false,
        clos: None,
        open_exceptions: None,
    }
    .render();
    let alpha = tile(&h, "CRONBACH α").1;
    assert!(alpha.starts_with("version A · Feldt 95 % CI "), "{alpha}");
    assert_eq!(tile(&h, "SEM").1, "version A · raw-score points");
    // One item set (the fixture's versions share their items): the whole class, no version.
    let ia = ItemAnalysis {
        report: &f.analytics,
        ..ia
    };
    let mut out = Vec::new();
    ia.write_tests_csv(&mut out).unwrap();
    assert_eq!(csv_rows(&out)[1][0], "All");
    let h = html_report(&f).render();
    assert_eq!(tile(&h, "SEM").1, "raw-score points");
}

#[test]
fn the_workbook_and_the_report_say_each_status_in_words() {
    // A faculty member reads each student's status in the workbook and the report in words;
    // the CSV keeps the codes, for the programs that read it, and the About sheet says which
    // code is which.
    let f = fixture();
    let mut t = f.results.clone();
    let mut cannot = t.rows.last().unwrap().clone();
    cannot.status = "not_scorable".into();
    t.rows.push(cannot);
    let h = HtmlReport {
        results: &t,
        ..html_report(&f)
    }
    .render();
    let words = [
        ("Provisional", "provisional"),
        ("Absent (excused)", "absent_excused"),
        ("Cannot be scored", "not_scorable"),
    ];
    for (word, code) in words {
        let pill = |s: &str| format!("<span class=\"pill warn\">{s}</span>");
        assert!(h.contains(&pill(word)), "the report misses {word}");
        assert!(!h.contains(&pill(code)), "the report shows {code}");
    }
    let mut x = Vec::new();
    t.write_xlsx(&mut x).unwrap();
    let shared = unzip_str(&x, "xl/sharedStrings.xml");
    for (word, _) in words {
        assert!(shared.contains(word), "the workbook misses {word}");
    }
    assert!(shared.contains("not_scorable = Cannot be scored"));
    let mut c = Vec::new();
    t.write_csv(&mut c).unwrap();
    let rows = csv_rows(&c);
    let codes: BTreeSet<&str> = rows[1..].iter().map(|r| r[7].as_str()).collect();
    assert_eq!(
        codes,
        BTreeSet::from(["scored", "provisional", "absent_excused", "not_scorable"])
    );
}

#[test]
fn the_provenance_is_in_plain_words() {
    // The footer ties a printed report to its run: in words its readers know, the time as the
    // window writes it, and the page names the program as people know it, not a crate.
    let mut m = meta();
    m.template_hash = Some("7a7b7c7d7e7f70717273".into());
    let lines: Vec<String> = m
        .provenance()
        .into_iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();
    assert_eq!(
        lines,
        [
            "Classification: Restricted / مقيد",
            "Score run: 9f2c4e1ab37d5560",
            "Key version: 1",
            "Scoring rules version: 1",
            "Roster version: 5ad1e0c3b2a19f8e",
            "Program settings (fingerprint): e1e2e3e4e5e6e7e8",
            "Answer-sheet layout (fingerprint): 7a7b7c7d7e7f7071",
            "Audit trail (fingerprint): c4a1b2c3d4e5f607",
            "Data as of: 2026-10-15 09:00 UTC",
            "AI used: none",
        ]
    );
    assert_eq!(
        m.compact_footer(),
        "Run 9f2c4e1ab37d5560 · Key 1 · Rules 1 · Roster 5ad1e0c3 · Settings e1e2e3e4 · \
         Layout 7a7b7c7d · Audit c4a1b2c3d4e5f607 · 2026-10-15 09:00 UTC · no AI used"
    );
    for t in [m.footer_line(), m.compact_footer()] {
        for jargon in [
            "Engine",
            "Chain",
            "Policy",
            "Snapshot",
            "Template",
            "T09:00:00Z",
        ] {
            assert!(!t.contains(jargon), "{jargon} in {t}");
        }
    }
    let f = fixture();
    let h = html_report(&f).render();
    assert!(!h.contains("omr-report"));
    assert!(h.contains(&format!(
        "<meta name=\"generator\" content=\"Mizan {}\">",
        env!("CARGO_PKG_VERSION")
    )));
}

#[test]
fn a_student_not_on_the_roster_is_named_by_booklet_and_by_what_the_sheet_reads() {
    // The roster names no student for booklet 2: the results carry the number read on its
    // sheet beside the empty student number, and the report names the row by its booklet.
    let f = fixture();
    let mut t = f.results.clone();
    let r = &mut t.rows[1];
    assert_eq!(r.booklet, 2);
    (r.student_id, r.name, r.section) = (None, None, None);
    r.id_on_sheet = Some("93027?8456".into());
    let mut out = Vec::new();
    t.write_csv(&mut out).unwrap();
    let rows = csv_rows(&out);
    assert_eq!(rows[2][..3].join("|"), "|93027?8456|");
    assert!(
        rows[1..]
            .iter()
            .filter(|r| !r[0].is_empty())
            .all(|r| r[1].is_empty())
    );
    // The number read is set apart from the words around it, left to right: in an Arabic
    // report a `?` among its digits would otherwise reorder them.
    for (language, cells) in [
        (
            Language::En,
            "<td class=\"id\" dir=\"auto\">booklet 2</td><td dir=\"auto\">not on the roster · the \
             sheet reads <bdi dir=\"ltr\">93027?8456</bdi></td>",
        ),
        (
            Language::Ar,
            "<td class=\"id\" dir=\"auto\">الكراسة 2</td><td dir=\"auto\">ليس في قائمة الطلاب · \
             الرقم المقروء من الورقة <bdi dir=\"ltr\">93027?8456</bdi></td>",
        ),
    ] {
        t.meta.language = language;
        let h = HtmlReport {
            results: &t,
            ..html_report(&f)
        }
        .render();
        assert!(h.contains(cells), "the report misses {cells}");
    }
}

#[test]
fn the_provenance_names_the_program_that_wrote_it() {
    // The build that wrote an export is named with the rest of its provenance, beside the
    // program's settings: in the footer, in the workbooks' page footer (whole, within Excel's
    // 255 characters) and as the page's generator.
    let program = "Mizan 0.1.0-preview.5 (test build, 8fca75d)";
    let mut m = meta();
    m.program = Some(program.into());
    let lines: Vec<String> = m
        .provenance()
        .into_iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();
    let at = lines
        .iter()
        .position(|l| *l == format!("Program: {program}"))
        .unwrap_or_else(|| panic!("no Program line: {lines:?}"));
    assert!(
        lines[at - 1].starts_with("Roster version: ")
            && lines[at + 1].starts_with("Program settings (fingerprint): "),
        "{lines:?}"
    );
    assert_eq!(
        m.compact_footer(),
        format!(
            "Run 9f2c4e1ab37d5560 · Key 1 · Rules 1 · Roster 5ad1e0c3 · {program} · Settings \
             e1e2e3e4 · Audit c4a1b2c3d4e5f607 · 2026-10-15 09:00 UTC · no AI used"
        )
    );
    let f = fixture();
    let mut t = f.results.clone();
    t.meta = m;
    let h = HtmlReport {
        results: &t,
        ..html_report(&f)
    }
    .render();
    for part in [
        format!("<meta name=\"generator\" content=\"{program}\">"),
        format!("<dt>Program</dt><dd class=\"mono\" dir=\"auto\">{program}</dd>"),
    ] {
        assert!(h.contains(&part), "the report misses {part}");
    }
    let mut x = Vec::new();
    t.write_xlsx(&mut x).unwrap();
    let s1 = unzip_str(&x, "xl/worksheets/sheet1.xml");
    let footer = &s1[s1.find("<oddFooter>").unwrap()..s1.find("</oddFooter>").unwrap()];
    assert!(
        footer.contains(program) && footer.ends_with("no AI used"),
        "{footer}"
    );
}
