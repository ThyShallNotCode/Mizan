//! Text of the grading core in this window's words.
//!
//! The core words its refusals, findings and holds for the command line as well: they name
//! its commands (`omr key confirm`), its flags (`--forms`), the sections of the design and the
//! ids of its open decisions. The window shows none of these: it names its own controls by
//! their labels instead. [`window_words`] says each phrase the core writes for the command line
//! the way this window does it, and then drops what is left of the command line: a parenthesis
//! that names a command or a flag, a section number, a decision id. A system's error the core
//! quotes keeps the system's words without the system's number. What the core quotes in its
//! texts (a file name, a path, a learning objective's name) is left as it is: only the core's
//! own shapes are taken out, and the spaces and punctuation are put right only where they were.
//! A noun the core writes for one or many (`row(s)`) is said for one or for many, as its count
//! asks, and its sentence agrees with it.

/// A phrase of the core and the window's words for it, tried in this order. In a phrase, `{}`
/// stands for one word (a version, a number, `5=B`), written again where the words have `{}`;
/// `{*}` stands for any text without a parenthesis, which the words leave out, or write again
/// where they have `{*}`.
const PHRASES: &[(&str, &str)] = &[
    // ---- the key read from key sheets
    (
        "check the key summary (key_sheet_summary.html, or omr key summary) and confirm it \
         (omr key confirm)",
        "check every row in Setup (Key from answer sheets) and confirm it there",
    ),
    (
        "check every row of the key summary (key_sheet_summary.html, or omr key summary), \
         decide the highlighted rows, then confirm (omr key confirm)",
        "check every row in Setup (Key from answer sheets), decide the highlighted rows, then \
         confirm the key there",
    ),
    (
        "(see the key summary: rescan them, or give the key as a file with omr key replace)",
        "(see Key from answer sheets in Setup: rescan them, or give the key as a file with \
         Replace key…)",
    ),
    // The window cannot turn the search of key sheets in the stack off: it says what follows.
    (
        "grade again naming the key sheet (--key-sheet FILE --key-sheet-marker none) so that \
         the student is graded",
        "that student is not graded: Mizan cannot tell the sheet from a key sheet",
    ),
    (
        "grade again naming the real key sheet (--key-sheet FILE --key-sheet-marker none) so \
         that the student is graded",
        "that student is not graded: Mizan cannot tell the sheet from a key sheet",
    ),
    (
        "grade again naming the key sheets (--key-sheet FILE --key-sheet-marker none) so that \
         it is graded as a student",
        "it is not graded as a student: Mizan cannot tell it from a key sheet",
    ),
    ("; check the key summary", "; check the key in Setup"),
    (
        "(name key sheets with --key-sheet)",
        "(give the key sheets in the Key sheets field of New exam, or Read key from answer \
         sheet… in Setup)",
    ),
    // The choices of a row that waits, as its buttons give them (Accept A|C, Void), not in a key
    // file's notation.
    (
        "accept the marked options explicitly (A|C)",
        "accept every marked option",
    ),
    (
        "give its answer, or void it (*)",
        "give its answer, or void the question",
    ),
    (
        "give the answer, or void the question (*)",
        "give the answer, or void the question",
    ),
    // ---- the key
    (
        "(Setup › Replace key…, or omr key replace)",
        "(Setup › Replace key…)",
    ),
    ("(Replace key…, or omr key replace)", "(Replace key…)"),
    (" (omr review list --lane scoring)", " in Review"),
    (
        "; set each one (omr key set) or void it with *",
        "; type each one in the key grid in Setup, or * to void it",
    ),
    (
        ". Resolve the open items (omr review list) or supply the key (omr key replace), then \
         release again",
        ". Resolve the open items in Review, or replace the key in Setup (Replace key…), then \
         release again",
    ),
    ("(omr key replace --key key.csv)", "(Replace key… in Setup)"),
    (
        "in a key file (omr key replace)",
        "in a key file (Replace key… in Setup)",
    ),
    (
        "no key yet (omr key set / omr key replace)",
        "no key yet (give one with Replace key…)",
    ),
    (
        "when you confirm them (omr key confirm --answer {}), or give the whole key as a file \
         (omr key replace)",
        "when you confirm them in Setup (Key from answer sheets), or give the whole key as a \
         file with Replace key…",
    ),
    (
        "when you confirm them (omr key confirm), or give the whole key as a file (omr key \
         replace)",
        "when you confirm them in Setup (Key from answer sheets), or give the whole key as a \
         file with Replace key…",
    ),
    (
        "grade the exam again with this key (omr grade --key)",
        "grade the scans again as a new exam with this key (New exam)",
    ),
    (
        "grade it again with this key (omr grade --key)",
        "grade the scans again as a new exam with this key (New exam)",
    ),
    (
        "grade the exam again with these key sheets (omr grade --key-sheet)",
        "grade the scans again as a new exam with these key sheets (New exam)",
    ),
    (
        "as an exam of its own (omr grade --reuse-exam-id)",
        "as an exam of its own (New exam)",
    ),
    (
        "; correct one entry with omr key set",
        "; correct one entry in the key grid in Setup",
    ),
    (
        "(change a confirmed key with omr key set)",
        "(change a confirmed key in the key grid in Setup)",
    ),
    (
        "; grade with `omr grade --key` or replace the key with `omr key replace --key`, which \
         read points per version",
        "; replace the key with Replace key… in Setup, which reads points per version",
    ),
    // ---- the checks of a key, named by the version, not by their code
    (
        "SCO-027 version {*}: key letter distribution unlikely (p = {*})",
        "the key of version {*} uses its letters unusually unevenly (p = {*})",
    ),
    (
        "SCO-027 version {*}: {} identical key letters in a row (ending at question {})",
        "the key of version {*} has {} identical letters in a row (ending at question {})",
    ),
    // ---- the versions, the questions and the options
    (
        "; grade with --forms including {}, or leave the sheet out",
        "; grade the scans with version {} among the exam's versions (Versions, on the New exam \
         card), or leave the sheet out",
    ),
    (
        "or declare the version (--forms)",
        "or declare the version (Versions, on the New exam card)",
    ),
    (
        "declare the version the key is for (--forms {})",
        "declare the version the key is for (Versions, on the New exam card)",
    ),
    (
        "or declare the exam's forms to match the file (--forms)",
        "or declare the exam's versions to match the file (Versions, on the New exam card)",
    ),
    (
        "declare every version the file has (--forms)",
        "declare every version the file has (Versions, on the New exam card)",
    ),
    (
        ": pass --id-scheme {}",
        ": type {} in Student ID scheme (Advanced options of New exam)",
    ),
    (
        "grade it again with --options set to them",
        "grade it again with Options per question set to them",
    ),
    (
        "grade with --options {}",
        "grade with Options per question set to {}",
    ),
    (
        "check that --questions, --options and --forms match",
        "check that the number of questions, the options per question and the versions match",
    ),
    // the core calls a version a form: a mark's summary, what choosing a version does, the
    // refusals of a key and the inferred key's note
    ("Question {}, form {*}.", "Question {}, version {*}."),
    (
        "scored under the chosen form",
        "scored under the chosen version",
    ),
    (
        "the new key gives the forms different answers or points, but the exam was graded with \
         one item set shared by every form; give a change for every form",
        "the new key gives the versions different answers or points, but the exam was graded \
         with one item set shared by every version; give a change for every version",
    ),
    (
        "which the exam does not declare (forms {*})",
        "which the exam does not declare (versions {*})",
    ),
    ("each form's key is", "each version's key is"),
    (
        "booklet(s) declare no form",
        "booklet(s) declare no version",
    ),
    (
        "so their forms are inferred",
        "so their versions are inferred",
    ),
    (
        "then grade again into a new folder",
        "then grade the scans again with New exam",
    ),
    // ---- the sheet
    (
        "; give the spec file `omr sheet render` printed from",
        "; give the spec file the sheets were printed from",
    ),
    (
        "; `omr templates --example-spec` prints one",
        "; give the spec file the sheets were printed from",
    ),
    // ---- the CLO mapping
    (
        ", e.g. --approver \"Dr. A. Coordinator\"",
        ": type your name in Settings (Your name in the audit trail), then approve again",
    ),
    (
        "; give one with omr clo replace --clo FILE",
        "; give one with Replace CLOs in Setup",
    ),
    (
        "grade the exam again with --clo ",
        "grade the scans again as a new exam with the CLO mapping file ",
    ),
    (
        "change the rows in clo.csv (its `form` column names each row's version) and grade the \
         exam again with it (omr grade … --clo clo.csv)",
        "change the rows in a CLO file (its form column names each row's version) and give it \
         with Replace CLOs",
    ),
    (
        "status `{*}`: write `approved`, or `imported, needs review` for a row to approve later",
        "Mizan does not know the status \"{*}\"; write \"approved\" in the status column, or \
         \"imported, needs review\" for a row to be approved later in Setup",
    ),
    // ---- the exam folder
    (
        "; run `omr grade … --out DIR` first, then point --project at DIR",
        "",
    ),
    (
        "; open it for writing (omr add --project DIR) to add scans",
        ": reopen it once no other program has it open, then add the scans",
    ),
    (
        "; supply them (omr key replace, --roster) and release first",
        "; give them in Setup (Replace key…, Add roster…), then release",
    ),
    // ---- review decisions
    (
        ": give a reason code (§13.4), e.g. {*} (CLI: --reason CODE [--note TEXT])",
        ": choose a reason for it",
    ),
    (
        "needs a reason code and a note saying why (§12.2), e.g. --reason ADJUDICATION --note \
         \"checked with the instructor: the key is right\"",
        "needs a reason and a note saying why: choose a reason and write the note",
    ),
    // ---- confirming the key read from key sheets
    (
        ". Decide each one with --answer QUESTION=ANSWER (B; A|C to accept both; * to void) \
         together with --version and confirm again",
        ": decide each one in Setup (Key from answer sheets), then confirm the key there",
    ),
    (
        ". Decide each one with --answer QUESTION=ANSWER (B; A|C to accept both; * to void) and \
         confirm again",
        ": decide each one in Setup (Key from answer sheets), then confirm the key there",
    ),
    // ---- the exam folder held by another program
    (
        "(an `omr` command or a desktop window)",
        "(another Mizan window, for example)",
    ),
    // ---- the folder of Mizan's own data: the window cannot set where it is
    (
        "make the folder writable by this user only, or set OMR_KEY_DIR to a private local \
         folder (not a sync or network folder)",
        "make that folder writable by you only",
    ),
    // ---- the parallel run with Remark
    (
        "To have each decided in Review before release (spec §23.7), queue them (omr compare \
         remark --queue; in the desktop app, Queue for review).",
        "To have each decided in Review before release, choose Queue for review.",
    ),
    ("(MRK-001 parallel_run_disagreement)", "(MRK-001)"),
    (
        "each decision is recorded as a field label (spec §23.7).",
        "each decision is recorded.",
    ),
    (
        "give the points with --points FILE",
        "give the points in a points file",
    ),
    ("with --points FILE", "with a points file"),
    // ---- the flags of item analysis: their figures named as Results' item analysis names them
    ("(r_ir = ", "(item–rest r = "),
    (
        "(r_key = {*}, r_{} = {*})",
        "(item–rest r: key {*}, {} {*})",
    ),
    // ---- the release readiness: its checks name no code, and a version is a version
    (
        "probable mis-keys (SCO-001) to decide",
        "high-confidence mis-keys to decide",
    ),
    ("forms inferred", "versions inferred"),
    // ---- a page the core did not read: what was found, and what to do in this window
    (
        "JBIG2 page image refused (admin override forces double review)",
        "the scanner saved the page as a compact PDF, which can change faint marks, so it is \
         not graded",
    ),
    (
        "JBIG2 page image with /JBIG2Globals refused (admin override forces double review)",
        "the scanner saved the page as a compact PDF, which can change faint marks, so it is \
         not graded",
    ),
    (
        "layered/MRC page (mask plus images) refused",
        "the scanner saved the page as a compact PDF, which can change faint marks, so it is \
         not graded",
    ),
    (
        "scan the sheets again with JBIG2/MRC (\"compact PDF\") compression switched off",
        "scan the sheets again with compact PDF off",
    ),
    (
        "scan the sheets again with JBIG2/MRC (\"compact PDF\") compression off",
        "scan the sheets again with compact PDF off",
    ),
    (
        "check that the page is this exam's answer sheet; rescan it flat and upright, or \
         acknowledge it as not exam material",
        "check that the page is this exam's answer sheet; rescan it flat and upright, or choose \
         Acknowledge to leave it out",
    ),
    // the sheet not found on a page: what the engines looked for, said as what was not found
    (
        "no bubble lattice found (no option pitch)",
        "no rows of answer bubbles were found on the page",
    ),
    (
        "only {} bubble rings detected",
        "only {} answer bubble(s) show on the page, too few to find this exam's sheet",
    ),
    (
        "coarse alignment with the blank form failed",
        "the page could not be lined up with this exam's blank sheet",
    ),
    (
        "page does not correlate with the blank form (NCC {*})",
        "the page does not match this exam's blank sheet",
    ),
    (
        "orientation undecided: the page correlates with the blank form about as well upright \
         as upside down (NCC margin {*})",
        "Mizan cannot tell whether the page is upright or upside down",
    ),
    (
        "fewer than 2 corner tags of one known set (found IDs {*}); foreign-form path",
        "fewer than two corner marks of this exam's sheet were found on the page",
    ),
    (
        "corner tags found but no usable fit (degenerate geometry)",
        "the corner marks of this exam's sheet were found, but the sheet could not be fitted to \
         them",
    ),
    (
        "print scale {*} outside 0.80–1.10 (wrong template or photocopy)",
        "the sheet is {*} times the size of this exam's sheet, outside 0.80 to 1.10 (another \
         exam's sheet, or a photocopy)",
    ),
    (
        "check that the sheet is this exam's form printed at 100 % (no \"fit to page\", not a \
         photocopy) and rescan it flat and straight, or grade it with its own template; never \
         key its answers from this page",
        "check that it is this exam's sheet, printed at 100 % (no \"fit to page\", not a \
         photocopy), and rescan it flat and straight; a sheet of another exam is graded in that \
         exam (New exam…); never key its answers from this page",
    ),
    (
        "grade the sheet in the exam it belongs to (or rescan it if the page code is damaged), \
         or acknowledge it as not exam material",
        "grade the sheet in the exam it belongs to (New exam…), rescan it if its page code is \
         damaged, or choose Acknowledge to leave it out",
    ),
    (
        "check which copy is right: acknowledge the held copy as not exam material, or regrade \
         without the wrong copy",
        "check which copy is right against the paper sheet: if this one is wrong, choose \
         Acknowledge to leave it out; if it is the right one, grade the scans again without the \
         wrong copy's file, as a new exam (New exam…)",
    ),
    (
        " (keep it as not exam material, or rescan and grade again without the wrong copy)",
        ": if it is the wrong copy, choose Acknowledge to leave it out; if it is the right one, \
         grade the scans again without the wrong copy's file, as a new exam (New exam…)",
    ),
    // the page code of a sheet Mizan printed itself: two copies on the sheet, each checked
    (
        "both page-code copies are MAC-valid but differ: split into provisional booklets",
        "the two page codes printed on the sheet are both genuine but differ: its pages are \
         kept as separate booklets for now",
    ),
    (
        "valid page-code MAC but unknown template revision {*}: assign a matching revision; \
         never auto-graded",
        "the page code is genuine but names print {*} of the sheet, which this exam does not \
         have, so the page is not graded",
    ),
    (
        "one page-code copy fails its MAC; the MAC-valid copy is used",
        "one of the two page codes printed on the sheet is not genuine; the other one is used",
    ),
    (
        "one page-code copy is unreadable; the MAC-valid copy is used",
        "one of the two page codes printed on the sheet cannot be read; the other one is used",
    ),
    (
        "no MAC-valid page-code copy ({*}): foreign, forged or old sheet; never auto-graded",
        "no genuine page code on the sheet: a sheet of another exam, a forged sheet or an old \
         print, so the page is not graded",
    ),
    (
        "no page-code copy decoded (echo-line OCR not available): attach the page manually",
        "the page code printed on the sheet could not be read",
    ),
];

