//! XLSX exports: content, IDs as text, RTL view, classification label in header, footer and
//! document properties, and byte-for-byte determinism.

mod fixture;

use fixture::*;
use omr_report::{Headers, ItemAnalysis, Tp154, Tp154Labels};

fn sheet_xml(zip: &[u8], n: usize) -> String {
    unzip_str(zip, &format!("xl/worksheets/sheet{n}.xml"))
}

#[test]
fn results_workbook_content_and_metadata() {
    let f = fixture();
    let mut a = Vec::new();
    f.results.write_xlsx(&mut a).unwrap();
    let mut b = Vec::new();
    f.results.write_xlsx(&mut b).unwrap();
    assert_eq!(a, b, "XLSX output must be deterministic");
    assert!(a.starts_with(b"PK"));
    let shared = unzip_str(&a, "xl/sharedStrings.xml");
    for s in [
        "Restricted / مقيد",
        "CS 101 Quiz 1 results",
        "220000001",
        "'@Noura Test",
        "محمد العتيبي",
        "أ+",
        "هـ",
        "Response codes",
    ] {
        assert!(shared.contains(s), "shared strings miss {s}");
    }
    let s1 = sheet_xml(&a, 1);
    // Student IDs are shared strings (t="s"), never numbers: row 5 (after banner, title,
    // blank and header rows), column A.
    assert!(
        s1.contains("<c r=\"A5\" s=\""),
        "{}",
        &s1[..400.min(s1.len())]
    );
    let a5 = &s1[s1.find("<c r=\"A5\"").unwrap()..];
    assert!(a5[..a5.find("</c>").unwrap()].contains("t=\"s\""));
    // Percent is a number (100), the booklet an integer.
    let k5 = &s1[s1.find("<c r=\"K5\"").unwrap()..];
    assert!(k5[..k5.find("</c>").unwrap()].contains("<v>100</v>"));
    // Header and footer carry the label; LTR view for an English sheet.
    assert!(s1.contains("<oddHeader>&amp;LRestricted / مقيد"));
    assert!(s1.contains("<oddFooter>&amp;LRestricted / مقيد&amp;RRun 9f2c4e1ab37d5560 · Key 1"));
    assert!(!s1.contains("rightToLeft=\"1\""));
    let core = unzip_str(&a, "docProps/core.xml");
    assert!(core.contains("2026-10-15T09:00:00Z"), "{core}");
    assert!(core.contains("CS 101 Quiz 1 results"));
    let custom = unzip_str(&a, "docProps/custom.xml");
    for s in [
        "Classification",
        "Restricted / مقيد",
        "ScoreRunId",
        "ChainHead",
    ] {
        assert!(custom.contains(s), "custom properties miss {s}");
    }
    // The AI property says that none was used.
    assert!(
        custom.contains("name=\"AI\"><vt:lpwstr>none</vt:lpwstr>"),
        "{custom}"
    );
}

#[test]
fn tp154_arabic_workbook_is_rtl() {
    let f = fixture();
    let meta = meta();
    let labels = Tp154Labels::default();
    let tp = Tp154 {
        meta: &meta,
        labels: &labels,
        headers: Headers::Arabic,
    };
    let mut out = Vec::new();
    tp.write_xlsx(&mut out, &f.a1, &f.b1).unwrap();
    let a1 = sheet_xml(&out, 1);
    let b1 = sheet_xml(&out, 2);
    assert!(a1.contains("rightToLeft=\"1\""));
    assert!(b1.contains("rightToLeft=\"1\""));
    let shared = unzip_str(&out, "xl/sharedStrings.xml");
    for s in [
        "توزيع التقديرات",
        "عدد الطلاب",
        "نواتج تعلم المقرر",
        "مستوى الأداء المستهدف",
        "المعرفة والفهم",
        "محروم",
    ] {
        assert!(shared.contains(s), "missing {s}");
    }
    let wb = unzip_str(&out, "xl/workbook.xml");
    assert!(wb.contains("TP-154 A.1") && wb.contains("TP-154 B.1"));
    // A.1 percentages are Excel percentages: 12.5 % is stored as 0.125.
    assert!(a1.contains("<v>0.125</v>"));
}

