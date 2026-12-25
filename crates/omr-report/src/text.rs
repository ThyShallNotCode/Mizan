//! Output safety and formatting rules shared by every writer (spec §16.3, §20.1).
//!
//! - Bidi isolates U+2066–U+2069 are stripped from CSV and XLSX text.
//! - The formula guard applies to text-typed columns only: a leading `=`, `+`, `-`, `@`, TAB or
//!   CR gets a `'` prefix. Numeric columns are canonical numbers `-?[0-9]+(\.[0-9]+)?`, never
//!   prefixed, so negative scores stay numeric.
//! - Data exports are locale-neutral: ASCII digits and `.` decimals.
//! - Text for people (the HTML report, flag labels, workbook notes) writes percents, scores and
//!   times as the desktop window does: `72.8 %`, `26.5 / 30`, `2026-10-15 09:20 UTC`.

use omr_scoring::{Exact, RoundingStrategy, decimal_string};
use std::fmt::Write as _;

/// Removes the bidi isolate controls LRI, RLI, FSI and PDI (U+2066–U+2069).
pub fn strip_bidi(s: &str) -> String {
    s.chars()
        .filter(|c| !('\u{2066}'..='\u{2069}').contains(c))
        .collect()
}

/// Text-column guard: strips bidi isolates and prefixes `'` to a value that a spreadsheet
/// could read as a formula.
pub fn guard_text(s: &str) -> String {
    let s = strip_bidi(s);
    match s.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{s}"),
        _ => s,
    }
}

/// True for a canonical number `-?[0-9]+(\.[0-9]+)?`.
pub fn is_canonical_number(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (ip, fp) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    !ip.is_empty()
        && ip.bytes().all(|b| b.is_ascii_digit())
        && fp.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

/// An exact value with `decimals` places (half away from zero), canonical (`-0.00` → `0.00`).
pub fn exact_str(x: &Exact, decimals: u32) -> String {
    canon_zero(decimal_string(
        x,
        decimals,
        RoundingStrategy::MidpointAwayFromZero,
    ))
}

/// An advisory float with `decimals` places; `None` for NaN or infinities.
pub fn float_str(x: f64, decimals: usize) -> Option<String> {
    x.is_finite().then(|| canon_zero(format!("{x:.decimals$}")))
}

fn canon_zero(s: String) -> String {
    if s.starts_with('-') && s[1..].bytes().all(|b| b == b'0' || b == b'.') {
        s[1..].to_owned()
    } else {
        s
    }
}

/// A percentage as people read it, in the desktop window's form: the number, a space and the
/// sign (`72.8 %`). Every percent the HTML report, the flag labels and the workbooks' notes and
/// verdicts show is written here; column headers keep their names (`95% CI low`).
pub fn pct(number: impl std::fmt::Display) -> String {
    format!("{number} %")
}

/// Points without trailing zeros: `27`, `26.5`, `26.33` (2 decimals, half away from zero), as
/// the Blackboard upload and the HTML report write a score.
pub fn points(x: &Exact) -> String {
    let s = exact_str(x, 2);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// An RFC 3339 UTC time to the minute, as the desktop window writes one:
/// `2026-10-15T09:20:00Z` (or `t`…`z`) → `2026-10-15 09:20 UTC`. Other text is returned as it
/// is.
pub fn utc_time(s: &str) -> String {
    let b = s.as_bytes();
    let rfc3339 = matches!(b.last(), Some(b'Z' | b'z'))
        && matches!(b.get(10), Some(b'T' | b't'))
        && b.get(13) == Some(&b':');
    match (rfc3339, s.get(..10), s.get(11..16)) {
        (true, Some(day), Some(time)) => format!("{day} {time} UTC"),
        _ => s.to_owned(),
    }
}

/// HTML escaping for text and attribute values.
pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// XML-safe text for SVG (same escaping as HTML).
pub fn svg_escape(s: &str) -> String {
    html_escape(s)
}

/// Positional option code: 0 → `A`, 1 → `B`, … (§20.2: data exports use positional codes,
/// with the label set in metadata).
pub fn option_code(o: u32) -> char {
    char::from_u32(u32::from(b'A') + o.min(25)).unwrap_or('?')
}

/// Positional codes of an option mask, e.g. `0b101` → `AC`.
pub fn mask_code(mask: u32) -> String {
    let mut s = String::new();
    for o in 0..26 {
        if mask & (1 << o) != 0 {
            let _ = write!(s, "{}", option_code(o));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use omr_scoring::exact;

    #[test]
    fn formula_guard_on_text_only() {
        assert_eq!(guard_text("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(guard_text("+966"), "'+966");
        assert_eq!(guard_text("-x"), "'-x");
        assert_eq!(guard_text("@cmd"), "'@cmd");
        assert_eq!(guard_text("\tx"), "'\tx");
        assert_eq!(guard_text("Ahmad"), "Ahmad");
        assert_eq!(guard_text("\u{2068}=1\u{2069}"), "'=1");
        assert_eq!(guard_text("محمد\u{2066}"), "محمد");
    }

    #[test]
    fn canonical_numbers() {
        assert!(is_canonical_number("-12.50"));
        assert!(is_canonical_number("0"));
        assert!(!is_canonical_number("1e3"));
        assert!(!is_canonical_number("1."));
        assert!(!is_canonical_number(".5"));
        assert!(!is_canonical_number("١٢"));
        assert_eq!(exact_str(&exact(-1, 1000), 2), "0.00");
        assert_eq!(exact_str(&exact(-5, 4), 1), "-1.3");
        assert_eq!(exact_str(&exact(2, 3), 2), "0.67");
        assert_eq!(float_str(-0.0001, 3).unwrap(), "0.000");
        assert_eq!(float_str(f64::NAN, 3), None);
    }

    #[test]
    fn percents_points_and_times_as_people_read_them() {
        assert_eq!(pct("72.8"), "72.8 %");
        assert_eq!(pct(100), "100 %");
        assert_eq!(points(&exact(24, 1)), "24");
        assert_eq!(points(&exact(53, 2)), "26.5");
        assert_eq!(points(&exact(79, 3)), "26.33");
        assert_eq!(points(&exact(100, 1)), "100");
        assert_eq!(points(&exact(-5, 2)), "-2.5");
        assert_eq!(points(&exact(-1, 1000)), "0");
        assert_eq!(utc_time("2026-10-15T09:20:00Z"), "2026-10-15 09:20 UTC");
        assert_eq!(utc_time("2026-10-15T09:20:00.250Z"), "2026-10-15 09:20 UTC");
        // RFC 3339 allows a lower-case t and z, and so does a snapshot time given to the program.
        assert_eq!(utc_time("2026-10-15t09:20:00z"), "2026-10-15 09:20 UTC");
        assert_eq!(
            utc_time("2026-10-15T09:20:00+03:00"),
            "2026-10-15T09:20:00+03:00"
        );
        assert_eq!(utc_time("now"), "now");
    }

    #[test]
    fn codes_and_escapes() {
        assert_eq!(mask_code(0b10101), "ACE");
        assert_eq!(option_code(1), 'B');
        assert_eq!(
            html_escape("<a href='x'>&\"</a>"),
            "&lt;a href=&#39;x&#39;&gt;&amp;&quot;&lt;/a&gt;"
        );
    }
}