/// The commands of the command line (`omr key confirm`): a parenthesis that names one is the
/// command line's.
const COMMANDS: &[&str] = &[
    "add",
    "clo",
    "compare",
    "grade",
    "import",
    "key",
    "release",
    "review",
    "sheet",
    "survey",
    "templates",
];

/// The programs and crates of Mizan (`omr-app`, `omr-desktop`): a parenthesis that names one
/// is the command line's.
const PROGRAMS: &[&str] = &[
    "analytics",
    "app",
    "chain",
    "cli",
    "core",
    "desktop",
    "identity",
    "pdf",
    "project",
    "recog",
    "remark",
    "scoring",
    "sim",
    "store",
    "verify",
];

/// The ids of the open decisions the core's texts name (`(spec §3.5, Q-08)`): only these are
/// taken out, so a `(Q-01)` in a file name or a learning objective's name stays.
const DECISIONS: &[&str] = &["Q-08"];

/// What a `(decision …)` parenthesis of the core names after `decision `: a single option
/// letter (`decision C`), or one of these words (`decision ack --reason … --note …`).
const DECISION_WORDS: &[&str] = &["ack", "multi", "void"];

/// Where a removal took text out: [`tidy`] puts the spaces and the punctuation right there,
/// and nowhere else (a file name or a name the text quotes keeps its own).
const CUT: char = '\u{1}';

/// `s`, a text of the core, in this window's words (see the module).
pub fn window_words(s: &str) -> String {
    tidy(&undash_flags(&counts(&rewritten(s))))
}

/// The title of a catalogue code as this window says it, wherever it names the code: a group of
/// the review queue, a notice, a count of the Scan screen. The codes of a page the core did not
/// read are titled as their help is, in words that cover every case of the code (the
/// catalogue's titles name the PDF format, the corner marks and the geometry of a scan), and so
/// are the codes of a booklet's version, which the catalogue calls its form; every other code
/// keeps its catalogue title, without the identifier the catalogue keeps for one (MRK-016
/// `calibration_fallback`). A code the catalogue does not know has none.
pub fn title(code: &str) -> String {
    let own = match code {
        "CAP-001" => "File that cannot be read",
        "CAP-004" => "Compact PDF",
        "REG-001" => "Sheet not found on the page",
        "REG-004" => "Sheet at the wrong size, stretched or skewed",
        "IDN-001" => "Page code unreadable, or one of its two copies",
        "IDN-002" => "Sheet of another exam or version",
        "IDN-003" => "Version conflict",
        "SCO-005" => "Version not identified",
        "COL-004" => "Same sheet number, different marks",
        "SYS-032" => "A decision to confirm again",
        "MRK-016" => "Calibration fallback (small batch)",
        _ => {
            return omr_model::exceptions::lookup(code)
                .map_or_else(String::new, |d| d.title.replace('`', ""));
        }
    };
    own.to_string()
}