#[test]
fn item_analysis_workbook_has_three_sheets() {
    let f = fixture();
    let meta = meta();
    let ia = ItemAnalysis {
        meta: &meta,
        report: &f.analytics,
        show_key: false,
    };
    let mut out = Vec::new();
    ia.write_xlsx(&mut out).unwrap();
    let wb = unzip_str(&out, "xl/workbook.xml");
    for s in ["Items", "Test summary", "Flags"] {
        assert!(wb.contains(&format!("name=\"{s}\"")), "missing sheet {s}");
    }
}

/// The cells an `<ignoredError sqref="…">` list covers: (first column, first row, last column,
/// last row) per range, columns as letters A–Z.
fn ranges(sqref: &str) -> Vec<(u8, u32, u8, u32)> {
    let cell = |c: &str| (c.as_bytes()[0], c[1..].parse::<u32>().unwrap());
    sqref
        .split(' ')
        .map(|r| {
            let (a, b) = r.split_once(':').unwrap_or((r, r));
            let ((c0, r0), (c1, r1)) = (cell(a), cell(b));
            (c0, r0, c1, r1)
        })
        .collect()
}

#[test]
fn workbooks_print_one_page_wide_with_their_headers_on_every_page() {
    let f = fixture();
    let mut out = Vec::new();
    f.results.write_xlsx(&mut out).unwrap();
    // Every sheet prints in landscape, one page wide and as many pages down as it needs.
    for n in [1, 2] {
        let s = sheet_xml(&out, n);
        assert!(s.contains("<pageSetUpPr fitToPage=\"1\"/>"), "sheet {n}");
        assert!(
            s.contains("fitToHeight=\"0\" orientation=\"landscape\""),
            "sheet {n}"
        );
    }
    // The header row is printed on every page; the Results sheet prints its result columns,
    // not the answers to each question beside them.
    let wb = unzip_str(&out, "xl/workbook.xml");
    assert!(
        wb.contains("<definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">Results!$4:$4<"),
        "{wb}"
    );
    let headers = f.results.headers();
    let col = |name: &str| b'A' + headers.iter().position(|h| h == name).unwrap() as u8;
    let last = char::from(col("Q1") - 1);
    assert!(
        wb.contains(&format!(
            "<definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Results!$A:${last}<"
        )),
        "{wb}"
    );
    assert!(!wb.contains("localSheetId=\"1\">About!$A"), "{wb}");
    // Student numbers and sections are text on purpose: Excel does not flag them as numbers
    // stored as text, nor offer to turn them into numbers (which drops leading zeros).
    let s1 = sheet_xml(&out, 1);
    let at = s1
        .find("<ignoredError sqref=\"")
        .expect("the Results sheet ignores no error");
    let rest = &s1[at + "<ignoredError sqref=\"".len()..];
    let (sqref, rest) = rest.split_once('"').unwrap();
    assert!(rest.starts_with(" numberStoredAsText=\"1\"/>"), "{rest}");
    let covered = |c: u8, r: u32| {
        ranges(sqref)
            .iter()
            .any(|&(c0, r0, c1, r1)| (c0..=c1).contains(&c) && (r0..=r1).contains(&r))
    };
    for r in 5..5 + f.results.rows.len() as u32 {
        assert!(
            covered(col("Student ID"), r),
            "Student ID, row {r}: {sqref}"
        );
        assert!(covered(col("Section"), r), "Section, row {r}: {sqref}");
        assert!(!covered(col("Raw score"), r), "Raw score, row {r}: {sqref}");
    }
    assert!(!covered(col("Student ID"), 4), "header row: {sqref}");
    // The widest workbook, the item analysis, prints one page wide too.
    let meta = meta();
    let ia = ItemAnalysis {
        meta: &meta,
        report: &f.analytics,
        show_key: false,
    };
    let mut out = Vec::new();
    ia.write_xlsx(&mut out).unwrap();
    let items = sheet_xml(&out, 1);
    assert!(items.contains("<pageSetUpPr fitToPage=\"1\"/>"));
    assert!(items.contains("orientation=\"landscape\""));
}