/// A key-sheet row's detail in this window's words. The core starts it with the codes the
/// reading of the row raised (`SCO-027 several marks…`, `MRK-001 MRK-010`): the words after
/// them are said without them, and codes alone are said by their titles, each starting in lower
/// case as the other details do.
pub fn key_row_words(detail: &str) -> String {
    let mut codes = Vec::new();
    let mut rest = detail;
    while !rest.is_empty() {
        let (word, after) = rest.split_once(' ').unwrap_or((rest, ""));
        if omr_model::exceptions::lookup(word).is_none() {
            break;
        }
        codes.push(word);
        rest = after;
    }
    if !rest.is_empty() || codes.is_empty() {
        return window_words(rest);
    }
    let lower = |t: String| {
        let mut c = t.chars();
        match (c.next(), c.next()) {
            (Some(a), Some(b)) if a.is_ascii_uppercase() && b.is_ascii_lowercase() => {
                format!("{}{}", a.to_ascii_lowercase(), &t[1..])
            }
            _ => t,
        }
    };
    codes
        .into_iter()
        .map(|c| lower(title(c)))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The checks the core runs on a key as it is confirmed, in this window's words, one after the
/// other. The core lists a check with its code and its severity before what it found
/// (`SCO-027 Warn: item A-Q3: …`): what it found is said without them.
pub fn key_check_words(checks: &[String]) -> String {
    /// What `check` found, after the code and the severity it starts with, if it does.
    fn found(check: &str) -> &str {
        use omr_model::Severity;
        let Some((head, found)) = check.split_once(": ") else {
            return check;
        };
        let coded = head.split_once(' ').is_some_and(|(code, severity)| {
            omr_model::exceptions::lookup(code).is_some()
                && [
                    Severity::Info,
                    Severity::Warn,
                    Severity::Error,
                    Severity::Blocker,
                ]
                .iter()
                .any(|s| format!("{s:?}") == severity)
        });
        if coded { found } else { check }
    }
    let said: Vec<&str> = checks.iter().map(|c| found(c)).collect();
    window_words(&said.join("; "))
}

/// `n` with its noun for one or for many: "1 file", "3 files", "0 files".
pub(crate) fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// "1 versions inferred" → "1 version inferred": the core's readiness counts read in the plural.
pub(crate) fn singular(text: &str) -> String {
    let Some(rest) = text.strip_prefix("1 ") else {
        return text.to_string();
    };
    let mut words: Vec<&str> = rest.split(' ').collect();
    for w in words.iter_mut().take(3) {
        if let Some(one) = match *w {
            "versions" => Some("version"),
            "mis-keys" => Some("mis-key"),
            "responses" => Some("response"),
            "totals" => Some("total"),
            "pages" => Some("page"),
            "items" => Some("item"),
            "booklets" => Some("booklet"),
            _ => None,
        } {
            *w = one;
            break;
        }
    }
    format!("1 {}", words.join(" "))
}

/// `s` with the core's phrases said as this window's and its references, command-line
/// parentheses and the system's error numbers taken out: all of [`window_words`] but the last
/// resort that says a flag left in the open as words.
fn rewritten(s: &str) -> String {
    let mut t = without_error_numbers(s);
    for (from, to) in PHRASES {
        t = replace_phrase(&t, from, to);
    }
    let t = drop_references(&t).replace('`', "");
    drop_command_parentheses(&t)
}

/// Where the system gives its error's number, after its words: `The system cannot find the
/// file specified. (os error 2)`.
const ERROR_NUMBER: &str = " (os error ";

/// `s` without the system's error numbers ([`ERROR_NUMBER`]), which tell whoever reads the
/// window nothing: each goes with the full stop that ended the system's words before it,
/// unless a sentence follows. A name that holds such a parenthesis (`notes (os error 5).txt`)
/// is left as it is.
pub fn without_error_numbers(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(ERROR_NUMBER) {
        let after = &rest[i + ERROR_NUMBER.len()..];
        let number = after.strip_prefix('-').unwrap_or(after);
        let digits = number
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(number.len());
        // what follows the number ends a phrase or a sentence; a name goes on after it
        let end = number[digits..].strip_prefix(')').filter(|end| {
            digits > 0
                && (end.is_empty()
                    || end.starts_with([' ', ',', ';', ':', ')'])
                    || end
                        .strip_prefix('.')
                        .is_some_and(|e| e.is_empty() || e.starts_with(' ')))
        });
        let Some(end) = end else {
            out.push_str(&rest[..=i]);
            rest = &rest[i + 1..];
            continue;
        };
        let words = &rest[..i];
        let sentence = end
            .strip_prefix(' ')
            .is_some_and(|e| e.starts_with(char::is_uppercase));
        out.push_str(if sentence {
            words
        } else {
            words.strip_suffix('.').unwrap_or(words)
        });
        rest = end;
    }
    out.push_str(rest);
    out
}

/// The first technical reference in `s` (a section, a decision id, a command, a flag, a crate,
/// a code quote or a word of the program's own), or `None` when `s` names none: what the window
/// never shows.
pub fn technical(s: &str) -> Option<&'static str> {
    if s.contains('§') {
        return Some("a section number (§)");
    }
    if s.contains('`') {
        return Some("a code quote (`)");
    }
    let b = s.as_bytes();
    for (i, _) in s.match_indices("Q-") {
        let digits = b
            .get(i + 2..i + 4)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit));
        if digits && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            return Some("a decision id (Q-NN)");
        }
    }
    for (i, _) in s.match_indices("--") {
        if b.get(i + 2).is_some_and(u8::is_ascii_lowercase) && starts_word(s, i) {
            return Some("a command-line flag (--)");
        }
    }
    for w in ["omr ", "omr-", "omr_", "shell-slint", "shell_slint"] {
        if s.match_indices(w).any(|(i, _)| starts_word(s, i)) {
            return Some("a command or a crate (omr)");
        }
    }
    // the design's own names for an undo (a compensating event) and for this window
    let lower = s.to_lowercase();
    if lower.contains("compensating event") {
        return Some("the audit log's own word (compensating event)");
    }
    if lower.contains("desktop shell") {
        return Some("the program's own word for this window (desktop shell)");
    }
    None
}

/// Whether a word of `s` starts at byte `i`: at the start, or after a space, a bracket, a quote
/// or a removal (never inside a word, a file name or a path).
fn starts_word(s: &str, i: usize) -> bool {
    i == 0
        || matches!(
            s.as_bytes()[i - 1],
            b' ' | b'(' | b'[' | b'"' | b'\n' | b'\x01'
        )
}

/// `s` with every `from` replaced by `to`, `{}` and `{*}` as [`PHRASES`] says (a phrase said as
/// nothing leaves a [`CUT`]).
fn replace_phrase(s: &str, from: &str, to: &str) -> String {
    let cut = CUT.to_string();
    let to = if to.is_empty() { cut.as_str() } else { to };
    if !from.contains('{') {
        return s.replace(from, to);
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some((start, end, words, texts)) = find_phrase(rest, from) {
        out.push_str(&rest[..start]);
        let (mut words, mut texts) = (words.into_iter(), texts.into_iter());
        let mut said = to;
        while let Some(at) = said.find('{') {
            out.push_str(&said[..at]);
            let (put, len) = if said[at..].starts_with("{}") {
                (words.next(), 2)
            } else if said[at..].starts_with("{*}") {
                (texts.next(), 3)
            } else {
                (Some("{"), 1)
            };
            out.push_str(put.unwrap_or(""));
            said = &said[at + len..];
        }
        out.push_str(said);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The first place `from` (with `{}` and `{*}`) matches in `s`: its start, its end, the words
/// of its `{}` and the texts of its `{*}`.
fn find_phrase<'a>(s: &'a str, from: &str) -> Option<(usize, usize, Vec<&'a str>, Vec<&'a str>)> {
    // literal parts, each after the wildcard that comes before it (none for the first)
    let mut parts: Vec<(Option<bool>, &str)> = Vec::new();
    let mut rest = from;
    let mut wild = None;
    while let Some(at) = rest.find('{') {
        let word = rest[at..].starts_with("{}");
        let any = rest[at..].starts_with("{*}");
        if !word && !any {
            break;
        }
        parts.push((wild, &rest[..at]));
        wild = Some(word);
        rest = &rest[at + if word { 2 } else { 3 }..];
    }
    parts.push((wild, rest));
    let (_, first) = parts[0];
    let mut from_at = 0;
    'start: while let Some(i) = s[from_at..].find(first) {
        let start = from_at + i;
        let mut at = start + first.len();
        let (mut words, mut texts) = (Vec::new(), Vec::new());
        for &(wild, lit) in &parts[1..] {
            let tail = &s[at..];
            let taken = if wild == Some(true) {
                tail.char_indices()
                    .find(|(_, c)| !(c.is_alphanumeric() || ":=|*_".contains(*c)))
                    .map_or(tail.len(), |(n, _)| n)
            } else {
                match tail.find(lit) {
                    Some(n) if !tail[..n].contains(['(', ')']) => n,
                    _ => {
                        from_at = start + first.len().max(1);
                        continue 'start;
                    }
                }
            };
            if taken == 0 || !tail[taken..].starts_with(lit) {
                from_at = start + first.len().max(1);
                continue 'start;
            }
            if wild == Some(true) {
                words.push(&tail[..taken]);
            } else {
                texts.push(&tail[..taken]);
            }
            at += taken + lit.len();
        }
        return Some((start, at, words, texts));
    }
    None
}

/// `s` without its section numbers and decision ids, as the core writes them (`spec §3.5`,
/// `(§12.2)`, `, §9.9`, `(Q-08)`, `, Q-08)`), each with the comma or space before it.
fn drop_references(s: &str) -> String {
    let mut t = s.to_string();
    while let Some((mut start, end)) = next_reference(&t) {
        if t[..start].ends_with(", ") {
            start -= 2;
        } else if t[..start].ends_with(' ') {
            start -= 1;
        }
        t.replace_range(start..end, &CUT.to_string());
    }
    t
}

/// The first section number or decision id of `t` in a shape the core writes it: its start
/// and its end. A `§` elsewhere, or an id that is none of [`DECISIONS`] (in a name the text
/// quotes, `Quiz (Q-01).pdf`), is not one.
fn next_reference(t: &str) -> Option<(usize, usize)> {
    let b = t.as_bytes();
    let section = t.match_indices('§').find_map(|(i, _)| {
        let after = i + '§'.len_utf8();
        if !b.get(after).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        let start = if t[..i].ends_with("spec ") { i - 5 } else { i };
        let lead = &t[..start];
        let led = start < i
            || lead.is_empty()
            || ["(", ", ", "; ", "\u{1}"].iter().any(|p| lead.ends_with(p));
        if !led {
            return None;
        }
        let len = t[after..]
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '.'))
            .map_or(t.len() - after, |(n, _)| n);
        // a full stop that ends the sentence is not part of the number
        let len = if t[after..after + len].ends_with('.') {
            len - 1
        } else {
            len
        };
        Some((start, after + len))
    });
    let decision = t
        .match_indices("Q-")
        .map(|(i, _)| i)
        .find(|&i| {
            t.get(i..i + 4).is_some_and(|id| DECISIONS.contains(&id))
                && (t[..i].ends_with('(') || t[..i].ends_with(", "))
                && matches!(b.get(i + 4), Some(b')' | b','))
        })
        .map(|i| (i, i + 4));
    match (section, decision) {
        (Some(s), Some(d)) => Some(s.min(d)),
        (s, d) => s.or(d),
    }
}

/// `s` without the parentheses that name the command line ([`names_command`]) or a decision of
/// it (`(decision void)`), or that hold nothing any more, each with the space before it.
fn drop_command_parentheses(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let mut depth = 0;
        let close = rest[open..].char_indices().find_map(|(n, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(open + n)
        });
        let Some(close) = close else {
            // a parenthesis never closed (a file name may hold one): what follows is still read
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        let inside = &rest[open + 1..close];
        let drop = inside
            .trim_matches(|c: char| c.is_whitespace() || ",;:".contains(c) || c == CUT)
            .is_empty()
            || names_decision(inside)
            || names_command(inside);
        if drop {
            out.push_str(rest[..open].strip_suffix(' ').unwrap_or(&rest[..open]));
            out.push(CUT);
        } else {
            out.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether `s`, the inside of a parenthesis, is the core's `(decision …)`: `decision` and then
/// one option letter (`decision C`) or one of [`DECISION_WORDS`], alone or before a flag
/// (`decision ack --reason … --note …`). A name that starts with the word (`(decision
/// making)`) is none.
fn names_decision(s: &str) -> bool {
    let Some(what) = s.strip_prefix("decision ") else {
        return false;
    };
    let (word, rest) = what.split_once(' ').unwrap_or((what, ""));
    let mut letters = word.chars();
    let letter = letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none();
    (letter || DECISION_WORDS.contains(&word)) && (rest.is_empty() || rest.starts_with("--"))
}

/// Whether `s` names the command line: one of its commands (`omr key`), a flag (`--forms`,
/// [`flag_at`]), a program or crate (`omr-app`), the command line itself (`CLI:`) or a lint
/// rule (`lint L14`), each where a word starts: a file name or a path that holds `--` or `omr-`
/// names none.
fn names_command(s: &str) -> bool {
    let first_word = |rest: &str, list: &[&str]| {
        let w = rest
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or("");
        list.contains(&w)
    };
    let at_word = |mark: &str, then: &dyn Fn(&str) -> bool| {
        s.match_indices(mark)
            .any(|(i, _)| starts_word(s, i) && then(&s[i + mark.len()..]))
    };
    at_word("omr ", &|r| first_word(r, COMMANDS))
        || at_word("omr-", &|r| first_word(r, PROGRAMS))
        || s.match_indices("--").any(|(i, _)| flag_at(s, i).is_some())
        || at_word("CLI:", &|_| true)
        || at_word("lint L", &|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// The length of the flag's name when a flag of the command line starts at byte `i` of `s`
/// (`--key-sheet`): a `--` where a word starts, then a lower-case letter. A `--` inside a word
/// (`midterm--v2.pdf`) is none, nor one that starts a file name or a path
/// (`midterm --final.pdf`, `--old/scan.pdf`): its word, without the punctuation that ends a
/// sentence or a parenthesis, holds a `.`, `/` or `\`.
fn flag_at(s: &str, i: usize) -> Option<usize> {
    let after = s.get(i + 2..)?;
    if !(s[i..].starts_with("--")
        && starts_word(s, i)
        && after.starts_with(|c: char| c.is_ascii_lowercase()))
    {
        return None;
    }
    let word = after
        .split(char::is_whitespace)
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ',', ';', ':', ')', ']', '"', '\'']);
    if word.contains(['.', '/', '\\']) {
        return None;
    }
    Some(
        after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(after.len()),
    )
}

/// `s` with a flag left in the open ([`flag_at`]) said as words: `--key-sheet` is `key sheet`.
/// The last resort for a flag no phrase knows (every text the tests know is said by a phrase).
fn undash_flags(s: &str) -> String {
    let mut out = String::new();
    let (mut from, mut search) = (0, 0);
    while let Some(n) = s[search..].find("--") {
        let i = search + n;
        let Some(len) = flag_at(s, i) else {
            search = i + 2;
            continue;
        };
        out.push_str(&s[from..i]);
        out.push_str(&s[i + 2..i + 2 + len].replace('-', " "));
        from = i + 2 + len;
        search = from;
    }
    out.push_str(&s[from..]);
    out
}

/// The verbs the core writes after a noun for one or many (`2 row(s) need your decision`), and
/// what a count of one says instead (`1 row needs your decision`), tried in this order.
const AFTER_ONE: &[(&str, &str)] = &[
    ("are phone photos", "is a phone photo"),
    ("appear", "appears"),
    ("are", "is"),
    ("declare", "declares"),
    ("do not show their", "does not show its"),
    ("have", "has"),
    ("hold", "holds"),
    ("need", "needs"),
    ("show", "shows"),
    ("wait", "waits"),
];

/// What the core says later in the sentence of the things a noun for one or many counts (`1 key
/// sheet(s) not usable: rescan them`), and what a count of one says instead (`rescan it`).
const BACK_TO_ONE: &[(&str, &str)] = &[
    (": their", ": its"),
    ("every answer on them", "every answer on it"),
    ("reaching them", "reaching it"),
    ("rescan them", "rescan it"),
    ("so their versions are", "so its version is"),
    ("they are not", "it is not"),
    ("they cannot", "it cannot"),
];

/// `s` with each noun the core writes for one or many (`row(s)`) said for one or for many, as
/// its count asks (`1 row`, `2 rows`). After a count of one, its sentence agrees with it: the
/// verb right after the noun and the one its clause joins to it with "and" (`1 parallel-run
/// difference waits in Review and holds release`, [`AFTER_ONE`]), and what the sentence says of
/// it later ([`BACK_TO_ONE`]). The count is the number nearest before the noun, at most three
/// words before (`3 parallel-run difference(s)`, `1 key sheet(s)`). A noun no count goes with
/// keeps its `(s)`, and so does a name the text quotes (`scan(s).pdf`).
fn counts(s: &str) -> String {
    // (where, how long, said instead)
    let mut edits: Vec<(usize, usize, &str)> = Vec::new();
    for (i, mark) in s.match_indices("(s)") {
        let after = i + mark.len();
        let rest = &s[after..];
        let ends_word = rest.is_empty()
            || rest.starts_with([' ', ',', ';', ':', ')'])
            || rest
                .strip_prefix('.')
                .is_some_and(|r| r.chars().next().is_none_or(char::is_whitespace));
        let Some(n) = count_before(&s[..i]).filter(|_| ends_word) else {
            continue;
        };
        if n != 1 {
            edits.push((i, mark.len(), "s"));
            continue;
        }
        edits.push((i, mark.len(), ""));
        let sentence = rest.find(". ").map_or(s.len(), |e| after + e);
        let clause = rest
            .find([';', ':'])
            .map_or(sentence, |e| sentence.min(after + e));
        let verbs = [
            rest.starts_with(' ').then_some(after + 1),
            s[after..clause]
                .find(" and ")
                .map(|a| after + a + " and ".len()),
        ];
        for at in verbs.into_iter().flatten() {
            if let Some(&(many, one)) = AFTER_ONE.iter().find(|(many, _)| words_at(s, at, many)) {
                edits.push((at, many.len(), one));
            }
        }
        for &(many, one) in BACK_TO_ONE {
            if let Some((at, _)) = s[after..sentence]
                .match_indices(many)
                .find(|&(at, _)| words_at(s, after + at, many))
            {
                edits.push((after + at, many.len(), one));
            }
        }
    }
    edits.sort_by_key(|&(at, ..)| at);
    let mut out = String::new();
    let mut from = 0;
    for (at, len, instead) in edits {
        if at >= from {
            out.push_str(&s[from..at]);
            out.push_str(instead);
            from = at + len;
        }
    }
    out.push_str(&s[from..]);
    out
}

/// Whether `words` stand at `at` in `s` as words of their own: no letter or digit runs on into
/// them from either side.
fn words_at(s: &str, at: usize, words: &str) -> bool {
    let runs_on = |a: Option<char>, b: Option<char>| {
        a.is_some_and(char::is_alphanumeric) && b.is_some_and(char::is_alphanumeric)
    };
    s[at..].starts_with(words)
        && !runs_on(s[..at].chars().next_back(), words.chars().next())
        && !runs_on(
            words.chars().next_back(),
            s[at + words.len()..].chars().next(),
        )
}

/// The count of the noun that ends `before`: the number nearest before the noun (`(3 row(s)`
/// too), with at most three words between them, each of letters, `-` or `/` (`parallel-run`,
/// `ERROR/BLOCKER`).
fn count_before(before: &str) -> Option<usize> {
    let mut words = before.rsplit(' ');
    let noun = words.next()?;
    if noun.is_empty() || !noun.chars().all(char::is_alphabetic) {
        return None;
    }
    for w in words.take(4) {
        let number = w.strip_prefix('(').unwrap_or(w);
        if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
            return number.parse().ok();
        }
        if w.is_empty() || !w.chars().all(|c| c.is_alphabetic() || c == '-' || c == '/') {
            return None;
        }
    }
    None
}

/// `s` with the spaces and the punctuation each removal ([`CUT`]) left behind put right: the
/// strongest punctuation on either side stays once, followed by a space, none at all next to
/// a bracket, a full stop or an end. Elsewhere `s` is left as it is.
fn tidy(s: &str) -> String {
    if !s.contains(CUT) {
        return s.to_string();
    }
    let gap = [' ', ',', ';', CUT];
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(CUT) {
        let before = &rest[..i];
        let kept = before.trim_end_matches(gap);
        let after = rest[i..].trim_start_matches(gap);
        let taken = format!(
            "{}{}",
            &before[kept.len()..],
            &rest[i..rest.len() - after.len()]
        );
        out.push_str(kept);
        let edge = matches!(out.chars().next_back(), None | Some('('))
            || matches!(after.chars().next(), None | Some(')' | '.'));
        if !edge {
            if taken.contains(';') {
                out.push_str("; ");
            } else if taken.contains(',') {
                out.push_str(", ");
            } else if taken.contains(' ') {
                out.push(' ');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts the core writes for the command line that reach this window (the release gate,
    /// the key-sheet hold and refusals, the key and CLO refusals, the parallel run, the New-exam
    /// card), each as the core words it.
    const CORE: &[&str] = &[
        "the key read from the key sheets is not confirmed (SCO-003 BLOCKER): check the key \
         summary (key_sheet_summary.html, or omr key summary) and confirm it (omr key confirm); \
         nothing is scored until then",
        "key INFERRED from the sheets (SCO-003): not releasable until the real key replaces it \
         (Setup › Replace key…, or omr key replace)",
        "3 ERROR/BLOCKER open, 1 of them a probable mis-key (SCO-001): change the key, accept a \
         second answer, void the item, or keep the key with a reason and a note (omr review \
         list --lane scoring)",
        "key incomplete (SCO-003): no key for A-Q3, B-Q7; set each one (omr key set) or void it \
         with *",
        "release refused: 2 ERROR/BLOCKER open. Resolve the open items (omr review list) or \
         supply the key (omr key replace), then release again",
        "KEY SHEETS NOT CONFIRMED: version A read, to confirm; the 2 key sheets of version A \
         disagree on 1 question(s): if one of them is a student's sheet bubbled with the \
         marker, grade again naming the key sheet (--key-sheet FILE --key-sheet-marker none) so \
         that the student is graded; 1 key sheet(s) not usable (see the key summary: rescan \
         them, or give the key as a file with omr key replace). Key-sheet answers are never \
         accepted automatically: check every row of the key summary (key_sheet_summary.html, \
         or omr key summary), decide the highlighted rows, then confirm (omr key confirm). \
         Nothing is scored until then",
        "version A is given by 2 key sheets: a.pdf (named); b.pdf (found in the stack). Check \
         that each one is a key sheet: a student who bubbled the marker number and answered \
         like the key reads the same, and would not be graded. If one is a student's sheet, \
         grade again naming the real key sheet (--key-sheet FILE --key-sheet-marker none) so \
         that the student is graded",
        "key.pdf page 1 could not be read (REG-003 no page frame); rescan the key sheet, or \
         give the key as a file (omr key replace --key key.csv)",
        "key.pdf page 1: the key sheet's version is not bubbled (or not read clearly); bubble \
         the version (A, B …) on the key sheet and rescan it, or give the key as a file (omr \
         key replace --key key.csv). If this page is a student's sheet bubbled with the \
         marker, grade again naming the key sheets (--key-sheet FILE --key-sheet-marker none) \
         so that it is graded as a student",
        "key.pdf page 2: the key sheet is for version C, which this exam does not use (A, B); \
         grade with --forms including C, or leave the sheet out",
        "no key yet (omr key set / omr key replace)",
        "key-sheet marker 0000000000 is not used in the stack: a roster student has this number \
         (name key sheets with --key-sheet)",
        "the key comes from key sheets that are not confirmed yet: decide question 5 when you \
         confirm them (omr key confirm --answer 5=B), or give the whole key as a file (omr key \
         replace)",
        "the exam has no key yet; supply the whole key first (omr key replace --key key.csv)",
        "the new key gives the forms different answers or points, but the exam was graded with \
         one item set shared by every form; give a change for every form in a key file (omr key \
         replace), or grade the exam again with this key (omr grade --key)",
        "the new key gives questions other points than the exam was graded with, and the points \
         of a graded exam do not change; grade the exam again with this key (omr grade --key)",
        "the exam was graded with one key for every version, and a page read as a key sheet \
         would give one version an answer of its own: late.pdf page 7 (version A, question 1). \
         The exam stays as it was. If the page is a student's sheet (a student number of only 0 \
         or only 9 marks a key sheet), take it out and add the scans again; a change for every \
         version goes on a key sheet for each version or in a key file (omr key replace); if the \
         versions do have different answers, grade the exam again with these key sheets (omr \
         grade --key-sheet)",
        "sheet 3 of version B and sheet 3 of version A have one number, so only the one of \
         version A is graded, this one is held out: grade the scans again, those of each version \
         as an exam of its own (omr grade --reuse-exam-id)",
        "the key from the key sheets is already confirmed (or a key file replaced it); correct \
         one entry with omr key set",
        "a key file replaced this exam's key sheets, so more key sheets would not be used: give \
         the whole key as a file (omr key replace --key key.csv); correct one entry with omr \
         key set",
        "`A+C` is an AND key (Remark's partial-credit syntax: all of these answers required, \
         spec §10.1), which this version does not score yet; write `A|C` if either answer \
         earns the question, or `*` to void it",
        "key file: a points_C column for version C, which the exam does not declare (forms A, \
         B); rename the column or declare the version (--forms)",
        "the key file has a key for version B only; this exam declares versions A, B: declare \
         the version the key is for (--forms B), or give a key for every declared version",
        "the sheet's student-ID grid has 10 digits but the ID scheme Ksu has 9: pass \
         --id-scheme iau",
        "the sheet's student-ID grid has 8 digits but the ID scheme Iau has 10: pass \
         --id-scheme digits:8",
        "SCO-027 version A: key letter distribution unlikely (p = 0.004); check the key \
         summary; one option is never keyed: if the exam uses 4 options, grade with --options 4",
        "score run refused; check that --questions, --options and --forms match the printed \
         sheet and the key, then grade again into a new folder",
        "INFERRED KEY: no answer key was supplied; each form's key is the modal confident \
         response per question. Results are provisional and not releasable while the key is \
         inferred: replace the key in Setup (Replace key…, or omr key replace).",
        "sheet.json: not JSON (expected value); give the spec file `omr sheet render` printed \
         from",
        "sheet.json: not a sheet spec (missing field); `omr templates --example-spec` prints one",
        "sheet.json: the sheet spec sets no cancel_mode, so the marking convention printed on \
         the sheets is unknown (lint L14); set `cancel_mode` in the spec to the one the sheets \
         print (EraseOnly, CrossCancels or FillCancelsCheck)",
        "name the approver (the course coordinator or the quality officer who reviewed the \
         mapping), e.g. --approver \"Dr. A. Coordinator\"",
        "the exam has no CLO mapping to approve; give one with omr clo replace --clo FILE",
        "clo.csv maps questions of one version only (the form column), and this exam scores its \
         versions as one item set: grade the exam again with --clo clo.csv, or map every version \
         alike (leave the form column empty)",
        "this exam's CLO mappings differ between versions (rows per version, e.g. imported from \
         Remark): a cell of the grid stands for several rows, so it is not edited here; change \
         the rows in clo.csv (its `form` column names each row's version) and grade the exam \
         again with it (omr grade … --clo clo.csv)",
        "CLO file, CLO2: status `final`: write `approved`, or `imported, needs review` for a row \
         to approve later",
        "C:/exams/cs211: no graded exam here; run `omr grade … --out DIR` first, then point \
         --project at DIR",
        "this exam was opened read-only; open it for writing (omr add --project DIR) to add \
         scans",
        "the key read from the key sheets is not confirmed: confirm it first (omr key confirm), \
         or give the key as a file (omr key replace), then add the scans",
        "no Blackboard file: grades are pushed only when released (omr release), with a \
         supplied key (not inferred), a roster and a score run; supply them (omr key replace, \
         --roster) and release first",
        "B overrides the proposal (C): give a reason code (§13.4), e.g. KEY_ERROR, \
         OTHER (CLI: --reason CODE [--note TEXT])",
        "keeping the key of item 12, a probable mis-key (SCO-001), needs a reason code and a \
         note saying why (§12.2), e.g. --reason ADJUDICATION --note \"checked with the \
         instructor: the key is right\"",
        "SCO-001 Probable mis-key: decide it: change the key to C (decision C), accept either \
         the key or C (decision multi), void the item (decision void), or keep the key with a \
         reason code and a note (decision ack --reason … --note …); flags never re-key on \
         their own, and a key change is an audited key version",
        "option E is marked, but the exam uses options A–D (--options 4): choose the answer \
         among A–D, or blank for no valid answer (scored as no answer); if the exam really has \
         more options, grade it again with --options set to them",
        "RESTRICTED (مقيد) - parallel run with Remark Office OMR: student numbers and answers \
         (PDPL personal data). Head-to-head figures stay inside the university and leave it \
         only after the licence review (spec §3.5, Q-08)",
        "This report does not hold release for its 2 settled difference(s) from an answer this \
         exam auto-accepted: they are not in the review queue. To have each decided in Review \
         before release (spec §23.7), queue them (omr compare remark --queue; in the desktop \
         app, Queue for review). 3 parallel-run difference(s) wait in Review (MRK-001 \
         parallel_run_disagreement), 3 queued from this comparison and hold release until the \
         instructor decides each against the bubble row; each decision is recorded as a field \
         label (spec §23.7).",
        "the licence review of parallel runs with Remark (Q-08) recorded by Legal on 2026-11-01 \
         does not permit them: no comparison is made; ask the university's legal affairs, or \
         remove licence_review.json from the private key folder if the decision was recorded in \
         error",
        "SYS-012 project is locked by another writer: C:/exams/cs211/project.omrproj; another \
         program has the exam open for writing (an `omr` command or a desktop window): close it \
         and try again",
        "the key cannot be confirmed yet: 2 row(s) need your decision: version A question 5: \
         the key sheets disagree (--answer 5=…); version B question 7: no answer read (--answer \
         7=…). Decide each one with --answer QUESTION=ANSWER (B; A|C to accept both; * to void) \
         together with --version and confirm again",
        "the key cannot be confirmed yet: 1 row(s) need your decision: version A question 5: \
         the key sheets disagree (--answer 5=…). Decide each one with --answer QUESTION=ANSWER \
         (B; A|C to accept both; * to void) and confirm again",
        "version A: the points (exam) do not reproduce 3 Remark total(s) exactly: rows 4, 9; \
         give the points with --points FILE, or check the grading in Remark and export again",
        "refusing to print a national ID or Iqama number on a sheet (§6.7)",
        "SQLite 3.30 is below the required 3.45 (WAL-reset bug, §14.2)",
    ];

    #[test]
    fn no_core_text_reaches_the_window_with_a_command_or_a_section() {
        for c in CORE {
            assert!(technical(c).is_some(), "the core text names nothing: {c}");
            let w = window_words(c);
            assert_eq!(technical(&w), None, "{w}\n  from {c}");
            assert!(
                !w.contains("  ") && !w.contains("()") && !w.contains(" ,"),
                "{w}"
            );
            // each is said by a phrase or a removal: the last resort that says a flag left in
            // the open as words (which no test could tell from plain words) is never needed
            let r = rewritten(c);
            assert_eq!(undash_flags(&r), r, "a flag no phrase says, from {c}");
        }
    }

    /// The core writes a noun for one or many as `row(s)`: the window says it for one or for
    /// many, as the count before it asks, and the verb after a count of one agrees with it. A
    /// noun no count goes with keeps its `(s)`, and so does a name the text quotes; no text of
    /// [`CORE`] reaches the window with one.
    #[test]
    fn a_count_says_its_noun_for_one_or_for_many() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
        };
        says("1 row(s) need your decision", "1 row needs your decision");
        says("2 row(s) need your decision", "2 rows need your decision");
        says("0 row(s) need your decision", "0 rows need your decision");
        says(
            "version A read, 1 question(s) need your decision",
            "version A read, 1 question needs your decision",
        );
        says(
            "the 2 key sheets of version A disagree on 1 question(s): if one of them",
            "the 2 key sheets of version A disagree on 1 question: if one of them",
        );
        says("1 key sheet(s) not usable", "1 key sheet not usable");
        says(
            "1 key sheet(s) not usable: rescan them",
            "1 key sheet not usable: rescan it",
        );
        says(
            "2 key sheet(s) not usable: rescan them",
            "2 key sheets not usable: rescan them",
        );
        says(
            "1 parallel-run difference(s) wait in Review",
            "1 parallel-run difference waits in Review",
        );
        says(
            "3 parallel-run difference(s) wait in Review",
            "3 parallel-run differences wait in Review",
        );
        says(
            "1 parallel-run difference(s) wait in Review, 1 queued from this comparison and hold \
             release until the instructor decides each",
            "1 parallel-run difference waits in Review, 1 queued from this comparison and holds \
             release until the instructor decides each",
        );
        // the sentence after a count of one agrees with it, and the next one is its own
        says(
            "its 1 settled difference(s) from an answer this exam auto-accepted: they are not in \
             the review queue. 2 parallel-run difference(s) wait in Review and hold release",
            "its 1 settled difference from an answer this exam auto-accepted: it is not in the \
             review queue. 2 parallel-run differences wait in Review and hold release",
        );
        says(
            "1 row(s) have no student ID. 2 rows have one twice: they are not matched by ID",
            "1 row has no student ID. 2 rows have one twice: they are not matched by ID",
        );
        says(
            "1 row(s) have a student ID in scientific notation that lost digits (Excel turned it \
             into a number such as 2.21E+09): they cannot be matched by ID",
            "1 row has a student ID in scientific notation that lost digits (Excel turned it into \
             a number such as 2.21E+09): it cannot be matched by ID",
        );
        says(
            "1 bubble row(s) do not show their question number where the page should (covered, \
             cut or folded away): their 5 bubbles are unreadable and sent to review",
            "1 bubble row does not show its question number where the page should (covered, cut \
             or folded away): its 5 bubbles are unreadable and sent to review",
        );
        says(
            "by whole bubble rows (1 row(s) show another row's question number: a fold, a torn \
             and taped sheet, or a scanner feed stall)",
            "by whole bubble rows (1 row shows another row's question number: a fold, a torn and \
             taped sheet, or a scanner feed stall)",
        );
        says(
            "by whole bubble rows (3 row(s) show another row's question number)",
            "by whole bubble rows (3 rows show another row's question number)",
        );
        says(
            "1 item(s) with N < 30 examinees reaching them: low-confidence statistics",
            "1 item with N < 30 examinees reaching it: low-confidence statistics",
        );
        says(
            "1 booklet(s) and 2 Remark row(s) with this ID: paired by their answers",
            "1 booklet and 2 Remark rows with this ID: paired by their answers",
        );
        says(
            "1 student ID(s) appear in more than one row",
            "1 student ID appears in more than one row",
        );
        says(
            "2 student ID(s) appear in more than one row",
            "2 student IDs appear in more than one row",
        );
        says("1 row(s) have no student ID", "1 row has no student ID");
        says(
            "the exam was graded without a key and 1 booklet(s) declare no form; grade it again \
             with this key so their forms are inferred and reviewed",
            "the exam was graded without a key and 1 booklet declares no version; grade it again \
             with this key so its version is inferred and reviewed",
        );
        says(
            "1 student page(s) are phone photos: the phone capture is not calibrated yet, so \
             every answer on them waits for a person",
            "1 student page is a phone photo: the phone capture is not calibrated yet, so every \
             answer on it waits for a person",
        );
        says(
            "2 student page(s) are phone photos: the phone capture is not calibrated yet, so \
             every answer on them waits for a person",
            "2 student pages are phone photos: the phone capture is not calibrated yet, so every \
             answer on them waits for a person",
        );
        says("the IDs differ in 1 digit(s)", "the IDs differ in 1 digit");
        says(
            "do not reproduce 11 Remark total(s) exactly",
            "do not reproduce 11 Remark totals exactly",
        );
        // a noun no count goes with, and a name the text quotes, keep theirs
        for t in [
            "the export gives version(s) A, B",
            "C:/scans/3 page(s).pdf: not a scan",
            "scan(s).pdf",
        ] {
            assert_eq!(window_words(t), t);
        }
        for c in CORE {
            let w = window_words(c);
            assert!(!w.contains("(s)"), "{w}\n  from {c}");
        }
    }

    /// The window's own counts say their noun for one or for many; the core's readiness counts,
    /// which it writes in the plural, read in the singular for one.
    #[test]
    fn a_count_of_one_reads_in_the_singular() {
        assert_eq!(plural(1, "Remark workbook"), "1 Remark workbook");
        assert_eq!(plural(3, "key-sheet row"), "3 key-sheet rows");
        assert_eq!(plural(0, "version"), "0 versions");
        assert_eq!(singular("1 versions inferred"), "1 version inferred");
        assert_eq!(
            singular("1 high-confidence mis-keys to decide"),
            "1 high-confidence mis-key to decide"
        );
        assert_eq!(
            singular("1 ERROR/BLOCKER review items open"),
            "1 ERROR/BLOCKER review item open"
        );
        assert_eq!(singular("11 provisional totals"), "11 provisional totals");
    }

    /// A spec file that sets no cancel mode is refused by the core as [`CORE`] quotes it, and
    /// said in the window's words: the cancel modes as a spec file spells them, without the
    /// lint rule and the code quotes. The refusal comes from the core here, so that a rewording
    /// of it fails this test.
    #[test]
    fn a_spec_file_without_a_cancel_mode_is_refused_in_the_windows_words() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut spec = omr_forms::TemplateSpec::standard(
            omr_model::ExamId::new_v7(),
            20,
            4,
            omr_model::CancelMode::EraseOnly,
        );
        spec.cancel_mode = None;
        let file = dir.path().join("sheet.json");
        let json = serde_json::json!({"template": spec, "exam_key_hex": "6d".repeat(32)});
        std::fs::write(&file, serde_json::to_vec(&json).expect("json")).expect("spec file");
        let inputs = omr_app::define::Inputs::new(omr_app::define::Sheet::Spec(file.clone()), 20);
        let core = omr_app::define::define(&inputs)
            .expect_err("refused")
            .message()
            .replace(&file.display().to_string(), "sheet.json");
        assert!(CORE.contains(&core.as_str()), "not quoted in CORE: {core}");
        assert_eq!(
            window_words(&core),
            "sheet.json: the sheet spec sets no cancel_mode, so the marking convention printed on \
             the sheets is unknown; set cancel_mode in the spec to the one the sheets print \
             (EraseOnly, CrossCancels or FillCancelsCheck)"
        );
    }

    /// What a core text quotes (a file name, a path, a name) is left as it is, even beside
    /// what is taken out: only the core's own shapes are removed.
    #[test]
    fn the_names_a_text_quotes_are_left_as_they_are() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
        };
        says(
            "key--final.pdf page 1 could not be read (REG-003 no page frame); rescan the key \
             sheet, or give the key as a file (omr key replace --key key.csv)",
            "key--final.pdf page 1 could not be read (REG-003 no page frame); rescan the key \
             sheet, or give the key as a file (Replace key… in Setup)",
        );
        says(
            "C:/scans/Ali  Hassan,,1.pdf: no page could be read (omr survey); check the folder",
            "C:/scans/Ali  Hassan,,1.pdf: no page could be read; check the folder",
        );
        says(
            "scan (1.pdf: rescan it, or replace the key (omr key replace)",
            "scan (1.pdf: rescan it, or replace the key",
        );
        // a decision id, a decision or a flag in the shape a name or a path can take
        says(
            "mapping to unknown CLO `LO2 (Q-12)`",
            "mapping to unknown CLO LO2 (Q-12)",
        );
        says(
            "Quiz (Q-01).pdf page 1 could not be read (REG-003 no page frame); rescan the key \
             sheet, or give the key as a file (omr key replace --key key.csv)",
            "Quiz (Q-01).pdf page 1 could not be read (REG-003 no page frame); rescan the key \
             sheet, or give the key as a file (Replace key… in Setup)",
        );
        for t in [
            "CS211 midterm--section2.pdf p.3",
            "C:/scans/midterm--v2.pdf: cannot read it; check the path of the file",
            "Quiz Q-01 (sec 2).pdf p.3",
            "CS211 (omr batch).pdf p.2",
            "Booklet 0057 (scan--006.jpg page 1)",
            "Booklet 0057 (omr-scans/scan-006.jpg page 1)",
            "no page could be read (see C:/Users/a/omr-scans/day2); check the folder",
            "2 key sheets: Q-12 key.pdf (named)",
            "CS211--final.xlsx: an objective (Q-12 retake) with no question",
            "Knowledge §2.3: 4 questions",
            "Ali  Hassan, 1,,3",
            "Quiz (Q-01).xlsx: no version column filled; taken as version A (same answer key)",
            "group LO2 (Q-12) has 3 possible points, Q-12) of version A",
            "objective 'Ethics (decision making)' has no question",
            "objective 'Ethics (decision B making)' has no question",
            "C:/scans/midterm --final.pdf: cannot read it; check the path of the file",
            "Booklet 0057 (midterm --final.pdf page 1)",
            "no page could be read (see D:\\exams --old\\day2); check the folder",
        ] {
            assert_eq!(window_words(t), t);
        }
    }

    /// The decision ids the window takes out are the only ones a text of the core can name:
    /// the sources of the crates under the window name no other outside their comments.
    #[test]
    fn the_core_names_no_decision_id_the_window_keeps() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir(&crates)
            .expect("the crates folder")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| !p.ends_with("shell-slint"))
            .map(|p| p.join("src"))
            .filter(|p| p.is_dir())
            .collect();
        assert!(dirs.len() > 5, "the core's crates: {dirs:?}");
        let mut named = Vec::new();
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).expect("a source folder").flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&p).expect("a source file");
                for line in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
                    for (i, _) in line.match_indices("Q-") {
                        if let Some(id) = line.get(i..i + 4)
                            && id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
                            && (i == 0 || !line.as_bytes()[i - 1].is_ascii_alphanumeric())
                            && !DECISIONS.contains(&id)
                        {
                            named.push(format!("{}: {line}", p.display()));
                        }
                    }
                }
            }
        }
        assert!(named.is_empty(), "{named:#?}");
    }

    #[test]
    fn the_window_names_its_own_controls() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
        };
        says(
            "key INFERRED from the sheets (SCO-003): not releasable until the real key replaces \
             it (Setup › Replace key…, or omr key replace)",
            "key INFERRED from the sheets (SCO-003): not releasable until the real key replaces \
             it (Setup › Replace key…)",
        );
        says(
            "1 ERROR/BLOCKER open, 1 of them a probable mis-key (SCO-001): keep the key with a \
             reason and a note (omr review list --lane scoring)",
            "1 ERROR/BLOCKER open, 1 of them a probable mis-key (SCO-001): keep the key with a \
             reason and a note in Review",
        );
        says(
            "the key sheet is for version C, which this exam does not use (A, B); grade with \
             --forms including C, or leave the sheet out",
            "the key sheet is for version C, which this exam does not use (A, B); grade the \
             scans with version C among the exam's versions (Versions, on the New exam card), \
             or leave the sheet out",
        );
        says(
            "decide question 5 when you confirm them (omr key confirm --answer 5=A|C), or give \
             the whole key as a file (omr key replace)",
            "decide question 5 when you confirm them in Setup (Key from answer sheets), or give \
             the whole key as a file with Replace key…",
        );
        says(
            "the ID scheme Iau has 10: pass --id-scheme digits:8",
            "the ID scheme Iau has 10: type digits:8 in Student ID scheme (Advanced options of \
             New exam)",
        );
        says(
            "Head-to-head figures stay inside the university and leave it only after the \
             licence review (spec §3.5, Q-08)",
            "Head-to-head figures stay inside the university and leave it only after the \
             licence review",
        );
        says(
            "`+` is an AND key (all of these answers required, spec §10.1), which this version \
             does not score yet",
            "+ is an AND key (all of these answers required), which this version does not score \
             yet",
        );
        says(
            "decide it: change the key to C (decision C), void the item (decision void), or keep \
             the key (decision ack --reason … --note …); flags never re-key",
            "decide it: change the key to C, void the item, or keep the key; flags never re-key",
        );
        says(
            "C:/exams/cs211: no graded exam here; run `omr grade … --out DIR` first, then point \
             --project at DIR",
            "C:/exams/cs211: no graded exam here",
        );
        says(
            "B overrides the proposal (C): give a reason code (§13.4), e.g. KEY_ERROR, \
             OTHER (CLI: --reason CODE [--note TEXT])",
            "B overrides the proposal (C): choose a reason for it",
        );
        // a flag the phrases do not know is said as words, never shown as typed
        says("unknown --cancel-mode value", "unknown cancel mode value");
        says("use --cancel-mode.", "use cancel mode.");
        says(
            "Licence review (Q-08): not recorded, so open",
            "Licence review: not recorded, so open",
        );
    }

    #[test]
    fn plain_text_is_left_as_it_is() {
        for t in [
            "Key version 2 in force: the exam was rescored",
            "scans (1).pdf: 3 pages; version A (2 booklets)",
            "project.omr is not an OMR marker",
            "Q12 of version A-Q3 · TP-154 · SCO-003 · page 3--4",
        ] {
            assert_eq!(window_words(t), t);
        }
        assert_eq!(technical("project.omr is not an OMR marker"), None);
        assert_eq!(technical("Remark Office OMR · A-Q12 · SCO-003"), None);
        assert!(technical("open it with omr-desktop --workspace").is_some());
        assert!(technical("Q-08").is_some());
        assert!(technical("Undone: the item is open again (compensating event)").is_some());
        assert!(technical("Compensating event; the log is never rewritten").is_some());
        assert!(technical("What-if preview: not in the desktop shell yet").is_some());
        assert_eq!(
            technical("What-if preview: not in the desktop app yet"),
            None
        );
    }

    /// The system's error number the core quotes after the system's words ("(os error 2)") never
    /// reaches the window, wherever it stands: the system's words stay, without the full stop
    /// that ended them before the number unless a sentence follows. A name that holds such a
    /// parenthesis is left as it is.
    #[test]
    fn the_systems_error_number_is_left_out() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
        };
        says(
            "C:/remark/nowhere.xlsx: The system cannot find the file specified. (os error 2); \
             check the path of the file",
            "C:/remark/nowhere.xlsx: The system cannot find the file specified; check the path \
             of the file",
        );
        says(
            "/remark/nowhere.xlsx: No such file or directory (os error 2); check the path of the \
             file",
            "/remark/nowhere.xlsx: No such file or directory; check the path of the file",
        );
        says("Access is denied. (os error 5)", "Access is denied");
        says(
            "cannot open the file manager (Access is denied. (os error 5))",
            "cannot open the file manager (Access is denied)",
        );
        says(
            "Access is denied. (os error 5). Close the program that has it open",
            "Access is denied. Close the program that has it open",
        );
        says(
            "Access is denied. (os error 5) Close the program that has it open",
            "Access is denied. Close the program that has it open",
        );
        says(
            "The parameter is incorrect. (os error -2147024809); check the path",
            "The parameter is incorrect; check the path",
        );
        for t in [
            "C:/scans/notes (os error 5).txt: not a scan",
            "the log (os error codes) is kept",
            "Access is denied (os error five)",
        ] {
            assert_eq!(window_words(t), t);
        }
    }

    /// What to do about the folder of Mizan's own data is said without the setting that would
    /// move it, which no window can change.
    #[test]
    fn the_folder_of_mizans_own_data_is_said_without_its_setting() {
        assert_eq!(
            window_words(
                "cannot create the folder: Mizan is not allowed to use it; make the folder \
                 writable by this user only, or set OMR_KEY_DIR to a private local folder (not a \
                 sync or network folder)"
            ),
            "cannot create the folder: Mizan is not allowed to use it; make that folder writable \
             by you only"
        );
    }

    /// A status of a CLO file's row that Mizan does not know is said in quotes, a status of
    /// several words too, beside the two it knows: the core's back-ticks alone kept them apart,
    /// and without them the window ran them into its sentence ("write approved, or imported,
    /// needs review for a row to approve later").
    #[test]
    fn a_clo_status_mizan_does_not_know_is_said_in_quotes() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
        };
        says(
            "CLO file, CLO2: status `final`: write `approved`, or `imported, needs review` for a \
             row to approve later",
            "CLO file, CLO2: Mizan does not know the status \"final\"; write \"approved\" in the \
             status column, or \"imported, needs review\" for a row to be approved later in Setup",
        );
        // the core's own refusal, as it words it now
        let file = "clo,domain,title,questions,status\nCLO1,K,Recall,1-3,Not Approved\n";
        let e = omr_app::exam::read_clo_csv(file.as_bytes(), 10).expect_err("refused");
        says(
            &e.message(),
            "CLO file, CLO1: Mizan does not know the status \"not approved\"; write \"approved\" \
             in the status column, or \"imported, needs review\" for a row to be approved later in \
             Setup",
        );
    }

    /// What the core found on a page it did not read, each as the core words it (its engines,
    /// the copies of a sheet), and the window's words for it. What its PDF reader finds on a
    /// compact PDF comes from the core itself ([`compact_pdf_page`]).
    const NOT_READ: &[(&str, &str)] = &[
        (
            "scan-007.jpg page 1: print scale 1.247 outside 0.80–1.10 (wrong template or \
             photocopy)",
            "scan-007.jpg page 1: the sheet is 1.247 times the size of this exam's sheet, outside \
             0.80 to 1.10 (another exam's sheet, or a photocopy)",
        ),
        (
            "booklet 12 page 1 was scanned again and the marks differ; another copy is graded, \
             this one is held out (keep it as not exam material, or rescan and grade again \
             without the wrong copy)",
            "booklet 12 page 1 was scanned again and the marks differ; another copy is graded, \
             this one is held out: if it is the wrong copy, choose Acknowledge to leave it out; \
             if it is the right one, grade the scans again without the wrong copy's file, as a \
             new exam (New exam…)",
        ),
        // the page code of a sheet Mizan printed itself: two copies, each checked
        (
            "both page-code copies are MAC-valid but differ: split into provisional booklets",
            "the two page codes printed on the sheet are both genuine but differ: its pages are \
             kept as separate booklets for now",
        ),
        (
            "valid page-code MAC but unknown template revision 3: assign a matching revision; \
             never auto-graded",
            "the page code is genuine but names print 3 of the sheet, which this exam does not \
             have, so the page is not graded",
        ),
        (
            "one page-code copy fails its MAC; the MAC-valid copy is used",
            "one of the two page codes printed on the sheet is not genuine; the other one is used",
        ),
        (
            "one page-code copy is unreadable; the MAC-valid copy is used",
            "one of the two page codes printed on the sheet cannot be read; the other one is used",
        ),
        (
            "no MAC-valid page-code copy (malformed payload, tag does not verify): foreign, \
             forged or old sheet; never auto-graded",
            "no genuine page code on the sheet: a sheet of another exam, a forged sheet or an old \
             print, so the page is not graded",
        ),
        (
            "no page-code copy decoded (echo-line OCR not available): attach the page manually",
            "the page code printed on the sheet could not be read",
        ),
        // a page on which the sheet was not found: what the engines looked for, and the remedy
        // the core adds unless the finding says what to do
        (
            "scan-009.jpg page 1: no bubble lattice found (no option pitch); check that the page \
             is this exam's answer sheet; rescan it flat and upright, or acknowledge it as not \
             exam material",
            "scan-009.jpg page 1: no rows of answer bubbles were found on the page; check that the \
             page is this exam's answer sheet; rescan it flat and upright, or choose Acknowledge \
             to leave it out",
        ),
        (
            "only 12 bubble rings detected",
            "only 12 answer bubbles show on the page, too few to find this exam's sheet",
        ),
        (
            "only 1 bubble rings detected",
            "only 1 answer bubble shows on the page, too few to find this exam's sheet",
        ),
        (
            "coarse alignment with the blank form failed",
            "the page could not be lined up with this exam's blank sheet",
        ),
        (
            "page does not correlate with the blank form (NCC 0.142)",
            "the page does not match this exam's blank sheet",
        ),
        (
            "orientation undecided: the page correlates with the blank form about as well upright \
             as upside down (NCC margin 0.031); rescan it upright",
            "Mizan cannot tell whether the page is upright or upside down; rescan it upright",
        ),
        (
            "fewer than 2 corner tags of one known set (found IDs [3, 17]); foreign-form path",
            "fewer than two corner marks of this exam's sheet were found on the page",
        ),
        (
            "corner tags found but no usable fit (degenerate geometry)",
            "the corner marks of this exam's sheet were found, but the sheet could not be fitted \
             to them",
        ),
    ];

    /// What the core says of page 1 of `compact.pdf`, a PDF of one page that draws a 10 × 10
    /// grey image with the dictionary entries `image` (object 6 is a 1 × 1 image to point to).
    fn compact_pdf_page(image: &str) -> String {
        let stream = |dict: &str, data: &[u8]| {
            let mut s = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
            s.extend_from_slice(data);
            s.extend_from_slice(b"\nendstream");
            s
        };
        let grey = "/Type /XObject /Subtype /Image /ColorSpace /DeviceGray";
        let objects = [
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Resources << /XObject << /Im0 \
              5 0 R >> >> /Contents 4 0 R >>"
                .to_vec(),
            stream("", b"q 10 0 0 10 0 0 cm /Im0 Do Q"),
            stream(
                &format!("{grey} /Width 10 /Height 10 {image}"),
                &[0xFF; 100],
            ),
            stream(
                &format!("{grey} /Width 1 /Height 1 /BitsPerComponent 8"),
                &[0xFF],
            ),
        ];
        let mut pdf = b"%PDF-1.5\n".to_vec();
        let mut at = Vec::new();
        for (k, o) in objects.iter().enumerate() {
            at.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", k + 1).as_bytes());
            pdf.extend_from_slice(o);
            pdf.extend_from_slice(b"\nendobj\n");
        }
        let xref = pdf.len();
        let size = objects.len() + 1;
        pdf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for a in at {
            pdf.extend_from_slice(format!("{a:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n")
                .as_bytes(),
        );
        let file = std::path::Path::new("compact.pdf");
        let src = omr_app::ingest::SourceFile::from_bytes(file, pdf).expect("a PDF");
        let (open, _) = omr_app::ingest::open_source(&src);
        omr_app::ingest::decode_page(&src, &open, 0, "compact-p1")
            .expect_err("not read")
            .detail
    }

    /// The words of the core and its engines a reviewer has no use for: the PDF format's
    /// names, the page code's check, a template, the core's own decisions, how the engines find
    /// a sheet on a page.
    const ENGINE_WORDS: &[&str] = &[
        "JBIG2",
        "MRC",
        "MAC",
        "page-code copy",
        "OCR",
        "template",
        "regrade",
        "not exam material",
        "auto-graded",
        "manually",
        "lattice",
        "NCC",
        "corner tag",
        "degenerate",
    ];

    /// A page the core did not read says what was found and what to do with this window's
    /// controls (Acknowledge, New exam) and the scanner's own setting (compact PDF).
    #[test]
    fn a_page_the_core_did_not_read_is_said_in_the_windows_words() {
        let says = |core: &str, window: &str| {
            assert_eq!(window_words(core), window, "from {core}");
            for w in ENGINE_WORDS {
                assert!(!window.contains(w), "{w:?} in {window}");
            }
        };
        // the core's remedies, as it words them now
        let remedy = |code: &str| omr_app::review::remedy(code).expect("a remedy");
        says(
            remedy("CAP-004"),
            "scan the sheets again with compact PDF off",
        );
        says(
            remedy("REG-001"),
            "check that the page is this exam's answer sheet; rescan it flat and upright, or \
             choose Acknowledge to leave it out",
        );
        says(
            remedy("REG-004"),
            "check that it is this exam's sheet, printed at 100 % (no \"fit to page\", not a \
             photocopy), and rescan it flat and straight; a sheet of another exam is graded in \
             that exam (New exam…); never key its answers from this page",
        );
        for code in ["IDN-001", "IDN-002"] {
            says(
                remedy(code),
                "grade the sheet in the exam it belongs to (New exam…), rescan it if its page \
                 code is damaged, or choose Acknowledge to leave it out",
            );
        }
        says(
            remedy("COL-004"),
            "check which copy is right against the paper sheet: if this one is wrong, choose \
             Acknowledge to leave it out; if it is the right one, grade the scans again without \
             the wrong copy's file, as a new exam (New exam…)",
        );
        // a compact PDF's page: a JBIG2 image (with its globals, or none) and a masked image,
        // each found as itself
        let found = [
            "/BitsPerComponent 1 /Filter /JBIG2Decode",
            "/BitsPerComponent 1 /Filter /JBIG2Decode /DecodeParms << /JBIG2Globals 6 0 R >>",
            "/BitsPerComponent 8 /SMask 6 0 R",
        ]
        .map(compact_pdf_page);
        assert!(
            found[0] != found[1] && found[1] != found[2] && found[0] != found[2],
            "{found:?}"
        );
        for core in &found {
            says(
                core,
                "compact.pdf page 1: the scanner saved the page as a compact PDF, which can change \
                 faint marks, so it is not graded; scan the sheets again with compact PDF off",
            );
        }
        for (core, window) in NOT_READ {
            says(core, window);
        }
    }

    /// A check of the key the core runs when the key is confirmed names the version it found
    /// the pattern in, not the code of the check.
    #[test]
    fn a_check_of_the_key_names_its_version_not_its_code() {
        let form = omr_model::FormCode(1);
        let run = omr_scoring::LetterPattern::Run {
            form,
            len: 6,
            end: 17,
        };
        assert_eq!(
            window_words(&run.public_text("B")),
            "the key of version B has 6 identical letters in a row (ending at question 17); \
             check the key in Setup"
        );
        let uneven = omr_scoring::LetterPattern::Distribution {
            form,
            counts: vec![7, 6, 5, 2, 0],
            m: 5,
            chi2: 13.5,
            p: 0.004,
        };
        assert_eq!(
            window_words(&uneven.public_text("A")),
            "the key of version A uses its letters unusually unevenly (p = 0.004); check the key \
             in Setup; one option is never keyed: if the exam uses 4 options, grade with Options \
             per question set to 4"
        );
    }

    /// The window titles the codes of a page the core did not read as its help does, in words
    /// that cover every case of the code; every other code keeps its catalogue title, without
    /// the identifier the catalogue keeps for one (MRK-016).
    #[test]
    fn a_code_is_titled_in_the_windows_words() {
        for (code, t) in [
            ("CAP-001", "File that cannot be read"),
            ("CAP-004", "Compact PDF"),
            ("REG-001", "Sheet not found on the page"),
            ("REG-004", "Sheet at the wrong size, stretched or skewed"),
            ("IDN-001", "Page code unreadable, or one of its two copies"),
            ("IDN-002", "Sheet of another exam or version"),
            ("COL-004", "Same sheet number, different marks"),
            ("MRK-016", "Calibration fallback (small batch)"),
            ("MRK-001", "Low-confidence mark"),
            ("SCO-003", "Key missing or incomplete"),
        ] {
            assert_eq!(title(code), t, "{code}");
        }
        for def in omr_model::catalogue::CATALOGUE {
            let t = title(def.code);
            assert!(!t.is_empty() && !t.contains('`'), "{}: {t}", def.code);
            for w in [
                "JBIG2",
                "fiducial",
                "anisotropy",
                "fillable-PDF",
                "tracker",
                "zero-byte",
            ] {
                assert!(!t.contains(w), "{}: {t}", def.code);
            }
        }
        assert_eq!(title("XYZ-999"), "");
    }

    /// The window calls a version of the exam a version, where the core calls it a form: the
    /// codes of a version are titled as their help heads them, and the core's summary of a mark,
    /// what choosing a version does, its count of the versions inferred from the answers and its
    /// refusals of a key say "version", as every text of [`CORE`] does; "form" names only the CLO
    /// file's column. The release readiness names no code: the mis-keys to decide are said without
    /// SCO-001, by the confidence that puts them there.
    #[test]
    fn a_version_is_called_a_version_not_a_form() {
        assert_eq!(title("IDN-003"), "Version conflict");
        assert_eq!(title("SCO-005"), "Version not identified");
        for (core, window) in [
            (
                "Question 17, form B. A 0.04, B 0.82, C 0.05, D 0.31. Suggestion B, engine.",
                "Question 17, version B. A 0.04, B 0.82, C 0.05, D 0.31. Suggestion B, engine.",
            ),
            (
                "Question 3, form ?. A 0.02, B 0.03. Suggestion none, engine.",
                "Question 3, version ?. A 0.02, B 0.03. Suggestion none, engine.",
            ),
            (
                "The booklet is scored under the chosen form",
                "The booklet is scored under the chosen version",
            ),
            ("2 forms inferred", "2 versions inferred"),
            (
                "3 probable mis-keys (SCO-001) to decide",
                "3 high-confidence mis-keys to decide",
            ),
            (
                "the exam was graded without a key and 3 booklet(s) declare no form; grade it \
                 again with this key (omr grade --key) so their forms are inferred and reviewed",
                "the exam was graded without a key and 3 booklets declare no version; grade the \
                 scans again as a new exam with this key (New exam) so their versions are inferred \
                 and reviewed",
            ),
            (
                "the exam was graded without a key and 1 booklet(s) declare no form; grade it \
                 again with this key (omr grade --key) so their forms are inferred and reviewed",
                "the exam was graded without a key and 1 booklet declares no version; grade the \
                 scans again as a new exam with this key (New exam) so its version is inferred and \
                 reviewed",
            ),
        ] {
            assert_eq!(window_words(core), window, "from {core}");
        }
        // every core text the tests quote says "version" in the window: "form" names only the
        // CLO file's column
        for c in CORE {
            let w = window_words(c);
            let words: Vec<&str> = w
                .split(|ch: char| !ch.is_alphanumeric())
                .filter(|x| !x.is_empty())
                .collect();
            for (i, x) in words.iter().enumerate() {
                if matches!(*x, "form" | "forms" | "Form" | "Forms") {
                    assert_eq!(words.get(i + 1), Some(&"column"), "{w}\n  from {c}");
                }
            }
        }
        for (core, window) in [
            ("1 forms inferred", "1 version inferred"),
            (
                "1 probable mis-keys (SCO-001) to decide",
                "1 high-confidence mis-key to decide",
            ),
        ] {
            assert_eq!(singular(&window_words(core)), window, "from {core}");
        }
    }

    /// A key-sheet row says why it waits for the instructor without the code of the check it
    /// raises, and names what the reading of a row read as one answer raised by the titles of
    /// its codes.
    #[test]
    fn a_key_sheet_row_says_its_reason_without_a_code() {
        use omr_scoring::SheetCell;
        for cell in [
            SheetCell::MultiMark {
                options: vec![0, 2],
            },
            SheetCell::Blank,
            SheetCell::NotPrinted { option: 5 },
            SheetCell::Uncertain { proposal: None },
        ] {
            let (code, reason) = (
                cell.code().expect("a code"),
                cell.reason().expect("a reason"),
            );
            let core = format!("{code} {reason}");
            assert_eq!(key_row_words(&core), window_words(reason), "from {core}");
        }
        // the choices of a row that waits, in the words of its buttons (Accept A|C, Void), not
        // in a key file's (A|C, *), its code before them or not
        let says = |cell: SheetCell, window: &str| {
            let reason = cell.reason().expect("a reason");
            assert_eq!(window_words(reason), window, "from {reason}");
            let core = format!("{} {reason}", cell.code().expect("a code"));
            assert_eq!(key_row_words(&core), window, "from {core}");
        };
        says(
            SheetCell::MultiMark {
                options: vec![0, 2],
            },
            "several marks on a single-answer question: choose the answer, or accept every \
             marked option",
        );
        says(
            SheetCell::Blank,
            "no mark: a blank keyed question; give its answer, or void the question",
        );
        says(
            SheetCell::NotPrinted { option: 5 },
            "a mark on an option the exam does not use: give the answer, or void the question",
        );
        for (core, window) in [
            (
                "SCO-003 the key sheets of this version disagree: give the answer",
                "the key sheets of this version disagree: give the answer",
            ),
            (
                "MRK-003 an erased mark was resolved to this answer: check the crop",
                "an erased mark was resolved to this answer: check the crop",
            ),
            ("MRK-001", "low-confidence mark"),
            (
                "MRK-001 MRK-010",
                "low-confidence mark; stain, smudge or crease",
            ),
            ("decided by you", "decided by you"),
            ("", ""),
        ] {
            assert_eq!(key_row_words(core), window, "from {core}");
        }
    }

    /// The flags of item analysis name their figures in words, as Results' item analysis does
    /// ("Corrected item–rest r"): the core names them by its formulas' identifiers (`r_ir`,
    /// `r_key`), in Results' flags and in a probable mis-key's notice.
    #[test]
    fn an_item_flag_names_its_figures_in_words() {
        for (core, window) in [
            (
                "Low discrimination (r_ir = 0.08)",
                "Low discrimination (item–rest r = 0.08)",
            ),
            (
                "Low discrimination (r_ir = -0.03)",
                "Low discrimination (item–rest r = -0.03)",
            ),
            (
                "Probable mis-key: D (r_key = -0.14, r_D = 0.21)",
                "Probable mis-key: D (item–rest r: key -0.14, D 0.21)",
            ),
            (
                "A-Q12: Probable mis-key: B (r_key = -0.31, r_B = 0.40) (possible — insufficient \
                 data)",
                "A-Q12: Probable mis-key: B (item–rest r: key -0.31, B 0.40) (possible — \
                 insufficient data)",
            ),
        ] {
            assert_eq!(window_words(core), window, "from {core}");
        }
        // the flags whose figures are named in words already are left as they are
        for t in [
            "Too hard or guessed (p = 0.25, r = 0.05)",
            "Top group prefers D (45 % vs key 30 %)",
            "Distractor outperforms key: C (p = 0.40, key p = 0.20)",
            "Probable mis-keyed option: B (r = -0.12) keyed, C (r = 0.30) not",
            "Non-functioning distractor B (P = 3.2 %)",
        ] {
            assert_eq!(window_words(t), t);
        }
    }
}
