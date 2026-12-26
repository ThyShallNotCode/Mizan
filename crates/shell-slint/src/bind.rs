//! Binding: copies [`Backend`] view-models into the Slint globals and turns UI callbacks into
//! backend calls. Formatting for display lives here; decisions never do (spec §4.7).

use crate::backend::{
    self as b, Backend, Decision, ExamId, ItemId, Lane, ReviewAction, ReviewKind,
};
use crate::host::{DemoStart, Host, PickKind, PickRequest, PickTarget, Prefs};
use crate::keymap::{self, GlobalKey, KeyContext, ReviewKey};
use crate::platform::{self, Modifier, Platform, ShortcutKey};
use crate::ui::{self as s, AppWindow};
use crate::words::plural;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

// ------------------------------------------------------------------------------------ helpers

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// The model to set on a list property for `rows`. Slint destroys and rebuilds every element of
/// a repeater whose model is replaced, and focus, hover and a press in progress go with them; so
/// a property that already holds a `VecModel` keeps it, with only the changed rows set and the
/// tail pushed or removed. Anything else (the empty default) gets a new `VecModel` once.
fn sync<T: Clone + PartialEq + 'static>(current: ModelRc<T>, rows: Vec<T>) -> ModelRc<T> {
    sync_with(current, rows, |_, _| {})
}

/// [`sync`] for rows that hold lists of their own: `adopt(old, new)` gives the new row the old
/// row's inner models (see [`adopt`]), so an unchanged row compares equal (models compare by
/// identity) and the elements inside it stay as well.
fn sync_with<T: Clone + PartialEq + 'static>(
    current: ModelRc<T>,
    rows: Vec<T>,
    adopt: impl Fn(&T, &mut T),
) -> ModelRc<T> {
    let Some(vm) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return model(rows);
    };
    let n = rows.len();
    for (i, mut row) in rows.into_iter().enumerate() {
        match vm.row_data(i) {
            Some(old) => {
                adopt(&old, &mut row);
                if old != row {
                    vm.set_row_data(i, row);
                }
            }
            None => vm.push(row),
        }
    }
    while vm.row_count() > n {
        vm.remove(vm.row_count() - 1);
    }
    current
}

/// Syncs a new row's inner list into the old row's model and puts that model in the new row.
fn adopt<T: Clone + PartialEq + 'static>(old: &ModelRc<T>, new: &mut ModelRc<T>) {
    *new = sync(old.clone(), new.iter().collect());
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

/// The tone a command's error is said in: a failure (the exam's folder, the disk, Mizan itself)
/// in the error tone, announced at once; a refusal (not there, not valid, not allowed now) as
/// a warning.
fn tone_of(e: &b::BackendError) -> s::Tone {
    match e {
        b::BackendError::Failed(_) => s::Tone::Error,
        b::BackendError::NotFound(_) | b::BackendError::Invalid(_) | b::BackendError::Denied(_) => {
            s::Tone::Warning
        }
    }
}

/// "1,284".
pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Signed decimal with a true minus sign (U+2212), as in typeset tables.
fn signed(x: f64, places: usize) -> String {
    let t = format!("{:.*}", places, x.abs());
    if x < 0.0 && t.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("\u{2212}{t}")
    } else {
        t
    }
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

/// `text`, or "–" when it is empty (a value the exam does not have, never a blank).
fn or_dash(text: impl AsRef<str>) -> String {
    match text.as_ref() {
        "" => "–".to_string(),
        t => t.to_string(),
    }
}

/// Joins the non-empty parts with `sep` (view-models leave unknown parts empty).
fn join(parts: &[&str], sep: &str) -> String {
    parts
        .iter()
        .filter(|p| !p.trim().is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(sep)
}

/// The parallel run's request from the Compare field's paths: Remark's workbooks, and any
/// `.csv` among them as handwritten student numbers (`file,page,student_id`).
fn compare_request(paths: Vec<PathBuf>) -> b::RemarkRequest {
    let (handwritten, workbooks): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
    });
    b::RemarkRequest {
        workbooks,
        points: b::RemarkPoints::FromWorkbooks,
        handwritten,
    }
}

/// One typed path: surrounding blanks and quotes stripped (Explorer's "Copy as path" quotes
/// it), `~/` (or `~\` on Windows) for the home folder. `None` when nothing is left.
fn typed_path(text: &str) -> Option<PathBuf> {
    let p = text.trim().trim_matches(|c| c == '"' || c == '\'');
    if p.is_empty() {
        return None;
    }
    let rest = p
        .strip_prefix('~')
        .and_then(|r| r.strip_prefix(std::path::is_separator));
    Some(match (rest, std::env::home_dir()) {
        (Some(rest), Some(h)) => h.join(rest),
        _ => PathBuf::from(p),
    })
}

/// A path whole as the window writes one it proposes, `~` for the home folder (the status bar's
/// way), so the folders below it read the same on every computer; [`one_path`] and
/// [`scan_paths`] read it back.
pub fn home_path(p: &Path) -> String {
    let home = std::env::home_dir();
    match home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => p.display().to_string(),
    }
}

/// A folder named whole as a row of Settings names it: [`home_path`], as one left-to-right run
/// when it holds right-to-left text ([`crate::bidi::path_text`]), so its folders stay in their
/// order.
fn folder_text(dir: &Path) -> String {
    crate::bidi::path_text(&home_path(dir))
}

/// The folder of Mizan's own data as Settings names it ([`folder_text`]), or that this account
/// has none (no APPDATA, or no HOME), never an empty row.
fn data_folder_text(dir: Option<&Path>) -> String {
    dir.map_or_else(|| "No folder for this account".into(), folder_text)
}

/// The scan files or folders typed into a field that takes several: separated by `;` or new
/// lines, each read as [`one_path`] reads one.
pub fn scan_paths(text: &str) -> Vec<PathBuf> {
    text.split([';', '\n']).filter_map(typed_path).collect()
}

/// The path typed into a field that takes one file or folder (a key, roster or CLO file, a
/// report folder): the whole text, so a `;` in a file name stays part of it.
pub fn one_path(text: &str) -> Option<PathBuf> {
    typed_path(text.lines().next().unwrap_or_default())
}

/// True when 1-based question `q` is in `ranges` (`1-8,11,13-14`).
fn in_ranges(ranges: &str, q: usize) -> bool {
    ranges.split(',').any(|r| {
        let mut ends = r.split('-').map(|x| x.trim().parse::<usize>().ok());
        match (ends.next().flatten(), ends.next()) {
            (Some(a), None) => a == q,
            (Some(a), Some(Some(z))) => (a..=z).contains(&q),
            _ => false,
        }
    })
}

/// A blank sheet for a thumbnail whose page image is not available, or not decoded yet (the
/// neutral placeholder while it is decoded in the background; never an invented scan).
fn blank_sheet() -> Image {
    let mut px = SharedPixelBuffer::<Rgba8Pixel>::new(1, 1);
    px.make_mut_slice()[0] = Rgba8Pixel {
        r: 0xF4,
        g: 0xF2,
        b: 0xEC,
        a: 0xFF,
    };
    Image::from_rgba8(px)
}

fn tone(t: b::Tone) -> s::Tone {
    match t {
        b::Tone::Neutral => s::Tone::Neutral,
        b::Tone::Primary => s::Tone::Primary,
        b::Tone::Accent => s::Tone::Accent,
        b::Tone::Success => s::Tone::Success,
        b::Tone::Warning => s::Tone::Warning,
        b::Tone::Error => s::Tone::Error,
        b::Tone::Info => s::Tone::Info,
    }
}

fn severity(v: b::Severity) -> s::Severity {
    match v {
        b::Severity::Info => s::Severity::Info,
        b::Severity::Warn => s::Severity::Warn,
        b::Severity::Error => s::Severity::Error,
        b::Severity::Blocker => s::Severity::Blocker,
    }
}

fn mark(m: b::MarkState) -> s::MarkState {
    match m {
        b::MarkState::Filled => s::MarkState::Selected,
        b::MarkState::Ambiguous => s::MarkState::Ambiguous,
        b::MarkState::Unreadable => s::MarkState::Unreadable,
        b::MarkState::Blank => s::MarkState::Blank,
    }
}

fn status_tone(st: b::ExamStatus) -> s::Tone {
    match st {
        b::ExamStatus::Setup => s::Tone::Neutral,
        b::ExamStatus::Scanning => s::Tone::Info,
        b::ExamStatus::InReview => s::Tone::Warning,
        b::ExamStatus::Ready | b::ExamStatus::Released => s::Tone::Success,
    }
}

/// Converts a backend crop to a Slint image (one copy; the shell never keeps scans on disk).
/// A malformed crop (byte count not `width × height × 4`) shows as a neutral grey tile instead
/// of panicking inside Slint.
pub fn image(c: &b::CropImage) -> Image {
    let expected = (c.width as usize)
        .checked_mul(c.height as usize)
        .and_then(|n| n.checked_mul(4));
    if c.width == 0 || c.height == 0 || expected != Some(c.rgba.len()) {
        let mut grey = SharedPixelBuffer::<Rgba8Pixel>::new(1, 1);
        grey.make_mut_slice()[0] = Rgba8Pixel {
            r: 0xC9,
            g: 0xC9,
            b: 0xC9,
            a: 0xFF,
        };
        return Image::from_rgba8(grey);
    }
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &c.rgba, c.width, c.height,
    ))
}

/// The matrix selection and the selected cell's editor (title, CLO, weight, note).
fn show_selected_cell(su: &s::SetupVM, setup: &b::ExamSetup, row: usize, col: usize) {
    su.set_sel_row(row as i32);
    su.set_sel_col(col as i32);
    if let (Some(r), Some(c)) = (setup.mapping.get(row), setup.clos.get(col)) {
        let cell = r.cells.get(col);
        su.set_sel_title(ss(format!("Q{:02} × {}", r.question, c.code)));
        su.set_sel_clo(ss(&c.title));
        su.set_sel_weight(ss(fmt_weight(cell.and_then(|c| c.weight))));
        su.set_sel_note(ss(cell.map_or("", |c| c.note.as_str())));
    }
}

/// Parses a weight typed by the user: "" clears; "0.5", "0,5", "٠٫٥" and "½" are accepted.
pub fn parse_weight(text: &str) -> Result<Option<f64>, String> {
    let t: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '\u{0660}'..='\u{0669}' => char::from_u32(c as u32 - 0x0660 + '0' as u32).unwrap_or(c),
            '\u{06F0}'..='\u{06F9}' => char::from_u32(c as u32 - 0x06F0 + '0' as u32).unwrap_or(c),
            '٫' | ',' => '.',
            _ => c,
        })
        .collect();
    match t.as_str() {
        "" | "-" | "–" => Ok(None),
        "½" => Ok(Some(0.5)),
        _ => match t.parse::<f64>() {
            // "NaN", "inf" and friends parse as f64 but are not weights
            Ok(w) if w.is_finite() => Ok(Some(w)),
            _ => Err(format!(
                "\"{text}\" is not a number; type a weight such as 0.5"
            )),
        },
    }
}

fn fmt_weight(w: Option<f64>) -> String {
    match w {
        None => String::new(),
        Some(w) if (w - w.round()).abs() < 1e-9 => format!("{w:.0}"),
        Some(w) => {
            let t = format!("{w:.2}");
            t.trim_end_matches('0').to_string()
        }
    }
}

fn decision_word(d: Decision, labels: &[String]) -> String {
    match d {
        Decision::Option(i) => labels
            .get(i as usize)
            .cloned()
            .unwrap_or_else(|| ((b'A' + i) as char).to_string()),
        Decision::Blank => "Blank".into(),
        Decision::Multi => "Multi".into(),
        Decision::Unreadable => "Unreadable".into(),
        Decision::Candidate(i) => format!("candidate {}", i + 1),
        Decision::NotOnRoster => "not on roster".into(),
        Decision::Duplicate => "duplicate".into(),
        Decision::Acknowledge => "acknowledge".into(),
    }
}

/// A letter of the Arabic script: the Arabic block, its supplement and extended-A block, and
/// the presentation forms.
fn arabic_letter(c: char) -> bool {
    matches!(
        c,
        '\u{0600}'..='\u{06FF}'
            | '\u{0750}'..='\u{077F}'
            | '\u{08A0}'..='\u{08FF}'
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    ) && c.is_alphabetic()
}

/// A candidate's names as its row shows them, (Latin, Arabic). A roster whose name column holds
/// Arabic names (one headed الاسم) gives no Arabic name: a name in Arabic letters only is the
/// Arabic name, on the Arabic line in the Arabic face.
fn candidate_names(cd: &b::IdentityCandidate) -> (&str, &str) {
    let arabic = cd.name.chars().any(arabic_letter)
        && !cd
            .name
            .chars()
            .any(|c| c.is_alphabetic() && !arabic_letter(c));
    if cd.name_ar.is_empty() && arabic {
        ("", &cd.name)
    } else {
        (&cd.name, &cd.name_ar)
    }
}

/// The line of an identity suggestion for candidate `n` (from 1): the candidate, its posterior
/// and the name it goes by, if any. The line is cut at its end, so the name comes last: a long
/// one would otherwise take the posterior off it.
fn identity_detail(n: usize, cd: &b::IdentityCandidate) -> String {
    // the name a run of its own (FSI … PDI): an Arabic one keeps to its right-to-left run, and
    // the line reads in the order it is written
    let name = match candidate_names(cd) {
        ("", "") => String::new(),
        ("", name) | (name, _) => format!(" · \u{2068}{name}\u{2069}"),
    };
    format!("Candidate {n} · {:.2}{name}", cd.posterior)
}

/// A candidate's section, campus, track and seat, as the line of its row under its numbers shows
/// them.
fn candidate_meta(cd: &b::IdentityCandidate) -> String {
    join(
        &[
            &if cd.section.is_empty() {
                String::new()
            } else {
                format!("Sec {}", cd.section)
            },
            &cd.campus,
            &cd.track,
            &if cd.seat.is_empty() {
                String::new()
            } else {
                format!("seat {}", cd.seat)
            },
        ],
        " · ",
    )
}

/// What a candidate's row says after its label, which names the candidate: what its lines show,
/// in their order. The student number, the national ID when there is one, the section, campus
/// and seat, and whether each channel agrees ("Student number …, national ID …. Sec … · seat ….
/// ID grid disagrees, Name agrees").
fn candidate_description(cd: &b::IdentityCandidate) -> String {
    let mut said = format!("Student number {}", cd.student_id);
    if !cd.national_id_masked.is_empty() {
        said.push_str(&format!(", national ID {}", cd.national_id_masked));
    }
    let meta = candidate_meta(cd);
    if !meta.is_empty() {
        said.push_str(&format!(". {meta}"));
    }
    let channels: Vec<String> = cd
        .channels
        .iter()
        .map(|ch| {
            let verdict = if ch.agrees { "agrees" } else { "disagrees" };
            format!("{} {verdict}", ch.channel)
        })
        .collect();
    if !channels.is_empty() {
        said.push_str(&format!(". {}", channels.join(", ")));
    }
    said
}

/// Reason codes shown before "more reasons" (the family's first ones; OTHER always follows).
const FIRST_REASONS: usize = 4;
/// The last reason chip: shows every code on offer, or the first ones again.
const MORE_REASONS: &str = "\u{0}more";

/// Said of exports written before a later change (a decision, the key, the roster).
const OLDER_EXPORTS: &str = "these exports were written before your latest changes: Write all exports in Results updates them";

/// The New-exam card is proposed again once typing in its fields pauses this long.
pub const CARD_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(300);

/// "AMBIGUOUS_MARK" → "Ambiguous mark", "ID_CORRECTION" → "ID correction" (reason codes as words
/// on the chips).
fn reason_words(code: &str) -> String {
    let lower = id_caps(&code.replace('_', " ").to_lowercase());
    let mut chars = lower.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// "id blank" → "ID blank": the sheet's student number is its ID, in capitals, where a word of
/// its own says it ("identity" and "said" keep their letters).
fn id_caps(s: &str) -> String {
    s.split(' ')
        .map(|w| if w == "id" { "ID" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The warning that the reason chosen, in the reviewer's words, needs a note.
fn note_hint(reason: &str) -> String {
    format!("The reason \"{reason}\" needs a note: write why in the note field")
}

/// The code help (F1) of an item: what the code means and what to do, in the reviewer's words.
/// A code without help of its own is described by its catalogue title and, when the core has
/// one, its remedy: never by a pointer to a document the reviewer does not have. F2 is named
/// only for an item that keeps an `original` beside its crop. An unresolved identity names the
/// write-in boxes, the seat map and D (duplicate) in the `demo` only: a real exam reads the
/// student number alone and does not record a duplicate.
fn help_for(code: &str, title: &str, remedy: Option<&str>, original: bool, demo: bool) -> String {
    let own = match code {
        "MRK-001" => {
            "MRK-001 Low-confidence mark: the bubble's darkness falls in the hysteresis band or the engine's stages disagree. Decide what is marked from the paper, not from the key (no key is shown)."
        }
        "MRK-002" => {
            "MRK-002 Multiple marks: two or more bubbles read as filled. Choose Multi unless one mark is clearly an erasure or a stray."
        }
        "MRK-003" => {
            "MRK-003 Eraser residue: an erased mark next to a firm one (erasures cancel). The firm mark usually stands; residue alone is not an answer."
        }
        "MRK-005" => {
            "MRK-005 Tick, X or circled letter instead of a fill: in fill-only mode a tick is reviewed; record the option it clearly designates, or Unreadable."
        }
        "MRK-010" => {
            "MRK-010 Stain, smudge or crease: the decision flips under perturbation. If the mark cannot be read with confidence, choose Unreadable (rescan); never Blank."
        }
        "MRK-015" => {
            "MRK-015 Blank section or booklet: no answer was read in a whole section. Check the paper: acknowledge a booklet left blank; a faint pencil or a misread page is rescanned."
        }
        "MRK-017" => {
            "MRK-017 Validation rule failed: an answer breaks a rule of the form. Decide the answer from the paper."
        }
        "REG-003" if original => {
            "REG-003 High residual (fold, curl): the row may be displaced. Check the overlays sit on the printed bubbles before deciding; F2 shows the original."
        }
        "REG-003" => {
            "REG-003 High residual (fold, curl): the row may be displaced. Check the overlays sit on the printed bubbles before deciding."
        }
        "CAP-006" => {
            "CAP-006 Scanner streaks: dirty glass masks a column. If more than 30 % of a bubble is masked it is Unreadable; otherwise decide as usual."
        }
        "VERIFY" => {
            "Blind verify sample: an auto-accepted question drawn at random. Enter what is marked; the engine's reading is withheld so your answer is an independent label."
        }
        "IDN-003" => {
            "IDN-003 Version conflict: the sheet gives one version (bubbled or printed on it), but its answers fit another version's key much better, so Mizan never changes the version on its own. Choose the version from the paper, or accept the suggestion inferred from the answers."
        }
        "IDN-004" if demo => {
            "IDN-004 Identity unresolved: compare the grid, the write-in boxes, the name and the seat map. Keys 1–3 choose a candidate, N = not on roster, D = duplicate."
        }
        "IDN-004" => {
            "IDN-004 Identity unresolved: compare the student number read from the sheet with the candidates listed. Keys 1–3 choose a candidate, N = not on roster."
        }
        "IDN-005" => {
            "IDN-005 Two booklets resolve to one student: open both and decide whose each one is. A number bubbled wrongly can cause this: never assume misconduct."
        }
        "IDN-007" => {
            "IDN-007 Provisional student: results stay provisional until the registrar matches the record; acknowledging keeps them so."
        }
        "CAP-002" => {
            "CAP-002 Effective DPI too low: below 100 dpi the page is not graded. Rescan the sheet at 200 to 300 dpi in greyscale, or 600 dpi in black and white, and add the new scan on the Scan screen (Add scans…); Add to rescan list marks it until then."
        }
        // pages the core did not read: what was found and what to do, in the window's controls
        "CAP-001" => {
            "CAP-001 File that cannot be read: it is damaged, cut short, empty, locked with a password or in a format Mizan does not read, another program has it open, or Mizan is not allowed to open it, so this page is not graded. Close the program that has it open, or scan the sheets again, or copy or export the file again from the scanner, and add it on the Scan screen (Add scans…); Add to rescan list marks it until then."
        }
        "CAP-004" => {
            "CAP-004 Compact PDF: the scanner's compact PDF setting compresses the page in a way that can change faint marks, so this page is not graded. Scan the sheets again with compact PDF compression turned off and add the new scan on the Scan screen (Add scans…); Add to rescan list marks it until then."
        }
        "REG-001" => {
            "REG-001 Sheet not found on the page: the printed bubbles or corner marks of this exam's sheet could not be found, so the page is not graded. It may not be an answer sheet of this exam, or it was scanned skewed, folded or cut off. If it is this exam's answer sheet, rescan it flat and upright and add the new scan on the Scan screen (Add scans…); if not, choose Acknowledge to leave it out."
        }
        "REG-004" => {
            "REG-004 Sheet at the wrong size: the page is printed or scanned too large or too small (printed with fit to page, or a photocopy), so none of its marks is accepted on its own. Check that it is this exam's sheet printed at full size, then rescan it flat and straight and add the new scan on the Scan screen (Add scans…); never decide its answers from this page. A sheet of another exam is graded in that exam (New exam…)."
        }
        "IDN-001" => {
            "IDN-001 Page code unreadable: the code printed on the sheet, which names its exam and page, could not be read, so the page is not graded. If the code is smudged, torn or cut off, rescan the sheet and add the new scan on the Scan screen (Add scans…); a sheet of another exam is graded in that exam (New exam…); if it is not an answer sheet, choose Acknowledge to leave it out."
        }
        "IDN-002" => {
            "IDN-002 Sheet of another exam or version: the page is another exam's sheet, a version this exam does not have, or an older print of the form, so it is not graded. Grade it in the exam it belongs to (New exam…); if it is not an answer sheet, choose Acknowledge to leave it out."
        }
        "COL-004" => {
            "COL-004 Same sheet number, different marks: this copy carries the number of a sheet already graded but its marks differ, so it is held out. If they are sheets of two versions, do not acknowledge it, or its student has no result: grade the scans of each version as an exam of its own (New exam…). If they are copies of one sheet, check both against the paper sheet: if this one is wrong, choose Acknowledge to leave it out; if it is the right one, grade the scans again without the wrong copy's file, as a new exam (New exam…)."
        }
        "COL-005" => {
            "COL-005 Batch count mismatch: the header sheet's expected count differs from the sheets scanned. Reconcile against the absent list or rescan."
        }
        "SCO-001" => {
            "SCO-001 Probable mis-key: the key has negative discrimination while a distractor is positive. Check the key against the paper: change it in Setup to rescore (undo it there), or keep the key and acknowledge this with a note."
        }
        "SCO-002" => {
            "SCO-002 Possibly flawed item: the top group prefers a distractor. Review the item text; if the key is wrong, change it in Setup (a key cell, or Replace key…)."
        }
        "SCO-003" => {
            "SCO-003 Key inferred from the students' answers: no answer key was supplied, so the results are provisional and cannot be released while the key is inferred. Load the instructor's key in Setup › Replace key…: that resolves this item and rescores the exam."
        }
        "SCO-005" => {
            "SCO-005 Version not identified: the version bubbles are blank or unclear, or the answers fit no version's key. Choose the version from the paper, or accept the suggestion inferred from the answers."
        }
        "SYS-032" => {
            "SYS-032 A decision to confirm again: the new run reads this differently from what a reviewer decided before, the student given to this sheet has another sheet too, or the roster has changed. The decision stands until changed: confirm it, or decide again from the paper."
        }
        _ => "",
    };
    if !own.is_empty() {
        return own.to_string();
    }
    let head = if title.is_empty() {
        code.to_string()
    } else {
        format!("{code} {title}.")
    };
    match remedy.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => {
            let mut chars = r.chars();
            let first: String = chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            format!("{head} {first}{}.", chars.as_str().trim_end_matches('.'))
        }
        None => format!(
            "{head} The details beside the scan say what was found: decide from the paper sheet, or acknowledge it."
        ),
    }
}

/// The answer of one file dialog, given once. Dropped unanswered (no dialog could open), it
/// still lets the next Browse click open one.
struct PickAnswer {
    shell: Weak<Shell>,
    target: PickTarget,
}

impl PickAnswer {
    fn give(self, paths: Option<Vec<PathBuf>>) {
        if let Some(shell) = self.shell.upgrade() {
            shell.picked(self.target, paths);
        }
    }
}

impl Drop for PickAnswer {
    fn drop(&mut self) {
        if let Some(shell) = self.shell.upgrade()
            && let Ok(mut st) = shell.st.try_borrow_mut()
        {
            st.picking = false;
        }
    }
}

// ------------------------------------------------------------------------------------ state

struct State {
    exam: Option<ExamId>,
    exam_rows: Vec<ExamId>,
    exam_filter: usize,
    /// The exams search applied to the table ("" none).
    exam_search: String,
    drawer_open: bool,
    lane: Lane,
    /// Lanes as the backend lists them (the role may see only some), indexed like the chips.
    lanes: Vec<Lane>,
    /// Item handles of the queue rows and the contact sheet: the UI passes row indices, never
    /// raw `ItemId`s (a u64 does not survive Slint's i32).
    queue_ids: Vec<ItemId>,
    contact_ids: Vec<ItemId>,
    item: Option<ItemId>,
    current: Option<b::ReviewItem>,
    /// Ordered open items of the lane (for next / previous).
    order: Vec<ItemId>,
    pending: Option<Decision>,
    /// The override reason chosen for the pending decision, and the codes on offer (§13.4).
    reason: Option<String>,
    reason_codes: Vec<String>,
    /// Every reason code on offer, not only the family's first ones.
    reasons_all: bool,
    /// Identity items: a student number the reviewer typed, pending like a chosen answer.
    typed_student: Option<String>,
    /// The warning on the status line that asks the reviewer to do something first (choose an
    /// answer, a reason, a number): it goes once that is done.
    hint: Option<String>,
    collapsed: BTreeSet<String>,
    overlay: bool,
    show_all: bool,
    registered: bool,
    zoom: i32,
    help: bool,
    single_key: bool,
    sel_row: usize,
    sel_col: usize,
    search_request: i32,
    /// Key from key sheets: the version shown (index into the summary's versions) and the
    /// instructor's decisions on its rows, taken here and sent with the confirmation
    /// (form, 1-based question) → `B`, `A|C` or `*`.
    ks_version: usize,
    ks_picks: BTreeMap<(usize, u32), String>,
    /// The exam whose key summary was last shown on its own (a held exam opens Setup on its
    /// key summary once; the instructor may then go back to the matrix).
    ks_seen: Option<ExamId>,
    /// The Remark import read on the New-exam form (§3.5) and what was asked for it.
    remark_new: Option<b::RemarkImportView>,
    remark_new_request: b::RemarkRequest,
    /// The workbooks the New-exam form uses (after *Use this import*), as the import names them.
    remark_new_using: Option<String>,
    /// The Remark import read in Setup for an exam, and what was asked for it.
    remark_setup: Option<(ExamId, b::RemarkImportView)>,
    remark_setup_request: b::RemarkRequest,
    /// The import's version shown.
    remark_version: usize,
    /// The parallel run of an exam with Remark (§23.7) and what was asked for it.
    parallel: Option<(ExamId, b::ParallelRunView)>,
    parallel_request: b::RemarkRequest,
    /// What file dialogs picked, by the field they filled: the text shown in the field and the
    /// paths exactly. They are used while the field still shows that text, so a `;` in a file
    /// name stays intact; an edited field is read as typed.
    picked: BTreeMap<PickTarget, (String, Vec<PathBuf>)>,
    /// A file dialog is open: Browse clicks wait until it is closed.
    picking: bool,
    /// The dialog open was asked for by an answer on the New-exam card: once it fills its
    /// field, the question (and the button that had the keyboard) is gone.
    pick_for_ask: bool,
    /// What to do when no dialog appears has been said (once a session).
    pick_hint: bool,
    /// That the preferences could not be saved has been said (once, until a save works again).
    prefs_unsaved: bool,
    /// The completion notice shown.
    notice: Option<Notice>,
    /// The New-exam card as it was last graded, for "Edit and grade again".
    last_card: Option<SavedCard>,
    /// The window closes once the run being cancelled has stopped.
    closing: bool,
    /// The system whose words the window uses for its shortcuts and the file manager.
    platform: Platform,
}

/// The completion notice of a run: its exam, the next steps the backend offers, those this
/// window can take (its buttons, in order) and the open review items.
struct Notice {
    exam: ExamId,
    steps: Vec<b::NextStep>,
    shown: Vec<b::NextStep>,
    review_open: u32,
    /// What the run said (the exports it wrote are named as they were then).
    text: String,
}

/// The New-exam card's fields as they were graded, and the files a dialog picked for them.
#[derive(Clone)]
struct SavedCard {
    form: b::NewExam,
    picked: BTreeMap<PickTarget, (String, Vec<PathBuf>)>,
}

/// The shell controller: owns the backend handle and keeps the UI globals in sync.
pub struct Shell {
    ui: slint::Weak<AppWindow>,
    backend: Rc<RefCell<dyn Backend>>,
    st: RefCell<State>,
    timer: RefCell<Option<slint::Timer>>,
    /// File dialogs, the file manager and the preferences, from the binary ([`Shell::set_host`]).
    host: RefCell<Host>,
    /// Proposes the New-exam card again once typing in its fields pauses.
    debounce: slint::Timer,
}

impl Shell {
    /// Binds `backend` to `ui`, wires every callback and fills every screen.
    pub fn bind(ui: &AppWindow, backend: Rc<RefCell<dyn Backend>>) -> Rc<Self> {
        let exam = backend.borrow().default_exam();
        let shell = Rc::new(Self {
            ui: ui.as_weak(),
            backend,
            st: RefCell::new(State {
                exam,
                exam_rows: Vec::new(),
                exam_filter: 0,
                exam_search: String::new(),
                drawer_open: true,
                lane: Lane::Marks,
                lanes: Lane::ALL.to_vec(),
                queue_ids: Vec::new(),
                contact_ids: Vec::new(),
                item: None,
                current: None,
                order: Vec::new(),
                pending: None,
                reason: None,
                reason_codes: Vec::new(),
                reasons_all: false,
                typed_student: None,
                hint: None,
                collapsed: BTreeSet::new(),
                overlay: true,
                show_all: false,
                registered: true,
                zoom: 3,
                help: false,
                single_key: true,
                sel_row: 0,
                sel_col: 0,
                search_request: 0,
                ks_version: 0,
                ks_picks: BTreeMap::new(),
                ks_seen: None,
                remark_new: None,
                remark_new_request: b::RemarkRequest::default(),
                remark_new_using: None,
                remark_setup: None,
                remark_setup_request: b::RemarkRequest::default(),
                remark_version: 0,
                parallel: None,
                parallel_request: b::RemarkRequest::default(),
                picked: BTreeMap::new(),
                picking: false,
                pick_for_ask: false,
                pick_hint: false,
                prefs_unsaved: false,
                notice: None,
                last_card: None,
                closing: false,
                platform: Platform::current(),
            }),
            timer: RefCell::new(None),
            host: RefCell::new(Host::default()),
            debounce: slint::Timer::default(),
        });
        shell.wire(ui);
        shell.refresh_all();
        shell.refresh_platform();
        shell.set_build(&omr_app::build::current());
        let name = shell.backend.borrow().dashboard().user.name;
        ui.global::<s::App>().set_operator_name(ss(name));
        shell
    }

    /// Words the shortcuts and the file manager as `platform` does: "⌘D" and "Show in Finder"
    /// on a Mac, "Ctrl+D" and "Show in Explorer" on Windows. The window starts with the
    /// system it runs on; a test gives it another to check that system's words.
    pub fn set_platform(&self, platform: Platform) {
        self.st.borrow_mut().platform = platform;
        self.refresh_platform();
        // the decision chips of the item shown name their shortcuts
        self.push_item();
    }

    /// Says which build of Mizan the window belongs to: its line in Settings and, for a test
    /// build, the window's title and the rail's mark. The window starts with this program's
    /// build; a test gives it another.
    pub fn set_build(&self, build: &omr_app::build::Build) {
        let ui = self.ui();
        let app = ui.global::<s::App>();
        app.set_build(ss(build.line()));
        app.set_test_build(build.test);
    }

    /// Fills the `Shortcuts` global, and the file manager's name, in the words of the system
    /// the window speaks for.
    fn refresh_platform(&self) {
        use ShortcutKey::{Char, Comma, Enter, Space};
        let p = self.st.borrow().platform;
        let ui = self.ui();
        ui.global::<s::App>()
            .set_reveal_label(ss(platform::reveal_label(p)));
        let k = ui.global::<s::Shortcuts>();
        let ctrl = |key| ss(platform::shortcut(p, &[Modifier::Ctrl], key));
        k.set_ctrl(ss(platform::modifier(p, Modifier::Ctrl)));
        k.set_ctrl_1(ctrl(Char('1')));
        k.set_ctrl_4(ctrl(Char('4')));
        k.set_ctrl_6(ctrl(Char('6')));
        k.set_ctrl_comma(ctrl(Comma));
        k.set_ctrl_d(ctrl(Char('D')));
        k.set_ctrl_e(ctrl(Char('E')));
        k.set_ctrl_f(ctrl(Char('F')));
        k.set_ctrl_k(ctrl(Char('K')));
        k.set_ctrl_m(ctrl(Char('M')));
        k.set_ctrl_n(ctrl(Char('N')));
        k.set_ctrl_o(ctrl(Char('O')));
        k.set_ctrl_p(ctrl(Char('P')));
        k.set_ctrl_r(ctrl(Char('R')));
        k.set_ctrl_space(ctrl(Space));
        k.set_ctrl_u(ctrl(Char('U')));
        k.set_ctrl_z(ctrl(Char('Z')));
        k.set_shift_enter(ss(platform::shortcut(p, &[Modifier::Shift], Enter)));
        // Settings' keymap: the keys this backend takes, in the same words
        let offers = {
            let b = self.backend.borrow();
            keymap::Offers {
                folders: b.can_open_workspace(),
                demo: b.is_demo(),
                // D wherever the backend records a duplicate, as Review's D key and an identity
                // item's chips do (a real exam records none yet and refuses one)
                duplicates: b.records_duplicates(),
            }
        };
        let lines = keymap::lines(p, offers)
            .into_iter()
            .map(|l| s::KeymapLine {
                action: ss(l.action),
                keys: ss(l.keys),
                note: ss(l.note),
            })
            .collect();
        k.set_keymap(sync(k.get_keymap(), lines));
    }

    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("window alive")
    }

    fn exam(&self) -> Option<ExamId> {
        self.st.borrow().exam.clone()
    }

    /// Why the current exam has nothing to show on a screen: what the backend says of it (being
    /// graded, grading failed), else that it is not graded yet.
    fn why_closed(&self) -> String {
        self.exam()
            .and_then(|e| self.backend.borrow().closed(&e))
            .unwrap_or_else(|| "Nothing of this exam is graded yet.".to_string())
    }

    fn say(&self, text: impl AsRef<str>, t: s::Tone) {
        let ui = self.ui();
        let app = ui.global::<s::App>();
        app.set_message(ss(text));
        app.set_message_tone(t);
    }

    /// Runs `work`, a command that reads or writes files, on the window's next turn: the status
    /// line says first what started (`started`, in the info tone), and the window is busy (the
    /// buttons of such commands wait) until the command ends. Asked for while one runs, it is
    /// not run; nor is it when another exam opened meanwhile.
    fn start(self: &Rc<Self>, started: &str, work: impl FnOnce(&Self) + 'static) {
        let ui = self.ui();
        let app = ui.global::<s::App>();
        if app.get_busy() {
            return;
        }
        app.set_busy(true);
        self.say(started, s::Tone::Info);
        let exam = self.exam();
        let started = ss(started);
        let me = Rc::downgrade(self);
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            let Some(me) = me.upgrade() else { return };
            let Some(ui) = me.ui.upgrade() else { return };
            if me.exam() == exam {
                work(&me);
            }
            let app = ui.global::<s::App>();
            app.set_busy(false);
            // a command that ended without a word leaves no "…" behind
            if app.get_message() == started {
                me.say("", s::Tone::Neutral);
            }
        });
    }

    /// Hands the shell what the binary supplies from the operating system: file dialogs (the
    /// path fields then offer Browse…), the file manager, the demo in a window of its own, and
    /// the preferences with a way to save them. Without it every path field takes typed paths
    /// alone.
    ///
    /// The preferences saved last time apply now: the theme (when one was chosen), reduced
    /// motion (when switched on here), one-key review and the blank-bubble overlays. The demo
    /// saves none: often a second window beside Mizan on exams, it would save its copy of them,
    /// read as it started, over what that window has changed since (the exams folder to open
    /// next, the name in the audit trail).
    pub fn set_host(&self, mut host: Host) {
        let ui = self.ui();
        let app = ui.global::<s::App>();
        app.set_can_browse(host.pick.is_some());
        app.set_can_reveal(host.reveal.is_some());
        let demo = self.backend.borrow().is_demo();
        // the demo offers no second demo
        app.set_can_demo(host.demo.is_some() && !demo);
        if demo {
            host.save_prefs = None;
        }
        let p = &host.prefs;
        let theme = ui.global::<s::Theme>();
        if let Some(t) = &p.theme {
            theme.set_dark(t == "dark");
        }
        if p.reduce_motion {
            theme.set_reduce_motion(true);
        }
        self.st.borrow_mut().single_key = p.single_key;
        app.set_single_key(p.single_key);
        app.set_show_all_default(p.show_all_default);
        app.set_auto_export(p.auto_export);
        self.backend.borrow_mut().set_auto_export(p.auto_export);
        *self.host.borrow_mut() = host;
        // the Open exports folder step needs the file manager
        self.refresh_notice();
    }

    /// Changes the preferences with `change` and saves them (when the window can). A save that
    /// fails is said ([`Shell::prefs_not_saved`]): a change that says its own words saves after
    /// them, so that the failure is said last.
    fn save_prefs(&self, change: impl FnOnce(&mut Prefs)) {
        let (save, prefs) = {
            let mut host = self.host.borrow_mut();
            change(&mut host.prefs);
            (host.save_prefs.clone(), host.prefs.clone())
        };
        let Some(save) = save else { return };
        match save(&prefs) {
            // the next save that fails is said again
            Ok(()) => self.st.borrow_mut().prefs_unsaved = false,
            Err(why) => self.prefs_not_saved(&why),
        }
    }

    /// Says that the preferences could not be saved, and why: the settings apply until Mizan is
    /// closed. Said once, until a save works again.
    pub fn prefs_not_saved(&self, why: &str) {
        if std::mem::replace(&mut self.st.borrow_mut().prefs_unsaved, true) {
            return;
        }
        self.say(
            format!("Your settings could not be saved ({why}): they apply until you close Mizan."),
            s::Tone::Warning,
        );
    }

    /// Starts the ~2 Hz timer that lets the backend fold in background work (live batch view).
    /// Windowed mode only; headless tests and screenshots stay deterministic without it.
    pub fn start_live_updates(self: &Rc<Self>) {
        let timer = slint::Timer::default();
        let weak = Rc::downgrade(self);
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(500),
            move || {
                if let Some(shell) = weak.upgrade() {
                    if shell.ui.upgrade().is_none() {
                        return; // the window is gone; nothing to refresh
                    }
                    shell.pump();
                }
            },
        );
        *self.timer.borrow_mut() = Some(timer);
    }

    /// Lets the backend fold in background work (a grading run, an added batch) and refreshes
    /// what it changed. A reloaded project has new review item IDs, so the review selection of
    /// that exam starts again from the first item. Returns true when anything changed.
    pub fn pump(&self) -> bool {
        let changed = self.backend.borrow_mut().pump();
        let reloaded = self.backend.borrow_mut().take_reloaded();
        let done = self.backend.borrow_mut().take_completed();
        if let Some(done) = done {
            self.run_ended(done, &reloaded);
            return true;
        }
        if reloaded.is_empty() {
            if changed {
                // twice a second during a run: the screen on show only (the others are
                // refreshed when they are shown)
                self.refresh_dashboard();
                self.refresh_if_shown(s::Page::Scan);
                // flag stability (§12.2) arrives from a background job
                self.refresh_if_shown(s::Page::Results);
            }
            return changed;
        }
        self.reloaded(&reloaded);
        true
    }

    /// Projects reloaded by a run that ended (grading, scans added, a roster): their review
    /// item IDs are new, so the review selection of the current exam starts again.
    fn reloaded(&self, reloaded: &[ExamId]) {
        let current = self.exam().is_some_and(|e| reloaded.contains(&e));
        if current {
            let mut st = self.st.borrow_mut();
            st.item = None;
            st.current = None;
            st.pending = None;
            st.reason = None;
        }
        self.refresh_all();
        if current {
            self.restart_review();
        }
    }

    /// A background run ended: its projects are reloaded, and the completion notice says how
    /// it ended with the next steps. A new exam that was cancelled is no longer listed: another
    /// exam is shown in its place. The window closes now if it waited for the run to stop.
    fn run_ended(&self, done: b::JobDone, reloaded: &[ExamId]) {
        self.reloaded(reloaded);
        let gone = !self
            .backend
            .borrow()
            .dashboard()
            .exams
            .iter()
            .any(|e| e.id == done.exam);
        if gone && self.exam().as_ref() == Some(&done.exam) {
            match self.backend.borrow().default_exam() {
                Some(e) => self.select_exam(&e),
                None => {
                    Self::forget_exam(&mut self.st.borrow_mut());
                    self.st.borrow_mut().exam = None;
                    self.clear_exam_inputs();
                    self.refresh_all();
                }
            }
        }
        // "Grading N scan files into …" is no longer true once the run has ended (the notice
        // says how it ended)
        let ui = self.ui();
        let app = ui.global::<s::App>();
        let msg = app.get_message();
        if ["Grading ", "Adding ", "Applying ", "Cancelling"]
            .iter()
            .any(|p| msg.starts_with(p))
        {
            self.say("", s::Tone::Neutral);
        }
        self.st.borrow_mut().notice = Some(Notice {
            exam: done.exam.clone(),
            steps: done.steps.clone(),
            shown: Vec::new(),
            review_open: done.review_open,
            text: done.text.clone(),
        });
        app.set_notice_title(ss(&done.title));
        app.set_notice_tone(tone(done.tone));
        self.refresh_notice();
        self.refresh_notice_text();
        app.set_notice_open(true);
        self.refresh_card();
        if self.st.borrow().closing {
            self.close_now();
        } else if app.get_close_open() {
            // nothing runs any more: the question of closing is moot
            app.set_close_open(false);
        }
    }

    // -------------------------------------------------------------------------- navigation

    /// Shows `page` (and refreshes what it shows).
    pub fn navigate(&self, page: s::Page) {
        let ui = self.ui();
        ui.global::<s::App>().set_page(page);
        self.refresh_remark();
        match page {
            s::Page::Review => {
                if self.st.borrow().item.is_none() {
                    self.lane_with_items();
                    self.refresh_review();
                    let first = self.st.borrow().order.first().copied();
                    self.select_item(first);
                } else {
                    self.refresh_review();
                }
            }
            // the exams table and drawer: a change made on another screen may not have
            // refreshed them
            s::Page::Exams => self.refresh_dashboard(),
            // a name typed but never saved is not the one recorded: the field shows the name
            // decisions are recorded under
            s::Page::Settings => {
                let name = self.backend.borrow().dashboard().user.name;
                self.ui().global::<s::App>().set_operator_name(ss(name));
            }
            page => self.refresh_page(page),
        }
    }

    /// Review opens on a lane with open items: the lane shown has none while another lane has
    /// (the notice's "Review N items" counts every lane), so the first such lane is shown.
    fn lane_with_items(&self) {
        let Some(exam) = self.exam() else { return };
        let lane = self.st.borrow().lane;
        let q = self.backend.borrow().review_queue(&exam, lane);
        let open = |l: Lane| q.lanes.iter().find(|c| c.lane == l).map_or(0, |c| c.open);
        if open(lane) > 0 {
            return;
        }
        if let Some(l) = Lane::ALL.iter().copied().find(|&l| open(l) > 0) {
            self.st.borrow_mut().lane = l;
        }
    }

    /// The screen on show.
    fn shown(&self) -> s::Page {
        self.ui().global::<s::App>().get_page()
    }

    /// Fills the view-model of `page`'s screen from the backend.
    fn refresh_page(&self, page: s::Page) {
        match page {
            s::Page::Setup => self.refresh_setup(),
            s::Page::Scan => self.refresh_scan(),
            s::Page::Review => self.refresh_review(),
            s::Page::Results => self.refresh_results(),
            s::Page::Outcomes => self.refresh_outcomes(),
            s::Page::Exams | s::Page::Settings => {}
        }
    }

    /// Refreshes `page` when it is on show. A screen off show needs nothing: `navigate`
    /// refreshes the screen it shows (Exams: the dashboard), so what changed meanwhile is read
    /// then. The dashboard and the chrome are on every screen: changes refresh them directly.
    fn refresh_if_shown(&self, page: s::Page) {
        if self.shown() == page {
            self.refresh_page(page);
        }
    }

    /// Opens the first item of the current exam's queue: now when Review is on show, else when
    /// it is next shown (`navigate` opens the first item into an empty frame), so its crops are
    /// decoded only for a frame on show.
    fn restart_review(&self) {
        if self.shown() == s::Page::Review {
            let first = self.st.borrow().order.first().copied();
            self.select_item(first);
        } else {
            let mut st = self.st.borrow_mut();
            st.item = None;
            st.current = None;
            st.pending = None;
            st.reason = None;
        }
    }

    /// Makes `exam` the current exam (breadcrumbs, setup, scan, review, results, outcomes).
    /// Another exam opens with none of the last one's open bars, typed paths, notes or status
    /// line; the same exam chosen again keeps them.
    pub fn select_exam(&self, exam: &ExamId) {
        let changed = {
            let mut st = self.st.borrow_mut();
            let changed = st.exam.as_ref() != Some(exam);
            if changed {
                Self::forget_exam(&mut st);
            }
            st.exam = Some(exam.clone());
            changed
        };
        if changed {
            self.clear_exam_inputs();
            // the last exam's last action ("Results released …") is not this exam's
            self.say("", s::Tone::Neutral);
        }
        self.refresh_all();
        self.restart_review();
    }

    /// Forgets where the reviewer was in the exam shown: its open item, lane, folded groups,
    /// Setup cell and the key-sheet and import versions looked at.
    fn forget_exam(st: &mut State) {
        st.item = None;
        st.current = None;
        st.pending = None;
        st.lane = Lane::Marks;
        st.collapsed.clear();
        st.sel_row = 0;
        st.sel_col = 0;
        st.ks_version = 0;
        st.ks_picks.clear();
        st.remark_version = 0;
    }

    /// Closes the bars and empties the fields that belong to one exam, with what they said: a
    /// Blackboard column is one exam's Grade Center column, and a typed key, scans or CLO file
    /// is meant for the exam it was typed on. The Remark import fields are shared with the
    /// New-exam form's import: they are emptied only when they hold the current exam's (Setup)
    /// import.
    fn clear_exam_inputs(&self) {
        let ui = self.ui();
        let rs = ui.global::<s::ResultsVM>();
        rs.set_export_open(false);
        rs.set_release_open(false);
        rs.set_action_result(SharedString::new());
        rs.set_blackboard_column(SharedString::new());
        Self::select_item_row(&rs, SharedString::new());
        let su = ui.global::<s::SetupVM>();
        su.set_ks_open(false);
        su.set_key_open(false);
        su.set_key_path(SharedString::new());
        su.set_key_error(SharedString::new());
        su.set_ks_bar_open(false);
        su.set_ks_path(SharedString::new());
        su.set_ks_error(SharedString::new());
        su.set_clo_path(SharedString::new());
        su.set_clo_error(SharedString::new());
        su.set_roster_open(false);
        su.set_roster_path(SharedString::new());
        su.set_roster_error(SharedString::new());
        // a mapping cell's refusal is the last exam's
        su.set_error(SharedString::new());
        let sc = ui.global::<s::ScanVM>();
        sc.set_add_open(false);
        sc.set_add_path(SharedString::new());
        sc.set_add_error(SharedString::new());
        sc.set_cancel_confirm(false);
        let rm = ui.global::<s::RemarkVM>();
        rm.set_setup_open(false);
        rm.set_setup_bar(false);
        rm.set_cmp_open(false);
        rm.set_cmp_bar(false);
        rm.set_cmp_path(SharedString::new());
        rm.set_cmp_error(SharedString::new());
        rm.set_save_path(SharedString::new());
        if rm.get_context() == 2 {
            rm.set_path(SharedString::new());
            rm.set_points_path(SharedString::new());
            rm.set_read_error(SharedString::new());
        }
        let rv = ui.global::<s::ReviewVM>();
        rv.set_note(SharedString::new());
        rv.set_student_entry(SharedString::new());
    }

    /// Refreshes what every screen shares (the dashboard and the chrome, the Remark context) and
    /// the screen on show. A first look at an exam is costly on some screens (Scan decodes the
    /// page thumbnails, Outcomes computes the attainment), and nobody waits for a screen that is
    /// not shown: `navigate` refreshes each one when it is shown.
    pub fn refresh_all(&self) {
        self.refresh_dashboard();
        self.refresh_page(self.shown());
        self.refresh_remark();
    }

    /// Refreshes every screen, shown or not: for headless renders and tests that read the
    /// view-model of a screen off show.
    pub fn refresh_all_pages(&self) {
        self.refresh_dashboard();
        self.refresh_setup();
        self.refresh_scan();
        self.refresh_review();
        self.refresh_results();
        self.refresh_outcomes();
        self.refresh_remark();
    }

    // -------------------------------------------------------------------------- wiring

    fn wire(self: &Rc<Self>, ui: &AppWindow) {
        let app = ui.global::<s::App>();
        let me = self.clone();
        app.on_navigate(move |p| me.navigate(p));
        let me = self.clone();
        app.on_key(move |t, ctrl, shift, alt, meta, repeat| {
            me.global_key(&t, ctrl, shift, alt, meta, repeat)
        });
        let me = self.clone();
        app.on_request(move |what| me.request(&what));
        let me = self.clone();
        app.on_browse(move |target| me.browse(&target));
        let me = self.clone();
        app.on_reveal(move |what| me.reveal(&what));
        let me = self.clone();
        app.on_open_workspace(move || me.browse(PickTarget::Workspace.name()));
        let me = self.clone();
        app.on_open_demo(move || me.open_demo());
        let me = self.clone();
        app.on_refresh(move || me.refresh_folder());
        let me = self.clone();
        app.on_set_operator(move |name| me.set_operator(&name));
        let me = self.clone();
        app.on_set_auto_export(move |v| {
            me.backend.borrow_mut().set_auto_export(v);
            me.ui().global::<s::App>().set_auto_export(v);
            me.save_prefs(|p| p.auto_export = v);
        });
        let me = self.clone();
        app.on_notice_action(move |i| me.notice_action(i));
        let me = self.clone();
        app.on_close_action(move |i| me.close_action(i));
        // closing while a run is in progress asks first
        let weak = Rc::downgrade(self);
        ui.window()
            .on_close_requested(move || match weak.upgrade() {
                Some(me) if !me.close_requested() => slint::CloseRequestResponse::KeepWindowShown,
                _ => slint::CloseRequestResponse::HideWindow,
            });
        // the settings apply at once and are saved for the next start
        let me = self.clone();
        app.on_set_single_key(move |v| {
            me.st.borrow_mut().single_key = v;
            me.ui().global::<s::App>().set_single_key(v);
            me.save_prefs(|p| p.single_key = v);
        });
        let me = self.clone();
        app.on_set_show_all_default(move |v| {
            me.ui().global::<s::App>().set_show_all_default(v);
            me.save_prefs(|p| p.show_all_default = v);
        });
        let me = self.clone();
        app.on_set_dark(move |v| {
            me.ui().global::<s::Theme>().set_dark(v);
            me.save_prefs(|p| p.theme = Some(if v { "dark" } else { "light" }.into()));
        });
        let me = self.clone();
        app.on_set_reduce_motion(move |v| {
            me.ui().global::<s::Theme>().set_reduce_motion(v);
            me.save_prefs(|p| p.reduce_motion = v);
        });

        // exams
        let ex = ui.global::<s::ExamsVM>();
        let me = self.clone();
        ex.on_select(move |id| {
            // by ID: the exam pressed, wherever a refresh has moved it since
            let id = me
                .st
                .borrow()
                .exam_rows
                .iter()
                .find(|e| e.0 == id.as_str())
                .cloned();
            if let Some(id) = id {
                me.st.borrow_mut().drawer_open = true;
                me.select_exam(&id);
            }
        });
        let me = self.clone();
        ex.on_move(move |d| me.move_exam(d));
        let me = self.clone();
        ex.on_set_filter(move |i| {
            me.st.borrow_mut().exam_filter = i.max(0) as usize;
            me.refresh_dashboard();
        });
        let me = self.clone();
        ex.on_open(move |p| me.navigate(p));
        let me = self.clone();
        ex.on_confirm_key(move || me.open_code("SCO-003"));
        let me = self.clone();
        ex.on_search(move |t| {
            me.st.borrow_mut().exam_search = t.trim().to_string();
            me.refresh_dashboard();
        });
        let me = self.clone();
        ex.on_close_drawer(move || {
            me.st.borrow_mut().drawer_open = false;
            me.refresh_dashboard();
        });
        let me = self.clone();
        ex.on_create_exam(move || me.create_exam());
        let me = self.clone();
        ex.on_form_changed(move |_| me.form_changed());
        let me = self.clone();
        ex.on_choose(move |ask, choice| {
            me.choose_on_card(ask.max(0) as usize, choice.max(0) as usize)
        });
        let me = self.clone();
        ex.on_stop_survey(move || me.stop_survey());

        // setup
        let su = ui.global::<s::SetupVM>();
        let me = self.clone();
        su.on_cycle_key(move |row, v| me.cycle_key(row as usize, v as usize));
        let me = self.clone();
        su.on_replace_key(move |path| {
            me.start("Replacing the key and scoring again…", move |me| {
                me.replace_key(&path);
            });
        });
        let me = self.clone();
        su.on_ks_read(move |path| {
            me.start("Reading the key sheets…", move |me| {
                me.read_key_sheets(&path)
            });
        });
        let me = self.clone();
        su.on_ks_select_version(move |i| {
            me.st.borrow_mut().ks_version = i.max(0) as usize;
            me.refresh_keysheets();
        });
        let me = self.clone();
        su.on_ks_choose(move |row, opt| me.key_sheet_choose(row, opt));
        let me = self.clone();
        su.on_ks_confirm(move |all| {
            me.start("Confirming the key…", move |me| {
                me.confirm_key_sheets(all)
            });
        });
        let me = self.clone();
        su.on_ks_discard(move || me.discard_key_sheets());
        let me = self.clone();
        su.on_set_key(move |row, v, t| {
            // a key that types nothing (Shift, an arrow, Escape) is no key entry
            if !t.is_empty() && !keymap::typed_entry(&t) {
                return false;
            }
            me.set_key(row as usize, v as usize, &t);
            true
        });
        let me = self.clone();
        su.on_set_weight(move |row, c, t| me.set_weight(row as usize, c as usize, &t));
        let me = self.clone();
        su.on_set_note(move |row, c, t| me.set_note(row as usize, c as usize, &t));
        let me = self.clone();
        su.on_approve_mappings(move || me.approve_mappings());
        let me = self.clone();
        su.on_replace_clos(move |path| me.replace_clos(&path));
        let me = self.clone();
        su.on_set_roster(move |path| me.set_roster(&path));
        let me = self.clone();
        su.on_select_cell(move |row, c| me.select_cell(row.max(0) as usize, c.max(0) as usize));

        // scan
        let sc = ui.global::<s::ScanVM>();
        let me = self.clone();
        sc.on_open_review(move || me.navigate(s::Page::Review));
        let me = self.clone();
        sc.on_open_code(move |code| me.open_code(&code));
        let me = self.clone();
        sc.on_open_sheet(move |serial, code, item| {
            if code.starts_with("KEY") {
                // the instructor's key sheet: its key summary in Setup
                me.ui().global::<s::SetupVM>().set_ks_open(true);
                me.navigate(s::Page::Setup);
                return;
            }
            // the sheet's own item, never the first of its code (another student's)
            if u64::try_from(item).is_ok_and(|i| me.open_item(ItemId(i))) {
                return;
            }
            if code.is_empty() {
                // read automatically (or not read yet): no item of this sheet waits
                me.say(
                    format!("Sheet {serial}: nothing to review, no open item on this sheet"),
                    s::Tone::Info,
                );
            } else {
                me.open_code(&code);
            }
        });
        let me = self.clone();
        sc.on_toggle_pause(move || me.toggle_pause());
        let me = self.clone();
        sc.on_add_scans(move |text| me.add_scans(&text));
        let me = self.clone();
        sc.on_cancel_job(move || me.cancel_job());

        // review
        let rv = ui.global::<s::ReviewVM>();
        let me = self.clone();
        rv.on_select_lane(move |i| {
            let lane = usize::try_from(i)
                .ok()
                .and_then(|i| me.st.borrow().lanes.get(i).copied());
            if let Some(lane) = lane {
                me.select_lane(lane);
            }
        });
        let me = self.clone();
        rv.on_select_item(move |row| {
            let id = usize::try_from(row)
                .ok()
                .and_then(|r| me.st.borrow().queue_ids.get(r).copied());
            if id.is_some() {
                me.select_item(id);
            }
        });
        let me = self.clone();
        rv.on_select_contact(move |n| {
            let id = usize::try_from(n)
                .ok()
                .and_then(|n| me.st.borrow().contact_ids.get(n).copied());
            if id.is_some() {
                me.select_item(id);
            }
        });
        let me = self.clone();
        rv.on_toggle_group(move |code| {
            {
                let mut st = me.st.borrow_mut();
                let code = code.to_string();
                if !st.collapsed.remove(&code) {
                    st.collapsed.insert(code);
                }
            }
            // the header stays under the pointer: the queue does not go back to the item
            me.ui().global::<s::ReviewVM>().set_hold_scroll(true);
            me.refresh_review();
        });
        let me = self.clone();
        rv.on_choose_option(move |i| me.choose(Decision::Option(i as u8)));
        let me = self.clone();
        rv.on_choose_special(move |i| {
            let kind = me.st.borrow().current.as_ref().map(|c| c.kind);
            let d = match (kind, i) {
                (Some(ReviewKind::Identity), 0) => Decision::NotOnRoster,
                (Some(ReviewKind::Identity), _) => Decision::Duplicate,
                (_, 0) => Decision::Blank,
                (_, 1) => Decision::Multi,
                _ => Decision::Unreadable,
            };
            me.choose(d);
        });
        let me = self.clone();
        rv.on_choose_candidate(move |i| me.choose(Decision::Candidate(i as u8)));
        let me = self.clone();
        rv.on_choose_reason(move |i| me.choose_reason(i));
        let me = self.clone();
        rv.on_accept(move || me.accept());
        let me = self.clone();
        rv.on_note_edited(move || me.note_edited());
        let me = self.clone();
        rv.on_apply_group(move || me.apply_group());
        let me = self.clone();
        rv.on_defer(move || me.act(ReviewAction::Defer));
        let me = self.clone();
        rv.on_escalate(move || me.act(ReviewAction::Escalate));
        let me = self.clone();
        rv.on_rescan(move || me.act(ReviewAction::AddToRescan));
        let me = self.clone();
        rv.on_undo(move || me.undo());
        let me = self.clone();
        rv.on_toggle_overlay(move || me.toggle(|st| st.overlay = !st.overlay));
        let me = self.clone();
        rv.on_toggle_show_all(move || me.toggle(|st| st.show_all = !st.show_all));
        let me = self.clone();
        rv.on_toggle_registered(move || me.toggle(|st| st.registered = !st.registered));
        let me = self.clone();
        rv.on_zoom_by(move |d| me.toggle(|st| st.zoom = (st.zoom + d).clamp(2, 4)));
        let me = self.clone();
        rv.on_toggle_help(move || me.toggle(|st| st.help = !st.help));
        let me = self.clone();
        rv.on_use_student(move |t| me.use_student(&t));
        let me = self.clone();
        rv.on_search(move |t| {
            // a typed number decides an identity item; anything else says what the field takes
            let is_number = omr_app::digits_only(&t).is_some();
            let identity = me
                .st
                .borrow()
                .current
                .as_ref()
                .is_some_and(|c| c.kind == ReviewKind::Identity);
            let code = me
                .st
                .borrow()
                .current
                .as_ref()
                .map(|c| c.code.clone())
                .unwrap_or_default();
            if is_number && identity {
                me.use_student(&t);
            } else if is_number {
                me.say(
                    if code.is_empty() {
                        "A student number decides an identity item; none is open".to_string()
                    } else {
                        format!("A student number decides an identity item; this one is {code}")
                    },
                    s::Tone::Info,
                );
            } else {
                me.say(
                    "The roster is searched by student number: type the number on an identity \
                     item, or choose a candidate (1–3) or N (not on roster)",
                    s::Tone::Info,
                );
            }
        });
        let me = self.clone();
        rv.on_key(move |t, ctrl, shift, alt, meta, repeat| {
            me.review_key(&t, ctrl, shift, alt, meta, repeat)
        });

        // results
        let rs = ui.global::<s::ResultsVM>();
        let weak = ui.as_weak();
        rs.on_select_item(move |q| {
            // by question: the row pressed, wherever a refresh (flag stability) moves it
            if let Some(ui) = weak.upgrade() {
                Self::select_item_row(&ui.global::<s::ResultsVM>(), q);
            }
        });
        let weak = ui.as_weak();
        rs.on_move_selection(move |delta| {
            if let Some(ui) = weak.upgrade() {
                let rs = ui.global::<s::ResultsVM>();
                let items = rs.get_items();
                let last = items.row_count() as i32 - 1;
                if last < 0 {
                    return;
                }
                // none selected: ↓ takes the first row, ↑ the last
                let at = match rs.get_selected_index() {
                    -1 if delta >= 0 => 0,
                    -1 => last,
                    i => (i + delta).clamp(0, last),
                };
                if let Some(row) = items.row_data(at as usize) {
                    Self::select_item_row(&rs, row.q);
                }
            }
        });
        let me = self.clone();
        rs.on_release(move || me.start("Releasing the results…", |me| me.release()));
        rs.set_release_note(ss(
            "Release is the instructor's deliberate act: the score run and key version \
             are frozen in the audit log and the exports are written, the Blackboard upload with \
             them. A later change (a review decision, a key change, added scans) supersedes the \
             release; release again then.",
        ));
        let me = self.clone();
        rs.on_what_if(move || me.what_if());
        let me = self.clone();
        rs.on_check_action(move |i| me.check_action(i));
        let me = self.clone();
        rs.on_export_all(move || me.start("Writing the exports…", |me| me.export()));
        let me = self.clone();
        rs.on_export_blackboard(move |column| me.export_blackboard(&column));

        // outcomes
        let me = self.clone();
        ui.global::<s::OutcomesVM>()
            .on_export_tp154(move || me.start("Writing the exports…", |me| me.export()));

        // Remark migration (§3.5) and the parallel run (§23.7)
        let rm = ui.global::<s::RemarkVM>();
        // the report's files are owner-only where the core can make them so (Unix,
        // `omr_app::keys::write_private`); elsewhere they take the folder's permissions
        rm.set_owner_only_files(cfg!(unix));
        let me = self.clone();
        rm.on_read(move |books, points| {
            me.start("Reading Remark's workbooks…", move |me| {
                me.read_remark(&books, &points);
            });
        });
        let me = self.clone();
        rm.on_use_suggested(move || {
            me.start("Reading Remark's workbooks…", |me| {
                me.reread_remark(b::RemarkPoints::Suggested);
            });
        });
        let me = self.clone();
        rm.on_select_version(move |i| {
            me.st.borrow_mut().remark_version = i.max(0) as usize;
            me.refresh_remark();
        });
        let me = self.clone();
        rm.on_apply(move || me.apply_remark());
        let me = self.clone();
        rm.on_discard(move || me.discard_remark());
        let me = self.clone();
        rm.on_clear_new(move || {
            me.st.borrow_mut().remark_new_using = None;
            me.say(
                "The New-exam card no longer uses the Remark import: give a key file or key \
                 sheets",
                s::Tone::Info,
            );
            me.refresh_remark();
            me.card_inputs_changed();
        });
        let me = self.clone();
        rm.on_compare(move |books| {
            me.start("Comparing with Remark's workbooks…", move |me| {
                me.compare_remark(compare_request(
                    me.paths_in(PickTarget::CompareBooks, &books),
                ));
            });
        });
        let me = self.clone();
        rm.on_cmp_use_suggested(move || {
            me.start("Comparing with Remark's workbooks…", |me| {
                let mut req = me.st.borrow().parallel_request.clone();
                req.points = b::RemarkPoints::Suggested;
                me.compare_remark(req);
            });
        });
        let me = self.clone();
        rm.on_cmp_use_exam_points(move || {
            me.start("Comparing with Remark's workbooks…", |me| {
                let mut req = me.st.borrow().parallel_request.clone();
                req.points = b::RemarkPoints::Exam;
                me.compare_remark(req);
            });
        });
        let me = self.clone();
        rm.on_save(move |dir| me.save_parallel_run(&dir));
        let me = self.clone();
        rm.on_queue(move || me.queue_parallel_differences());
    }

    fn toggle(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.st.borrow_mut());
        self.push_item();
    }

    /// A command the window offers but this backend does not model. Only the demo has such
    /// controls (a real session hides them): it says that they are not in the desktop app yet,
    /// or how to leave the demo for real exams. A real session hears why New exam cannot start.
    fn request(&self, what: &str) {
        if what == "New exam" && self.backend.borrow().can_create_exam() {
            // the last run's notice is done with: it would cover the card's Grade exam
            self.dismiss_notice();
            self.ui().global::<s::ExamsVM>().set_new_open(true);
            self.propose_card();
            return;
        }
        if !self.backend.borrow().is_demo() {
            let why = match what {
                "New exam" => self
                    .backend
                    .borrow()
                    .create_exam_blocker()
                    .unwrap_or_else(|| {
                        "New exam: not available now; exams are graded one at a time, into an \
                         exams folder"
                            .to_string()
                    }),
                "Stop the batch" => "Stop the batch: a running batch grades to the end".to_string(),
                w => format!("{w}: not available in this session"),
            };
            self.say(why, s::Tone::Info);
            return;
        }
        let why = match what {
            "New exam" => "New exam: this window shows invented demo data. Close it and start \
                           Mizan again: it opens your exams folder (~/OMR Exams), where New exam \
                           grades your scans"
                .to_string(),
            "Stop the batch" => "Stop the batch: a running batch grades to the end".to_string(),
            "Queue filter" => {
                "Queue filter: not in the desktop app yet; in your exams the lane chips filter the \
                 queue"
                    .to_string()
            }
            w => format!("{w}: not in the desktop app yet"),
        };
        self.say(why, s::Tone::Info);
    }

    /// Grades the new exam exactly as the card shows it; the new exam opens on the Scan screen,
    /// which follows the run. A change still waiting to be shown on the card is shown first,
    /// and nothing is graded until the instructor sees it.
    fn create_exam(&self) {
        if self.debounce.running() {
            self.propose_card();
            self.say(
                "The card now shows your last change: check it, then Grade exam",
                s::Tone::Info,
            );
            return;
        }
        let form = self.new_exam_form();
        let r = self.backend.borrow_mut().create_exam(&form);
        match r {
            Ok((exam, what)) => {
                // an earlier run's notice is done with: its Edit and grade again would fill the
                // card of this run
                self.dismiss_notice();
                // kept for Edit and grade again (a run that fails or is cancelled)
                let picked = self
                    .st
                    .borrow()
                    .picked
                    .iter()
                    .filter(|(t, _)| t.card_field().is_some())
                    .map(|(t, p)| (*t, p.clone()))
                    .collect();
                self.st.borrow_mut().last_card = Some(SavedCard { form, picked });
                let ui = self.ui();
                let ex = ui.global::<s::ExamsVM>();
                ex.set_new_open(false);
                // a fresh card next time (the sheet is kept: the same sheet is usual)
                for set in [
                    s::ExamsVM::set_new_title,
                    s::ExamsVM::set_new_course,
                    s::ExamsVM::set_new_scans,
                    s::ExamsVM::set_new_questions,
                    s::ExamsVM::set_new_options,
                    s::ExamsVM::set_new_forms,
                    s::ExamsVM::set_new_key,
                    s::ExamsVM::set_new_roster,
                    s::ExamsVM::set_new_clo,
                    s::ExamsVM::set_new_key_sheets,
                    s::ExamsVM::set_new_term,
                    s::ExamsVM::set_new_id_scheme,
                    s::ExamsVM::set_new_cancel_mode,
                    s::ExamsVM::set_new_multi_review,
                    s::ExamsVM::set_new_out,
                ] {
                    set(&ex, SharedString::new());
                }
                ex.set_new_high_stakes(false);
                ex.set_new_advanced(false);
                ex.set_new_notes_open(false);
                {
                    // the import is used up: the new exam carries its key and objectives
                    let mut st = self.st.borrow_mut();
                    st.remark_new = None;
                    st.remark_new_using = None;
                    st.picked.retain(|t, _| t.card_field().is_none());
                }
                self.refresh_card();
                self.select_exam(&exam);
                self.navigate(s::Page::Scan);
                self.say(what, s::Tone::Info);
            }
            Err(e) => {
                self.refresh_card();
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    // ------------------------------------------------------------------ the New-exam card

    /// The New-exam form as it stands: the text of every field, and the files a dialog picked
    /// for the fields that still show them (exactly).
    fn new_exam_form(&self) -> b::NewExam {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        let picked = [
            ("scans", PickTarget::NewScans, ex.get_new_scans()),
            ("sheet", PickTarget::NewSpec, ex.get_new_sheet()),
            ("key", PickTarget::NewKey, ex.get_new_key()),
            (
                "key_sheets",
                PickTarget::NewKeySheets,
                ex.get_new_key_sheets(),
            ),
            ("roster", PickTarget::NewRoster, ex.get_new_roster()),
            ("clo", PickTarget::NewClo, ex.get_new_clo()),
            ("out", PickTarget::NewOut, ex.get_new_out()),
        ]
        .into_iter()
        .filter_map(|(k, field, text)| Some((k.to_string(), self.picked_paths(field, &text)?)))
        .collect();
        b::NewExam {
            title: ex.get_new_title().to_string(),
            course: ex.get_new_course().to_string(),
            scans: ex.get_new_scans().to_string(),
            sheet: ex.get_new_sheet().to_string(),
            questions: ex.get_new_questions().to_string(),
            options: ex.get_new_options().to_string(),
            forms: ex.get_new_forms().to_string(),
            term: ex.get_new_term().to_string(),
            id_scheme: ex.get_new_id_scheme().to_string(),
            cancel_mode: ex.get_new_cancel_mode().to_string(),
            multi_review: ex.get_new_multi_review().to_string(),
            high_stakes: ex.get_new_high_stakes(),
            out: ex.get_new_out().to_string(),
            key: ex.get_new_key().to_string(),
            roster: ex.get_new_roster().to_string(),
            clo: ex.get_new_clo().to_string(),
            key_sheets: ex.get_new_key_sheets().to_string(),
            remark: self
                .st
                .borrow()
                .remark_new_using
                .clone()
                .unwrap_or_default(),
            picked,
        }
    }

    /// A field of the card was edited: the card is proposed again once typing pauses, not on
    /// every key.
    fn form_changed(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.debounce
            .start(slint::TimerMode::SingleShot, CARD_DEBOUNCE, move || {
                if let Some(me) = me.upgrade() {
                    me.propose_card();
                }
            });
    }

    /// Proposes the card for the form as it stands, and shows it (a survey starts in the
    /// background when the scans changed).
    fn propose_card(&self) {
        self.debounce.stop();
        let form = self.new_exam_form();
        let card = self.backend.borrow_mut().propose_new_exam(&form);
        self.show_card(&card);
    }

    /// The card's files changed outside its fields (the Remark import): proposed again when
    /// the card is open.
    fn card_inputs_changed(&self) {
        if self.ui().global::<s::ExamsVM>().get_new_open() {
            self.propose_card();
        }
    }

    /// Shows the card the backend holds (the survey's progress and its end, a run that ended).
    fn refresh_card(&self) {
        let card = self.backend.borrow().new_exam_card();
        self.show_card(&card);
    }

    fn show_card(&self, card: &b::NewExamCard) {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        // each value in plain words; read out with the marker shown beside it
        let values: Vec<s::CardValue> = card
            .values
            .iter()
            .map(|v| s::CardValue {
                field: ss(v.field.name()),
                label: ss(&v.label),
                value: ss(&v.plain),
                source: ss(&v.source),
                detail: ss(&v.detail),
                state: match v.state {
                    b::CardState::Ok => 0,
                    b::CardState::Note => 1,
                    b::CardState::Ask => 2,
                },
                a11y: ss(format!(
                    "{}: {} — {}{}{}",
                    v.label,
                    if v.plain.is_empty() { "none" } else { &v.plain },
                    v.source,
                    if v.detail.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", v.detail)
                    },
                    match v.state {
                        b::CardState::Ok => "",
                        b::CardState::Note => ", note",
                        b::CardState::Ask => ", question",
                    }
                )),
            })
            .collect();
        ex.set_card_values(sync(ex.get_card_values(), values));
        let issue = |i: &b::CardIssue| s::CardIssue {
            field: ss(i.field.name()),
            label: ss(&i.label),
            text: ss(&i.text),
            choices: model(i.choices.iter().map(ss).collect()),
        };
        let keep = |o: &s::CardIssue, n: &mut s::CardIssue| adopt(&o.choices, &mut n.choices);
        ex.set_card_asks(sync_with(
            ex.get_card_asks(),
            card.asks.iter().map(issue).collect(),
            keep,
        ));
        ex.set_card_notes(sync_with(
            ex.get_card_notes(),
            card.notes.iter().map(issue).collect(),
            keep,
        ));
        let (state, text, share) = match &card.survey {
            b::SurveyState::None => (0, String::new(), 0.0),
            b::SurveyState::Running { done, total } if *total > 0 => (
                1,
                format!("Checking the scans: {done} of {total} pages read"),
                *done as f32 / *total as f32,
            ),
            b::SurveyState::Running { .. } => (1, "Checking the scans…".to_string(), 0.0),
            b::SurveyState::Done { pages, took } => (
                2,
                format!(
                    "Checked {} {} in {:.1} s: the card is made from them",
                    pages,
                    if *pages == 1 { "page" } else { "pages" },
                    took.as_secs_f64()
                ),
                1.0,
            ),
            b::SurveyState::Failed(_) => (3, String::new(), 0.0),
        };
        ex.set_survey_state(state);
        ex.set_survey_text(ss(text));
        ex.set_survey_share(share);
        ex.set_new_block(ss(card.blocker.clone().unwrap_or_default()));
        ex.set_cancel_locked(card.cancel_locked);
        let multi = card.value(b::CardField::MultiReview);
        ex.set_review_value(ss(multi.map(|v| v.value.as_str()).unwrap_or_default()));
        let choices: Vec<s::ValueChoice> = card
            .review_choices
            .iter()
            .map(|(value, label)| s::ValueChoice {
                value: ss(value),
                label: ss(label),
            })
            .collect();
        ex.set_review_choices(sync(ex.get_review_choices(), choices));
        // what each field proposes (a value to type as typed; a fixed one or one chosen in
        // plain words, with its evidence), and a question open on what was given in it
        let hint = |f: b::CardField, given: &str| {
            let proposed = card
                .value(f)
                .filter(|v| !v.value.is_empty())
                .map(|v| match f {
                    b::CardField::HighStakes | b::CardField::MultiReview => {
                        format!("{} · {} — {}", v.plain, v.source, v.detail)
                    }
                    b::CardField::CancelMode if card.cancel_locked => {
                        format!("{} · {}", v.plain, v.source)
                    }
                    _ => format!("{} · {}", v.value, v.source),
                })
                .unwrap_or_default();
            let error = if given.trim().is_empty() {
                String::new()
            } else {
                card.asks
                    .iter()
                    .filter(|a| a.field == f)
                    .map(|a| a.text.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            s::FieldHint {
                proposed: ss(proposed),
                error: ss(error),
            }
        };
        let high = if ex.get_new_high_stakes() { "on" } else { "" };
        ex.set_h_scans(hint(b::CardField::Scans, &ex.get_new_scans()));
        ex.set_h_key(hint(b::CardField::Key, &ex.get_new_key()));
        ex.set_h_key_sheets(hint(b::CardField::KeySheets, &ex.get_new_key_sheets()));
        ex.set_h_roster(hint(b::CardField::Roster, &ex.get_new_roster()));
        ex.set_h_clo(hint(b::CardField::Clo, &ex.get_new_clo()));
        ex.set_h_title(hint(b::CardField::Title, &ex.get_new_title()));
        ex.set_h_course(hint(b::CardField::Course, &ex.get_new_course()));
        ex.set_h_questions(hint(b::CardField::Questions, &ex.get_new_questions()));
        ex.set_h_forms(hint(b::CardField::Versions, &ex.get_new_forms()));
        ex.set_h_options(hint(b::CardField::Options, &ex.get_new_options()));
        ex.set_h_sheet(hint(b::CardField::Sheet, &ex.get_new_sheet()));
        ex.set_h_term(hint(b::CardField::Term, &ex.get_new_term()));
        ex.set_h_id_scheme(hint(b::CardField::IdScheme, &ex.get_new_id_scheme()));
        ex.set_h_cancel_mode(hint(b::CardField::CancelMode, &ex.get_new_cancel_mode()));
        ex.set_h_multi_review(hint(b::CardField::MultiReview, &ex.get_new_multi_review()));
        ex.set_h_high_stakes(hint(b::CardField::HighStakes, high));
        ex.set_h_out(hint(b::CardField::Folder, &ex.get_new_out()));
    }

    /// The answer `choice` to question `ask` of the card: recorded and the card proposed
    /// again, or the file dialog, the field to type in or the field emptied that it asks for.
    fn choose_on_card(self: &Rc<Self>, ask: usize, choice: usize) {
        let r = self.backend.borrow_mut().choose_on_card(ask, choice);
        match r {
            Ok(b::CardAction::Done) => {
                self.propose_card();
                self.keys_after_answer(ask);
            }
            Ok(b::CardAction::Pick(f)) => self.pick_for(f),
            Ok(b::CardAction::Clear(f)) => {
                self.clear_field(f);
                self.propose_card();
                self.keys_after_answer(ask);
            }
            Ok(b::CardAction::Type(f)) => self.focus_field(f),
            Err(e) => {
                self.refresh_card();
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Question `ask` was answered: when it went, the button that had the keyboard went with it,
    /// so Grade exam takes the keyboard (the scans while Grade cannot start) and Escape, Tab and
    /// the shortcuts keep working.
    fn keys_after_answer(&self, ask: usize) {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        if ex.get_card_asks().row_count() <= ask {
            ex.set_new_focus(ss("grade"));
            ex.set_new_focus_gen(ex.get_new_focus_gen() + 1);
        }
    }

    /// Opens what chooses a file for `f`: its file dialog (the field when the window has none),
    /// or the Remark import.
    fn pick_for(self: &Rc<Self>, f: b::CardField) {
        let ui = self.ui();
        if f == b::CardField::Remark {
            ui.global::<s::RemarkVM>().set_new_panel(true);
            return;
        }
        let target = PickTarget::ALL
            .into_iter()
            .find(|t| t.card_field() == Some(f) && t.kind() != PickKind::Folder)
            .or_else(|| {
                PickTarget::ALL
                    .into_iter()
                    .find(|t| t.card_field() == Some(f))
            });
        if f.advanced() {
            ui.global::<s::ExamsVM>().set_new_advanced(true);
        }
        match target {
            Some(t) if self.host.borrow().pick.is_some() => {
                self.st.borrow_mut().pick_for_ask = true;
                self.browse(t.name());
            }
            _ => self.focus_field(f),
        }
    }

    /// Puts the keyboard in the card's field `f` (Advanced options open when it is there).
    fn focus_field(&self, f: b::CardField) {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        if f.advanced() {
            ex.set_new_advanced(true);
        }
        ex.set_new_focus(ss(f.name()));
        ex.set_new_focus_gen(ex.get_new_focus_gen() + 1);
    }

    /// Empties the card's field `f` (the Remark import: the card stops using it).
    fn clear_field(&self, f: b::CardField) {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        let none = SharedString::new();
        match f {
            b::CardField::Scans => ex.set_new_scans(none),
            b::CardField::Sheet => ex.set_new_sheet(ss("iau-ccsit-v1")),
            b::CardField::Key => ex.set_new_key(none),
            b::CardField::KeySheets => ex.set_new_key_sheets(none),
            b::CardField::Remark => {
                self.st.borrow_mut().remark_new_using = None;
                self.refresh_remark();
            }
            b::CardField::Versions => ex.set_new_forms(none),
            b::CardField::Questions => ex.set_new_questions(none),
            b::CardField::Options => ex.set_new_options(none),
            b::CardField::CancelMode => ex.set_new_cancel_mode(none),
            b::CardField::IdScheme => ex.set_new_id_scheme(none),
            b::CardField::Roster => ex.set_new_roster(none),
            b::CardField::Clo => ex.set_new_clo(none),
            b::CardField::Title => ex.set_new_title(none),
            b::CardField::Course => ex.set_new_course(none),
            b::CardField::Term => ex.set_new_term(none),
            b::CardField::MultiReview => ex.set_new_multi_review(none),
            b::CardField::HighStakes => ex.set_new_high_stakes(false),
            b::CardField::Folder => ex.set_new_out(none),
        }
        self.st
            .borrow_mut()
            .picked
            .retain(|t, _| t.card_field() != Some(f));
    }

    /// Stops checking the card's scans (Stop checking).
    fn stop_survey(&self) {
        let r = self.backend.borrow_mut().stop_survey();
        self.refresh_card();
        match r {
            Ok(what) => self.say(what, s::Tone::Info),
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    // ------------------------------------------------------------------ file dialogs

    /// Opens the file dialog of a path field's Browse… or Folder… button. What it picks fills
    /// the field when the dialog closes ([`Shell::picked`]); while it is open, further clicks
    /// are ignored.
    fn browse(self: &Rc<Self>, name: &str) {
        let Some(target) = PickTarget::from_name(name) else {
            return;
        };
        let (pick, start) = {
            let host = self.host.borrow();
            let Some(pick) = host.pick.clone() else {
                return;
            };
            // where this kind of file was picked last, else the exams folder, else home
            let start = host
                .prefs
                .last_dirs
                .get(target.dir_key())
                .cloned()
                .or_else(|| self.backend.borrow().workspace_dir())
                .or_else(std::env::home_dir);
            (pick, start)
        };
        if std::mem::replace(&mut self.st.borrow_mut().picking, true) {
            return;
        }
        let req = PickRequest {
            target,
            kind: target.kind(),
            title: target.title().to_string(),
            filters: target.filters(),
            start,
        };
        let answer = PickAnswer {
            shell: Rc::downgrade(self),
            target,
        };
        // the answer may come during this call (or later, from the event loop)
        pick(req, Box::new(move |paths| answer.give(paths)));
    }

    /// A file dialog's answer: the picked paths fill the field (shown joined by `; `, used
    /// exactly while the field shows them) and the folder is remembered for the next dialog of
    /// the kind. Nothing picked leaves the field as it was.
    fn picked(&self, target: PickTarget, paths: Option<Vec<PathBuf>>) {
        self.st.borrow_mut().picking = false;
        let for_ask = std::mem::take(&mut self.st.borrow_mut().pick_for_ask);
        let Some(mut paths) = paths.filter(|p| !p.is_empty()) else {
            if !std::mem::replace(&mut self.st.borrow_mut().pick_hint, true) {
                self.say(
                    "Nothing was chosen, so the field is unchanged. If no file dialog appeared, \
                     type the path in the field instead",
                    s::Tone::Info,
                );
            }
            return;
        };
        if target.kind() != PickKind::Files {
            paths.truncate(1);
        }
        if target == PickTarget::Workspace {
            // no field: the folder opens (and is remembered with where the dialog was)
            let dir = paths.swap_remove(0);
            let parent = dir.parent().filter(|d| !d.as_os_str().is_empty());
            let start = parent.unwrap_or(&dir).to_path_buf();
            self.host
                .borrow_mut()
                .prefs
                .last_dirs
                .insert(target.dir_key().to_string(), start);
            self.open_folder(&dir);
            return;
        }
        let field = target.field();
        let shown = paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("; ");
        self.set_path_field(field, &shown);
        // the next dialog of the kind opens in the folder that holds the first path (a picked
        // folder: among its siblings)
        let first = &paths[0];
        let dir = first.parent().filter(|d| !d.as_os_str().is_empty());
        let dir = dir.unwrap_or(first).to_path_buf();
        self.st.borrow_mut().picked.insert(field, (shown, paths));
        self.save_prefs(|p| {
            p.last_dirs.insert(target.dir_key().to_string(), dir);
        });
        // the card's files changed: proposed again at once (the scans are checked)
        if let Some(f) = field.card_field() {
            self.propose_card();
            // a question answered by the pick went with the button that had the keyboard:
            // Grade exam takes it once it can start, else the field just filled
            if for_ask {
                let ui = self.ui();
                let ex = ui.global::<s::ExamsVM>();
                if ex.get_new_block().is_empty() {
                    ex.set_new_focus(ss("grade"));
                    ex.set_new_focus_gen(ex.get_new_focus_gen() + 1);
                } else {
                    self.focus_field(f);
                }
            }
        }
    }

    /// Puts `text` into the path field `field` (see [`PickTarget::field`]).
    fn set_path_field(&self, field: PickTarget, text: &str) {
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        let su = ui.global::<s::SetupVM>();
        let rm = ui.global::<s::RemarkVM>();
        let text = ss(text);
        match field {
            PickTarget::NewScans | PickTarget::NewScanFolder => ex.set_new_scans(text),
            PickTarget::NewKey => ex.set_new_key(text),
            PickTarget::NewKeySheets => ex.set_new_key_sheets(text),
            PickTarget::NewRoster => ex.set_new_roster(text),
            PickTarget::NewClo => ex.set_new_clo(text),
            PickTarget::NewSpec => ex.set_new_sheet(text),
            PickTarget::NewOut => ex.set_new_out(text),
            PickTarget::SetupKey => su.set_key_path(text),
            PickTarget::SetupKeySheets => su.set_ks_path(text),
            PickTarget::SetupClo => su.set_clo_path(text),
            PickTarget::SetupRoster => su.set_roster_path(text),
            PickTarget::AddScans | PickTarget::AddScanFolder => {
                ui.global::<s::ScanVM>().set_add_path(text)
            }
            PickTarget::RemarkBooks => rm.set_path(text),
            PickTarget::RemarkPoints => rm.set_points_path(text),
            PickTarget::CompareBooks => rm.set_cmp_path(text),
            PickTarget::ParallelDir => rm.set_save_path(text),
            PickTarget::Workspace => {}
        }
    }

    // ------------------------------------------------------------------ exams folders

    /// Opens another exams folder (or the folder of one exam, selected among its neighbours):
    /// the window starts again on it, and it is the folder opened next time.
    fn open_folder(&self, dir: &Path) {
        let r = self.backend.borrow_mut().open_workspace(dir);
        match r {
            Ok(what) => {
                self.folder_changed();
                let opened = self.backend.borrow().workspace_dir();
                self.navigate(s::Page::Exams);
                self.say(what, self.folder_tone(s::Tone::Success));
                self.save_prefs(|p| {
                    if let Some(w) = opened {
                        p.remember_workspace(w);
                    }
                });
            }
            Err(e) => {
                // the dialog's folder is still worth remembering; the refusal is said last
                self.save_prefs(|_| {});
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Another folder is open: nothing of the last folder's exams stays (selection, open bars,
    /// typed paths, imports, filters); its default exam is selected.
    fn folder_changed(&self) {
        let exam = self.backend.borrow().default_exam();
        {
            let mut st = self.st.borrow_mut();
            Self::forget_exam(&mut st);
            st.exam = exam;
            st.exam_filter = 0;
            st.exam_search.clear();
            st.drawer_open = true;
            st.remark_new = None;
            st.remark_new_using = None;
            st.remark_setup = None;
            st.parallel = None;
        }
        let ui = self.ui();
        ui.global::<s::ExamsVM>()
            .set_search_text(SharedString::new());
        ui.global::<s::RemarkVM>().set_new_panel(false);
        self.clear_exam_inputs();
        // the last folder's run and card are not this folder's
        self.dismiss_notice();
        self.st.borrow_mut().last_card = None;
        self.refresh_all();
        self.restart_review();
        // the card grades into the folder opened now
        self.card_inputs_changed();
    }

    /// Reads the exams folder again (Refresh, F5): exams graded meanwhile appear, exams whose
    /// folder is gone go, and an exam that could not be opened is tried again.
    fn refresh_folder(&self) {
        let r = self.backend.borrow_mut().refresh_workspace();
        match r {
            Ok(what) => {
                let gone = self.exam().is_some_and(|e| {
                    !self
                        .backend
                        .borrow()
                        .dashboard()
                        .exams
                        .iter()
                        .any(|x| x.id == e)
                });
                if gone {
                    let exam = self.backend.borrow().default_exam();
                    match exam {
                        Some(e) => self.select_exam(&e),
                        None => {
                            Self::forget_exam(&mut self.st.borrow_mut());
                            self.st.borrow_mut().exam = None;
                            self.clear_exam_inputs();
                            self.refresh_all();
                        }
                    }
                } else {
                    self.refresh_all();
                }
                self.say(what, self.folder_tone(s::Tone::Info));
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// The tone of what reading the exams folder found: `tone`, or a warning when an exam folder
    /// could not be read.
    fn folder_tone(&self, tone: s::Tone) -> s::Tone {
        if self.backend.borrow().unreadable_exams().is_some() {
            s::Tone::Warning
        } else {
            tone
        }
    }

    /// Shows a folder in the system's file manager: the current exam's folder (`exam`; its
    /// exports are written there too, `exports`), the exams folder (`workspace`) or the folder
    /// of Mizan's own data (`data`). Only folders the backend names are shown, never a typed
    /// path or a file.
    fn reveal(&self, what: &str) {
        let dir = match what {
            "exam" | "exports" => self
                .exam()
                .and_then(|e| self.backend.borrow().exam_folder(&e)),
            "workspace" => self.backend.borrow().workspace_dir(),
            "data" => self.backend.borrow().data_dir(),
            _ => None,
        };
        self.reveal_dir(dir, what);
    }

    /// Shows `dir`, the folder the backend named for `what` (as [`Shell::reveal`] names them),
    /// in the file manager.
    fn reveal_dir(&self, dir: Option<PathBuf>, what: &str) {
        let Some(reveal) = self.host.borrow().reveal.clone() else {
            return;
        };
        let Some(dir) = dir else {
            self.say(
                match what {
                    "workspace" => "No exams folder is open",
                    "data" => "This account has no folder for Mizan's own data",
                    _ => "This exam has no folder yet: it is being graded",
                },
                s::Tone::Info,
            );
            return;
        };
        // the folder as one run in its sentence: written in Arabic, it keeps its folders in order
        let folder = crate::bidi::path_text(&dir.display().to_string());
        match reveal(&dir) {
            Ok(()) => self.say(format!("Opened {folder}"), s::Tone::Info),
            Err(e) => self.say(
                format!("Cannot show the folder {folder}: {e}"),
                s::Tone::Warning,
            ),
        }
    }

    /// Starts the demo in a window of its own (an empty exams folder offers it), one at a time;
    /// this window and its exams folder stay as they are.
    fn open_demo(&self) {
        let Some(demo) = self.host.borrow().demo.clone() else {
            return;
        };
        match demo() {
            Ok(DemoStart::Opened) => self.say("Opened the demo in a second window", s::Tone::Info),
            Ok(DemoStart::AlreadyOpen) => {
                self.say("The demo is already open in a second window", s::Tone::Info)
            }
            Err(e) => self.say(
                format!("The demo could not be opened: {e}"),
                s::Tone::Warning,
            ),
        }
    }

    // ------------------------------------------------------------------ the end of a run

    /// The buttons of the completion notice: the steps the backend offers that this window can
    /// take (Open exports folder needs the file manager; Edit and grade again, the card as it
    /// was graded).
    fn refresh_notice(&self) {
        let can_reveal = self.host.borrow().reveal.is_some();
        let labels = {
            let mut st = self.st.borrow_mut();
            let has_card = st.last_card.is_some();
            let Some(n) = st.notice.as_mut() else {
                return;
            };
            n.shown = n
                .steps
                .iter()
                .copied()
                .filter(|step| match step {
                    b::NextStep::ExportsFolder => can_reveal,
                    b::NextStep::GradeAgain => has_card,
                    _ => true,
                })
                .collect();
            let review = n.review_open;
            n.shown
                .iter()
                .map(|step| {
                    ss(match step {
                        b::NextStep::Review => {
                            format!("Review {review} item{}", if review == 1 { "" } else { "s" })
                        }
                        b::NextStep::Results => "Open results".into(),
                        b::NextStep::ExportsFolder => "Open exports folder".into(),
                        b::NextStep::ConfirmKey => "Confirm the key in Setup".into(),
                        b::NextStep::ReplaceKey => "Replace the key in Setup".into(),
                        b::NextStep::GradeAgain => "Edit and grade again".into(),
                        b::NextStep::ScanLog => "Show the Scan log".into(),
                    })
                })
                .collect::<Vec<_>>()
        };
        self.ui().global::<s::App>().set_notice_steps(model(labels));
    }

    /// The notice's text: what the run said, and, once a decision or a key change came after
    /// the exports it wrote, that those files are older than the exam (the core compares them).
    fn refresh_notice_text(&self) {
        let Some((exam, text, exported)) = self.st.borrow().notice.as_ref().map(|n| {
            (
                n.exam.clone(),
                n.text.clone(),
                n.steps.contains(&b::NextStep::ExportsFolder),
            )
        }) else {
            return;
        };
        let older =
            exported && self.backend.borrow().exports_state(&exam) == b::ExportsState::Older;
        let text = if older {
            format!("{text} · {OLDER_EXPORTS}")
        } else {
            text
        };
        let ui = self.ui();
        let app = ui.global::<s::App>();
        if app.get_notice_text() != text.as_str() {
            app.set_notice_text(ss(text));
        }
    }

    /// Takes step `i` of the completion notice, or dismisses it (`-1`). A step that leads to
    /// another screen dismisses it too; Open exports folder leaves it on show.
    fn notice_action(&self, i: i32) {
        let step = {
            let st = self.st.borrow();
            st.notice.as_ref().and_then(|n| {
                let step = *n.shown.get(usize::try_from(i).ok()?)?;
                Some((n.exam.clone(), step))
            })
        };
        let Some((exam, step)) = step else {
            self.dismiss_notice();
            return;
        };
        if step == b::NextStep::ExportsFolder {
            let dir = self.backend.borrow().exam_folder(&exam);
            self.reveal_dir(dir, "exports");
            return;
        }
        self.dismiss_notice();
        if step == b::NextStep::GradeAgain {
            self.grade_again();
            return;
        }
        if self.exam().as_ref() != Some(&exam) {
            self.select_exam(&exam);
        }
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match step {
            b::NextStep::Review => self.navigate(s::Page::Review),
            b::NextStep::Results => self.navigate(s::Page::Results),
            b::NextStep::ConfirmKey => {
                su.set_ks_open(true);
                self.navigate(s::Page::Setup);
            }
            b::NextStep::ReplaceKey => {
                self.navigate(s::Page::Setup);
                su.set_ks_bar_open(false);
                su.set_roster_open(false);
                su.set_key_open(true);
            }
            b::NextStep::ScanLog => self.navigate(s::Page::Scan),
            b::NextStep::ExportsFolder | b::NextStep::GradeAgain => {}
        }
    }

    fn dismiss_notice(&self) {
        self.st.borrow_mut().notice = None;
        self.ui().global::<s::App>().set_notice_open(false);
    }

    /// Edit and grade again: the New-exam card opens filled as it was last graded (the files a
    /// dialog picked included); the scans are checked again.
    fn grade_again(&self) {
        let Some(saved) = self.st.borrow().last_card.clone() else {
            return;
        };
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        let f = &saved.form;
        ex.set_new_title(ss(&f.title));
        ex.set_new_course(ss(&f.course));
        ex.set_new_scans(ss(&f.scans));
        ex.set_new_sheet(ss(&f.sheet));
        ex.set_new_questions(ss(&f.questions));
        ex.set_new_options(ss(&f.options));
        ex.set_new_forms(ss(&f.forms));
        ex.set_new_key(ss(&f.key));
        ex.set_new_roster(ss(&f.roster));
        ex.set_new_clo(ss(&f.clo));
        ex.set_new_key_sheets(ss(&f.key_sheets));
        ex.set_new_term(ss(&f.term));
        ex.set_new_id_scheme(ss(&f.id_scheme));
        ex.set_new_cancel_mode(ss(&f.cancel_mode));
        ex.set_new_multi_review(ss(&f.multi_review));
        ex.set_new_out(ss(&f.out));
        ex.set_new_high_stakes(f.high_stakes);
        {
            let mut st = self.st.borrow_mut();
            st.picked.retain(|t, _| t.card_field().is_none());
            st.picked.extend(saved.picked.clone());
        }
        self.navigate(s::Page::Exams);
        ex.set_new_open(true);
        // the answers given on the card come back with its fields
        self.backend.borrow_mut().restore_graded_card();
        self.propose_card();
        self.say(
            if f.remark.is_empty() {
                "The card is filled as it was graded: check it, change what needs changing, then \
                 Grade exam"
            } else {
                "The card is filled as it was graded, without the Remark import: import it again \
                 (Answer key), then Grade exam"
            },
            s::Tone::Info,
        );
    }

    /// Cancel grading or Stop matching (Scan, after its confirmation): the run stops after the
    /// pages being read; once it is being saved, the cancel is too late and says so.
    fn cancel_job(&self) {
        let r = self.backend.borrow_mut().cancel_job();
        self.ui().global::<s::ScanVM>().set_cancel_confirm(false);
        match r {
            Ok(what) => self.say(what, s::Tone::Info),
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
        self.refresh_scan();
    }

    /// The window was asked to close: true when it may close now. While a run is in progress it
    /// asks first: keep it running, or cancel it and close once it has stopped; a run whose
    /// pages are read is being saved and is kept, so it offers to close once it is saved.
    /// Asked again while it waits for the run to stop, the window stays until it has stopped:
    /// a worker killed half-way would leave a half-made exam behind.
    pub fn close_requested(&self) -> bool {
        let Some(what) = self.backend.borrow().running() else {
            return true;
        };
        if self.st.borrow().closing {
            return false;
        }
        let saving = self.backend.borrow().saving();
        let ui = self.ui();
        let app = ui.global::<s::App>();
        app.set_close_text(ss(if saving {
            format!(
                "{what}. Its pages are read and it is being saved, so it is kept: the window \
                 can close once it is saved."
            )
        } else {
            format!(
                "{what}. Closing cancels it: a new exam keeps nothing (your scan files are \
                 unchanged), and an exam graded before keeps its results."
            )
        }));
        app.set_close_saving(saving);
        app.set_closing(false);
        app.set_close_open(true);
        false
    }

    /// The answer to closing while a run is in progress: keep it running (`0`), or cancel it
    /// and close once it has stopped (`1`; a run being saved, which a cancel no longer stops:
    /// close once it is saved).
    fn close_action(&self, i: i32) {
        let ui = self.ui();
        let app = ui.global::<s::App>();
        if i != 1 {
            app.set_close_open(false);
            return;
        }
        let mut text = "The window closes as soon as the pages being read are done.".to_string();
        if !self.backend.borrow().saving() {
            let r = self.backend.borrow_mut().cancel_job();
            if let Err(e) = r {
                if self.backend.borrow().running().is_none() {
                    // it ended meanwhile
                    self.close_now();
                    return;
                }
                // too late: it is being saved, and kept
                text = format!("{e}. The window closes once it is saved.");
                app.set_close_saving(true);
            }
        } else {
            text = "The window closes as soon as the exam is saved.".to_string();
        }
        self.st.borrow_mut().closing = true;
        app.set_closing(true);
        app.set_close_text(ss(text));
        self.refresh_scan();
    }

    /// Closes the window (its exams are saved and closed by the binary once it has).
    fn close_now(&self) {
        let ui = self.ui();
        ui.global::<s::App>().set_close_open(false);
        let _ = ui.hide();
    }

    /// Gives the current exam the roster file (picked or typed): read and checked at once,
    /// then every booklet is matched again in the background (the Scan screen follows it).
    fn set_roster(&self, text: &str) {
        let Some(exam) = self.exam() else { return };
        let Some(path) = self.path_in(PickTarget::SetupRoster, text) else {
            self.say(
                "Type the roster file's path, or choose it with Browse…",
                s::Tone::Info,
            );
            return;
        };
        let r = self.backend.borrow_mut().set_roster(&exam, &path);
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match r {
            Ok(what) => {
                su.set_roster_open(false);
                su.set_roster_path(SharedString::new());
                su.set_roster_error(SharedString::new());
                self.navigate(s::Page::Scan);
                self.refresh_dashboard();
                self.say(what, s::Tone::Info);
            }
            Err(e) => {
                su.set_roster_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Records `name` on every decision from now on (Settings); saved for the next start.
    fn set_operator(&self, name: &str) {
        let r = self.backend.borrow_mut().set_operator(name);
        match r {
            Ok(what) => {
                let shown = self.backend.borrow().dashboard().user.name;
                self.ui().global::<s::App>().set_operator_name(ss(&shown));
                self.refresh_dashboard();
                self.say(what, s::Tone::Success);
                self.save_prefs(|p| p.operator = Some(shown));
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// The paths a dialog picked into `field`, while the field still shows `text`.
    fn picked_paths(&self, field: PickTarget, text: &str) -> Option<Vec<PathBuf>> {
        match self.st.borrow().picked.get(&field) {
            Some((shown, paths)) if shown == text => Some(paths.clone()),
            _ => None,
        }
    }

    /// The paths in a field that takes several: as picked, else the typed text ([`scan_paths`]).
    fn paths_in(&self, field: PickTarget, text: &str) -> Vec<PathBuf> {
        self.picked_paths(field, text)
            .unwrap_or_else(|| scan_paths(text))
    }

    /// The path in a field that takes one: as picked, else the typed text ([`one_path`]).
    fn path_in(&self, field: PickTarget, text: &str) -> Option<PathBuf> {
        match self.picked_paths(field, text) {
            Some(p) => p.into_iter().next(),
            None => one_path(text),
        }
    }

    // ------------------------------------------------------------------ Remark (§3.5, §23.7)

    /// The import the screen shown works on: the New-exam form's (Exams) or the current
    /// exam's (Setup); `None` on other screens.
    fn remark_target(&self) -> Option<Option<ExamId>> {
        match self.ui().global::<s::App>().get_page() {
            s::Page::Exams => Some(None),
            s::Page::Setup => self.exam().map(Some),
            _ => None,
        }
    }

    /// Reads the typed Remark workbooks (and points file) for the New-exam form or Setup and
    /// shows the import for review; nothing changes until it is applied.
    fn read_remark(&self, books: &str, points: &str) {
        let req = b::RemarkRequest {
            workbooks: self.paths_in(PickTarget::RemarkBooks, books),
            points: match self.path_in(PickTarget::RemarkPoints, points) {
                Some(p) => b::RemarkPoints::File(p),
                None => b::RemarkPoints::FromWorkbooks,
            },
            handwritten: Vec::new(),
        };
        self.run_remark_import(req);
    }

    /// Reads the last workbooks again with other points (the suggested ones: the instructor's
    /// explicit choice).
    fn reread_remark(&self, points: b::RemarkPoints) {
        let Some(target) = self.remark_target() else {
            return;
        };
        let mut req = {
            let st = self.st.borrow();
            match target {
                None => st.remark_new_request.clone(),
                Some(_) => st.remark_setup_request.clone(),
            }
        };
        req.points = points;
        self.run_remark_import(req);
    }

    fn run_remark_import(&self, req: b::RemarkRequest) {
        let Some(target) = self.remark_target() else {
            return;
        };
        let r = self
            .backend
            .borrow_mut()
            .read_remark_import(target.as_ref(), &req);
        let ui = self.ui();
        let rm = ui.global::<s::RemarkVM>();
        let view = match r {
            Ok(v) => v,
            Err(e) => {
                rm.set_read_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
                return;
            }
        };
        rm.set_read_error(SharedString::new());
        let msg = match &view.refusal {
            Some(r) => (
                format!("Remark import refused: {}", r.message),
                s::Tone::Warning,
            ),
            None => (
                format!(
                    "Read {}: {}, {} questions; nothing changes until you {}",
                    plural(view.files.len(), "Remark workbook"),
                    plural(view.versions.len(), "version"),
                    view.questions,
                    if target.is_none() {
                        "use the import"
                    } else {
                        "apply it"
                    }
                ),
                s::Tone::Info,
            ),
        };
        {
            let mut st = self.st.borrow_mut();
            st.remark_version = 0;
            match &target {
                None => {
                    st.remark_new = Some(view);
                    st.remark_new_request = req;
                    // a new reading replaces the one the form used
                    st.remark_new_using = None;
                }
                Some(exam) => {
                    st.remark_setup = Some((exam.clone(), view));
                    st.remark_setup_request = req;
                }
            }
        }
        rm.set_show_key(false);
        if target.is_some() {
            rm.set_setup_bar(false);
            rm.set_setup_open(true);
        } else {
            // the card no longer uses an import read before
            self.card_inputs_changed();
        }
        self.say(msg.0, msg.1);
        self.refresh_remark();
    }

    /// Applies the import: on the New-exam form it fills the form (graded with the import's key,
    /// points and learning objectives); in Setup the exam's key and points are replaced.
    fn apply_remark(&self) {
        let Some(target) = self.remark_target() else {
            return;
        };
        let ui = self.ui();
        let rm = ui.global::<s::RemarkVM>();
        match target {
            None => {
                let Some(view) = self
                    .st
                    .borrow()
                    .remark_new
                    .clone()
                    .filter(|v| v.refusal.is_none())
                else {
                    return;
                };
                // the import is the key source: a key file or key sheets would be a second
                // one (the card proposes its questions and versions)
                self.clear_field(b::CardField::Key);
                self.clear_field(b::CardField::KeySheets);
                if view.versions.iter().any(|v| !v.objectives.is_empty()) {
                    self.clear_field(b::CardField::Clo);
                }
                self.st.borrow_mut().remark_new_using = Some(view.files.join("; "));
                rm.set_new_panel(false);
                self.say(
                    format!(
                        "The card uses the Remark import: {} questions, versions {}; give the \
                         scans, then Grade exam",
                        view.questions,
                        view.versions
                            .iter()
                            .map(|v| v.form.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    s::Tone::Info,
                );
                self.card_inputs_changed();
            }
            Some(exam) => {
                let r = self.backend.borrow_mut().apply_remark_import(&exam);
                match r {
                    Ok(what) => {
                        // a mapping cell's refusal is older than the key put in force
                        ui.global::<s::SetupVM>().set_error(SharedString::new());
                        self.st.borrow_mut().remark_setup = None;
                        rm.set_setup_open(false);
                        self.say(what, s::Tone::Success);
                        self.refresh_setup();
                        self.refresh_if_shown(s::Page::Results);
                        self.refresh_dashboard();
                    }
                    Err(e) => self.say(e.to_string(), tone_of(&e)),
                }
            }
        }
        self.refresh_remark();
    }

    /// Puts the import aside (nothing was changed).
    fn discard_remark(&self) {
        let Some(target) = self.remark_target() else {
            return;
        };
        self.backend
            .borrow_mut()
            .discard_remark_import(target.as_ref());
        {
            let mut st = self.st.borrow_mut();
            match target {
                None => {
                    st.remark_new = None;
                    st.remark_new_using = None;
                }
                Some(_) => st.remark_setup = None,
            }
        }
        self.ui().global::<s::RemarkVM>().set_setup_open(false);
        self.say(
            "Remark import put aside: nothing was changed",
            s::Tone::Info,
        );
        self.refresh_remark();
        self.card_inputs_changed();
    }

    /// Runs the parallel run with Remark's workbooks and shows it in place of the results.
    fn compare_remark(&self, req: b::RemarkRequest) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().compare_remark(&exam, &req);
        match r {
            Ok(view) => {
                let msg = match &view.refusal {
                    Some(r) => (
                        format!("Parallel run refused: {}", r.message),
                        s::Tone::Warning,
                    ),
                    None => {
                        let c = &view.counts;
                        (
                            format!(
                                "Parallel run with Remark (Restricted): {} differences and {} \
                                 pending questions to adjudicate; nothing was written{}",
                                c.differ + c.differ_pending,
                                c.agree_pending,
                                if c.not_queued > 0 {
                                    "; the comparison holds nothing until you queue its \
                                     differences for review"
                                } else {
                                    ""
                                }
                            ),
                            s::Tone::Info,
                        )
                    }
                };
                let dir = self.backend.borrow().parallel_run_dir(&exam);
                {
                    let mut st = self.st.borrow_mut();
                    st.parallel = Some((exam, view));
                    st.parallel_request = req;
                }
                let ui = self.ui();
                let rm = ui.global::<s::RemarkVM>();
                rm.set_cmp_bar(false);
                rm.set_cmp_error(SharedString::new());
                rm.set_cmp_open(true);
                if rm.get_save_path().is_empty()
                    && let Some(d) = dir
                {
                    rm.set_save_path(ss(home_path(&d)));
                }
                self.say(msg.0, msg.1);
                self.refresh_remark();
            }
            Err(e) => {
                self.ui()
                    .global::<s::RemarkVM>()
                    .set_cmp_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Queues the parallel run's settled differences for review (they then hold release),
    /// then shows the comparison again as the exam now stands.
    fn queue_parallel_differences(&self) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().queue_parallel_differences(&exam);
        match r {
            Ok(what) => {
                let req = self.st.borrow().parallel_request.clone();
                self.compare_remark(req);
                self.refresh_dashboard();
                self.refresh_if_shown(s::Page::Results);
                self.say(what, s::Tone::Success);
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// Writes the Restricted parallel-run report into the typed folder.
    fn save_parallel_run(&self, dir: &str) {
        let Some(exam) = self.exam() else { return };
        let path = self
            .path_in(PickTarget::ParallelDir, dir)
            .unwrap_or_default();
        let r = self.backend.borrow_mut().save_parallel_run(&exam, &path);
        match r {
            Ok(what) => self.say(what, s::Tone::Success),
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// Releases the results through the backend (confirmed in the release bar, which stays open
    /// until they are released, saying why not under its buttons). A release whose exports
    /// then failed is released: the Exports bar opens on why they were not written.
    fn release(&self) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().release(&exam);
        let ui = self.ui();
        let rs = ui.global::<s::ResultsVM>();
        match r {
            Ok(done) => {
                rs.set_release_open(false);
                if done.exported {
                    self.say(&done.text, s::Tone::Success);
                } else {
                    rs.set_action_result(ss(&done.text));
                    rs.set_action_tone(s::Tone::Warning);
                    rs.set_export_open(true);
                    self.say(&done.text, s::Tone::Warning);
                }
                self.refresh_dashboard();
                self.refresh_if_shown(s::Page::Results);
            }
            Err(e) => {
                rs.set_action_result(ss(e.to_string()));
                rs.set_action_tone(tone_of(&e));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Replaces the answer key from the key file (picked or typed) and rescores.
    fn replace_key(&self, path: &str) {
        let Some(exam) = self.exam() else { return };
        let path = self.path_in(PickTarget::SetupKey, path).unwrap_or_default();
        let r = self.backend.borrow_mut().replace_key(&exam, &path);
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match r {
            Ok(what) => {
                // a mapping cell's refusal is older than the key put in force
                su.set_error(SharedString::new());
                su.set_key_open(false);
                su.set_key_path(SharedString::new());
                su.set_key_error(SharedString::new());
                self.say(what, s::Tone::Success);
                self.refresh_setup();
                self.refresh_if_shown(s::Page::Results);
                self.refresh_dashboard();
            }
            Err(e) => {
                su.set_key_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Reads the typed key-sheet files (the instructor's filled answer sheets) and shows the
    /// key they give for confirmation; nothing in the exam changes yet.
    fn read_key_sheets(&self, text: &str) {
        let Some(exam) = self.exam() else { return };
        let paths = self.paths_in(PickTarget::SetupKeySheets, text);
        let r = self.backend.borrow_mut().read_key_sheets(&exam, &paths);
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match r {
            Ok(what) => {
                {
                    let mut st = self.st.borrow_mut();
                    st.ks_version = 0;
                    st.ks_picks.clear();
                }
                su.set_ks_bar_open(false);
                su.set_ks_path(SharedString::new());
                su.set_ks_error(SharedString::new());
                su.set_ks_open(true);
                self.say(what, s::Tone::Info);
                self.refresh_setup();
            }
            Err(e) => {
                su.set_ks_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// The instructor's decision on a key-sheet row that waits for one: option `opt`
    /// (0-based), `-1` void, `-2` every option marked on the sheet. Choosing it again takes it
    /// back. Sent with the confirmation, never on its own.
    fn key_sheet_choose(&self, row: i32, opt: i32) {
        let Some(exam) = self.exam() else { return };
        let Some(sum) = self.backend.borrow().key_sheets(&exam) else {
            return;
        };
        let vi = self
            .st
            .borrow()
            .ks_version
            .min(sum.versions.len().saturating_sub(1));
        let Some(v) = sum.versions.get(vi) else {
            return;
        };
        let Some(r) = usize::try_from(row).ok().and_then(|i| v.rows.get(i)) else {
            return;
        };
        let letter = |o: u8| char::from(b'A' + o).to_string();
        let answer = match opt {
            -1 => "*".to_string(),
            -2 => r
                .marked
                .iter()
                .map(|&o| letter(o))
                .collect::<Vec<_>>()
                .join("|"),
            o if o >= 0 => letter(o as u8),
            _ => return,
        };
        if answer.is_empty() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            let k = (v.form, r.question);
            if st.ks_picks.get(&k) == Some(&answer) {
                st.ks_picks.remove(&k);
            } else {
                st.ks_picks.insert(k, answer.clone());
            }
        }
        let word = match answer.as_str() {
            "*" => "void (nobody is marked on it)".to_string(),
            a if a.contains('|') => format!("{} all accepted", a.replace('|', " or ")),
            a => a.to_string(),
        };
        self.say(
            format!(
                "Version {} question {}: {word}; recorded when you confirm",
                v.version, r.question
            ),
            s::Tone::Info,
        );
        self.refresh_keysheets();
    }

    /// Confirms the key read from key sheets: the version shown, or every version waiting. Key
    /// sheets read here from files, every version confirmed, are applied in the background:
    /// the Scan screen follows the run.
    fn confirm_key_sheets(&self, all: bool) {
        let Some(exam) = self.exam() else { return };
        let Some(sum) = self.backend.borrow().key_sheets(&exam) else {
            return;
        };
        let vi = self
            .st
            .borrow()
            .ks_version
            .min(sum.versions.len().saturating_sub(1));
        let Some(v) = sum.versions.get(vi) else {
            return;
        };
        let version = (!all).then_some(v.form);
        let decisions: Vec<b::KeyRowDecision> = self
            .st
            .borrow()
            .ks_picks
            .iter()
            .filter(|((f, _), _)| version.is_none_or(|x| x == *f))
            .map(|((f, q), a)| b::KeyRowDecision {
                version: *f,
                question: *q,
                answer: a.clone(),
            })
            .collect();
        let idle = self.backend.borrow().running().is_none();
        let r = self
            .backend
            .borrow_mut()
            .confirm_key_sheets(&exam, version, &decisions);
        match r {
            Ok(what) => {
                {
                    let mut st = self.st.borrow_mut();
                    st.ks_picks
                        .retain(|(f, _), _| version.is_some_and(|x| x != *f));
                }
                // a mapping cell's refusal is older than the key confirmed
                self.ui()
                    .global::<s::SetupVM>()
                    .set_error(SharedString::new());
                if idle && self.backend.borrow().running().is_some() {
                    // the key is applied in the background: the Scan screen follows the run
                    self.navigate(s::Page::Scan);
                    self.refresh_dashboard();
                    self.say(what, s::Tone::Info);
                    return;
                }
                self.say(what, s::Tone::Success);
                // the key may now be in force: every screen shows the scored exam
                self.refresh_all();
                self.restart_review();
            }
            Err(e) => {
                // the run that applies them could not start: the exam was opened again as it
                // was saved, without the key sheets read, and their card has nothing to confirm
                if self.backend.borrow().key_sheets(&exam).is_none() {
                    self.st.borrow_mut().ks_picks.clear();
                    self.ui().global::<s::SetupVM>().set_ks_open(false);
                    self.refresh_setup();
                }
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// Puts aside key-sheet files read and not confirmed.
    fn discard_key_sheets(&self) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().discard_key_sheets(&exam);
        match r {
            Ok(what) => {
                self.st.borrow_mut().ks_picks.clear();
                let still = self.backend.borrow().key_sheets(&exam).is_some();
                self.ui().global::<s::SetupVM>().set_ks_open(still);
                self.say(what, s::Tone::Info);
                self.refresh_setup();
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// Writes the exam's exports (TP-154 tables included) through the backend. What was
    /// written, or why not, is said whole in the Exports bar too.
    fn export(&self) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().export(&exam);
        self.say_exported(r);
        // the files written are current again
        self.refresh_if_shown(s::Page::Results);
        self.refresh_notice_text();
    }

    /// Writes the Blackboard grade-center upload, into an existing column when one is given.
    fn export_blackboard(&self, column: &str) {
        let Some(exam) = self.exam() else { return };
        let column = Some(column.trim()).filter(|c| !c.is_empty());
        let r = self.backend.borrow_mut().export_blackboard(&exam, column);
        self.say_exported(r);
    }

    /// Says what an export wrote, or why it did not, on the status line and whole in the
    /// Exports bar.
    fn say_exported(&self, r: Result<String, b::BackendError>) {
        let (text, tone) = match r {
            Ok(what) => (what, s::Tone::Success),
            Err(e) => (e.to_string(), tone_of(&e)),
        };
        let ui = self.ui();
        let rs = ui.global::<s::ResultsVM>();
        rs.set_action_result(ss(&text));
        rs.set_action_tone(tone);
        self.say(text, tone);
    }

    /// Starts adding the typed scan files or folders to the exam (graded again in the
    /// background; the Scan screen follows it through `pump`).
    fn add_scans(&self, text: &str) {
        let Some(exam) = self.exam() else { return };
        let paths = self.paths_in(PickTarget::AddScans, text);
        let r = self.backend.borrow_mut().add_scans(&exam, &paths);
        let ui = self.ui();
        let sc = ui.global::<s::ScanVM>();
        match r {
            Ok(what) => {
                sc.set_add_open(false);
                sc.set_add_path(SharedString::new());
                sc.set_add_error(SharedString::new());
                self.say(what, s::Tone::Info);
                self.refresh_scan();
                self.refresh_dashboard();
            }
            Err(e) => {
                sc.set_add_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    /// The Scan screen's Pause (or Resume) is on show and can be pressed: a capture agent's
    /// batch that has not ended.
    fn can_pause(&self) -> bool {
        let ui = self.ui();
        let sc = ui.global::<s::ScanVM>();
        sc.get_pausable() && sc.get_available() && sc.get_done_frac() < 1.0
    }

    fn toggle_pause(&self) {
        let Some(exam) = self.exam() else { return };
        let running = self.ui().global::<s::ScanVM>().get_running();
        let r = self.backend.borrow_mut().pause_batch(&exam, running);
        match r {
            Ok(()) => {
                self.say(
                    if running {
                        "Batch paused"
                    } else {
                        "Batch resumed"
                    },
                    s::Tone::Info,
                );
                self.refresh_scan();
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// The demo's What-if preview button (a real session has none).
    fn what_if(&self) {
        self.say(
            "What-if preview: not in the desktop app yet; change the key in Setup to rescore, \
             then undo it there",
            s::Tone::Info,
        );
    }

    /// Follows readiness check `i`'s action to where the backend says it leads.
    fn check_action(&self, i: i32) {
        let target = self.exam().and_then(|e| {
            let r = self.backend.borrow().results(&e)?;
            r.readiness.get(usize::try_from(i).ok()?)?.target
        });
        match target {
            Some(b::CheckTarget::Review(lane)) => {
                if let Some(lane) = lane {
                    self.select_lane(lane);
                }
                self.navigate(s::Page::Review);
            }
            Some(b::CheckTarget::Scan) => self.navigate(s::Page::Scan),
            Some(b::CheckTarget::Setup) => self.navigate(s::Page::Setup),
            Some(b::CheckTarget::Outcomes) => self.navigate(s::Page::Outcomes),
            None => {}
        }
    }

    /// Moves the exams-table selection by `delta` rows (↑ / ↓), keeping the drawer as it is.
    fn move_exam(&self, delta: i32) {
        let next = {
            let st = self.st.borrow();
            if st.exam_rows.is_empty() {
                return;
            }
            let last = st.exam_rows.len() as i32 - 1;
            let pos = st
                .exam
                .as_ref()
                .and_then(|e| st.exam_rows.iter().position(|r| r == e))
                .map_or(if delta >= 0 { -1 } else { last + 1 }, |p| p as i32);
            st.exam_rows
                .get((pos + delta).clamp(0, last) as usize)
                .cloned()
        };
        if let Some(id) = next {
            self.select_exam(&id);
        }
    }

    // -------------------------------------------------------------------------- keys

    /// Handles a key that no control took, anywhere in the window (`App.key`); `repeat` marks a
    /// press the system repeats because the key is held down.
    fn global_key(
        self: &Rc<Self>,
        text: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
        repeat: bool,
    ) -> bool {
        const SCREENS: [s::Page; 6] = [
            s::Page::Exams,
            s::Page::Setup,
            s::Page::Scan,
            s::Page::Review,
            s::Page::Results,
            s::Page::Outcomes,
        ];
        match keymap::global_key(text, ctrl, shift, alt, meta) {
            Some(GlobalKey::Screen(n)) => match SCREENS.get(n as usize) {
                Some(&page) => {
                    self.navigate(page);
                    true
                }
                None => false,
            },
            Some(GlobalKey::Settings) => {
                self.navigate(s::Page::Settings);
                true
            }
            // the exams list, read again where it is shown
            Some(GlobalKey::Refresh) => {
                let page = self.ui().global::<s::App>().get_page();
                if page != s::Page::Exams || !self.backend.borrow().can_open_workspace() {
                    return false;
                }
                self.refresh_folder();
                true
            }
            // the screen shown scrolls its main list (`App.scroll-tick`); a key on a screen with
            // none goes on
            Some(GlobalKey::Scroll(to)) => {
                let ui = self.ui();
                let app = ui.global::<s::App>();
                if !matches!(
                    app.get_page(),
                    s::Page::Exams | s::Page::Setup | s::Page::Results | s::Page::Outcomes
                ) {
                    return false;
                }
                app.set_scroll_dir(match to {
                    keymap::Scroll::Up => -1,
                    keymap::Scroll::Down => 1,
                    keymap::Scroll::Top => -2,
                    keymap::Scroll::Bottom => 2,
                });
                app.set_scroll_tick(app.get_scroll_tick().wrapping_add(1));
                true
            }
            // F1 on Review opens and closes the item's help, as the Help button does, wherever
            // the keyboard is (the canvas takes its own F1, `review_key`); held, it does so once,
            // as there. Anywhere else the status line says where every key is listed, in the
            // words every code help ends with
            Some(GlobalKey::Help) => {
                if self.ui().global::<s::App>().get_page() == s::Page::Review {
                    if !repeat {
                        self.toggle(|st| st.help = !st.help);
                    }
                    return true;
                }
                let p = self.st.borrow().platform;
                let settings = platform::shortcut(p, &[Modifier::Ctrl], ShortcutKey::Comma);
                self.say(
                    format!("Every key is listed in Settings ({settings})."),
                    s::Tone::Info,
                );
                true
            }
            Some(GlobalKey::Dismiss) => {
                let page = self.ui().global::<s::App>().get_page();
                if page == s::Page::Exams && self.st.borrow().drawer_open {
                    self.st.borrow_mut().drawer_open = false;
                    self.refresh_dashboard();
                    true
                } else if page == s::Page::Review && self.st.borrow().help {
                    self.toggle(|st| st.help = false);
                    true
                } else if self.st.borrow().notice.is_some() {
                    // the notice never takes the keyboard: Escape dismisses it from anywhere
                    self.dismiss_notice();
                    true
                } else {
                    false
                }
            }
            None => self.page_chord(text, ctrl, alt, meta),
        }
    }

    /// The Ctrl chords each screen advertises on its buttons (DESIGN §9).
    fn page_chord(self: &Rc<Self>, text: &str, ctrl: bool, alt: bool, meta: bool) -> bool {
        use keymap::Chord;
        let Some(chord) = keymap::page_chord(text, ctrl, alt, meta) else {
            return false;
        };
        let page = self.ui().global::<s::App>().get_page();
        match (page, chord) {
            (s::Page::Exams, Chord::Letter('n')) => self.request("New exam"),
            (s::Page::Exams, Chord::Letter('o')) if self.backend.borrow().can_open_workspace() => {
                self.browse(PickTarget::Workspace.name())
            }
            // Ctrl+K, the key the search field shows, or Ctrl+F, the search key of most programs
            (s::Page::Exams, Chord::Letter('k' | 'f')) => {
                let ui = self.ui();
                let ex = ui.global::<s::ExamsVM>();
                ex.set_search_request(ex.get_search_request().wrapping_add(1));
            }
            // the batch's Pause (or Resume), only while its button can be pressed
            (s::Page::Scan, Chord::Space) if self.can_pause() => self.toggle_pause(),
            // the pull list and the what-if preview are the demo's only (their buttons too)
            (s::Page::Scan, Chord::Letter('r')) if self.backend.borrow().is_demo() => {
                self.request("Rescan pull list")
            }
            (s::Page::Results, Chord::Letter('p')) if self.backend.borrow().is_demo() => {
                self.what_if()
            }
            _ => return false,
        }
        true
    }

    /// Handles a key pressed while the review canvas (or a control inside it) has focus;
    /// `repeat` marks a press the system repeats because the key is held down.
    pub fn review_key(
        &self,
        text: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
        repeat: bool,
    ) -> bool {
        let (context, single_key) = {
            let st = self.st.borrow();
            let ctx = match st.current.as_ref().map(|c| (c.kind, c)) {
                Some((ReviewKind::Identity, c)) => KeyContext::Identity {
                    candidates: c.identity.as_ref().map_or(0, |e| e.candidates.len().min(3)),
                },
                Some((ReviewKind::Notice, _)) => KeyContext::Notice,
                // Form items take the option keys too (the version bubbles); Blank, Multi and
                // Unreadable are refused by `choose`.
                Some((_, c)) => KeyContext::Mark {
                    options: c.bubbles.len(),
                },
                None => KeyContext::Notice,
            };
            (ctx, st.single_key)
        };
        let Some(cmd) = keymap::review_key(text, ctrl, shift, alt, meta, context, single_key)
        else {
            return false;
        };
        // a held key acts once, as it goes down: its repeats are taken and do nothing (moving
        // and zooming excepted), also when the press itself went to a control or a tab that
        // then gave the canvas the keyboard
        if repeat && !cmd.repeats() {
            return true;
        }
        // an item with no scan (an exam-level notice) has no view to change and no sheet to
        // rescan
        let has_scan = self
            .st
            .borrow()
            .current
            .as_ref()
            .is_some_and(|c| c.has_scan);
        if !has_scan
            && matches!(
                cmd,
                ReviewKey::ToggleOverlay
                    | ReviewKey::ToggleOriginal
                    | ReviewKey::ZoomIn
                    | ReviewKey::ZoomOut
                    | ReviewKey::Rescan
            )
        {
            return false;
        }
        // F2 needs an original kept beside the crop (a real exam keeps none), and a blind item
        // or a notice shows no overlays to toggle (unseen, the toggle would carry on to the
        // items after it)
        let (original, overlays) = self
            .st
            .borrow()
            .current
            .as_ref()
            .map_or((false, false), |c| {
                (
                    c.original.is_some(),
                    !matches!(c.kind, ReviewKind::BlindVerify | ReviewKind::Notice),
                )
            });
        if (cmd == ReviewKey::ToggleOriginal && !original)
            || (cmd == ReviewKey::ToggleOverlay && !overlays)
        {
            return false;
        }
        let mark_ctx = matches!(context, KeyContext::Mark { .. });
        // D only where a duplicate is recorded: a real exam has none to choose
        let duplicates = self.backend.borrow().records_duplicates();
        match cmd {
            ReviewKey::Option(i) => self.choose(Decision::Option(i)),
            ReviewKey::Candidate(i) => self.choose(Decision::Candidate(i)),
            ReviewKey::NotOnRoster => self.choose(Decision::NotOnRoster),
            ReviewKey::Duplicate if duplicates => self.choose(Decision::Duplicate),
            ReviewKey::Duplicate => return false,
            ReviewKey::Blank if mark_ctx => self.choose(Decision::Blank),
            ReviewKey::Multi if mark_ctx => self.choose(Decision::Multi),
            ReviewKey::Unreadable if mark_ctx => self.choose(Decision::Unreadable),
            ReviewKey::Blank | ReviewKey::Multi | ReviewKey::Unreadable => return false,
            ReviewKey::Accept => self.accept(),
            ReviewKey::ApplyToGroup => self.apply_group(),
            ReviewKey::Next => self.step(1),
            ReviewKey::Previous => self.step(-1),
            ReviewKey::Defer => self.act(ReviewAction::Defer),
            ReviewKey::Escalate => self.act(ReviewAction::Escalate),
            ReviewKey::Rescan => self.act(ReviewAction::AddToRescan),
            ReviewKey::Undo => self.undo(),
            ReviewKey::ToggleOverlay => self.toggle(|st| st.overlay = !st.overlay),
            ReviewKey::ToggleOriginal => self.toggle(|st| st.registered = !st.registered),
            ReviewKey::Help => self.toggle(|st| st.help = !st.help),
            ReviewKey::ZoomIn => self.toggle(|st| st.zoom = (st.zoom + 1).min(4)),
            ReviewKey::ZoomOut => self.toggle(|st| st.zoom = (st.zoom - 1).max(2)),
            ReviewKey::Search => {
                let n = {
                    let mut st = self.st.borrow_mut();
                    st.search_request += 1;
                    st.search_request
                };
                self.ui().global::<s::ReviewVM>().set_search_request(n);
            }
        }
        true
    }

    // -------------------------------------------------------------------------- review actions

    /// Says a warning that asks the reviewer to do something first (choose an answer, a reason,
    /// a number): [`Self::clear_hint`] takes it from the status line once it is done.
    fn hint(&self, text: impl AsRef<str>) {
        let text = text.as_ref();
        self.st.borrow_mut().hint = Some(text.to_string());
        self.say(text, s::Tone::Warning);
    }

    /// Takes the warning [`Self::hint`] said from the status line, unless something else has
    /// been said since.
    fn clear_hint(&self) {
        let Some(hint) = self.st.borrow_mut().hint.take() else {
            return;
        };
        if self.ui().global::<s::App>().get_message() == hint.as_str() {
            self.say("", s::Tone::Neutral);
        }
    }

    fn select_lane(&self, lane: Lane) {
        {
            let mut st = self.st.borrow_mut();
            st.lane = lane;
            st.item = None;
            st.current = None;
            st.pending = None;
        }
        self.refresh_review();
        let first = self.st.borrow().order.first().copied();
        self.select_item(first);
    }

    fn open_code(&self, code: &str) {
        let Some(exam) = self.exam() else { return };
        // the key-sheet hold is lifted by confirming the key in Setup, never in the queue
        if code == "SCO-003" && self.backend.borrow().hold(&exam).is_some() {
            self.ui().global::<s::SetupVM>().set_ks_open(true);
            self.navigate(s::Page::Setup);
            return;
        }
        let first = Lane::ALL.iter().find_map(|&lane| {
            let q = self.backend.borrow().review_queue(&exam, lane);
            q.groups
                .iter()
                .find(|g| g.code == code)
                .and_then(|g| g.items.first())
                .map(|i| i.id)
        });
        if first.is_some_and(|id| self.open_item(id)) {
            return;
        }
        self.navigate(s::Page::Review);
        self.say(
            format!("No open {code} items in this exam's queue"),
            s::Tone::Info,
        );
    }

    /// Opens open item `id` on the Review screen, in its lane and with its group expanded;
    /// false when no lane of the current exam's queue holds it (any more).
    fn open_item(&self, id: ItemId) -> bool {
        let Some(exam) = self.exam() else {
            return false;
        };
        let found = Lane::ALL.iter().find_map(|&lane| {
            let q = self.backend.borrow().review_queue(&exam, lane);
            q.groups
                .iter()
                .find(|g| g.items.iter().any(|i| i.id == id))
                .map(|g| (lane, g.code.clone()))
        });
        let Some((lane, code)) = found else {
            return false;
        };
        {
            let mut st = self.st.borrow_mut();
            st.lane = lane;
            st.collapsed.remove(&code);
        }
        self.ui().global::<s::App>().set_page(s::Page::Review);
        self.select_item(Some(id));
        true
    }

    /// Shows item `id` (or nothing) in the review frame.
    pub fn select_item(&self, id: Option<ItemId>) {
        // the queue shows the item chosen, wherever the reviewer had moved it
        self.ui().global::<s::ReviewVM>().set_hold_scroll(false);
        if self.st.borrow().item != id {
            // a number or a note typed for another booklet never carries over (a note is
            // personal data: saved with this item's decision, it would sit in another student's
            // record); the same item refreshed keeps what is being typed
            let ui = self.ui();
            let rv = ui.global::<s::ReviewVM>();
            rv.set_student_entry(SharedString::new());
            rv.set_note(SharedString::new());
            // nor does a warning about the last one
            self.clear_hint();
        }
        let exam = self.exam();
        let item = match (exam, id) {
            (Some(e), Some(id)) => self.backend.borrow().review_item(&e, id),
            _ => None,
        };
        {
            let mut st = self.st.borrow_mut();
            st.item = item.as_ref().map(|i| i.id);
            st.pending = item.as_ref().and_then(|i| i.current);
            st.reason = None;
            st.reasons_all = false;
            st.typed_student = None;
            if let Some(code) = item.as_ref().map(|i| i.code.clone()) {
                st.collapsed.remove(&code);
            }
            st.current = item;
            st.show_all = self.ui().global::<s::App>().get_show_all_default();
        }
        self.refresh_review();
    }

    fn step(&self, delta: i32) {
        let next = {
            let st = self.st.borrow();
            let pos = st
                .item
                .and_then(|id| st.order.iter().position(|&x| x == id))
                .map_or(0, |p| p as i32 + delta);
            if st.order.is_empty() {
                None
            } else {
                Some(st.order[pos.clamp(0, st.order.len() as i32 - 1) as usize])
            }
        };
        if next.is_some() {
            self.select_item(next);
        }
    }

    /// Sets the pending answer (shown as the selected chip; committed by Accept / Enter).
    pub fn choose(&self, d: Decision) {
        let valid = {
            let st = self.st.borrow();
            match (st.current.as_ref(), d) {
                (None, _) => false,
                (Some(c), Decision::Option(i)) => {
                    matches!(
                        c.kind,
                        ReviewKind::Mark | ReviewKind::Form | ReviewKind::BlindVerify
                    ) && (i as usize) < c.bubbles.len()
                }
                (Some(c), Decision::Candidate(i)) => {
                    c.kind == ReviewKind::Identity
                        && (i as usize)
                            < c.identity.as_ref().map_or(0, |e| e.candidates.len().min(3))
                }
                (Some(c), Decision::NotOnRoster | Decision::Duplicate) => {
                    c.kind == ReviewKind::Identity
                }
                (Some(c), Decision::Acknowledge) => c.kind == ReviewKind::Notice,
                (Some(c), _) => matches!(c.kind, ReviewKind::Mark | ReviewKind::BlindVerify),
            }
        };
        if !valid {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            // choosing the same thing twice clears it (toggle), as chips are checkable
            st.pending = if st.pending == Some(d) { None } else { Some(d) };
            st.reason = None;
            st.typed_student = None;
        }
        self.clear_hint();
        self.push_item();
    }

    /// Picks the override reason `i` of those on offer (again: clears it); the last chip may
    /// instead show every code or the first ones again.
    pub fn choose_reason(&self, i: i32) {
        let chosen = {
            let mut st = self.st.borrow_mut();
            let code = usize::try_from(i)
                .ok()
                .and_then(|i| st.reason_codes.get(i).cloned());
            match code.as_deref() {
                None => return,
                Some(MORE_REASONS) => {
                    st.reasons_all = !st.reasons_all;
                    false
                }
                Some(_) => {
                    st.reason = if st.reason == code { None } else { code };
                    // the list folds back to the first reasons, the chosen one among them, so
                    // Accept and the note come up again
                    st.reasons_all = false;
                    true
                }
            }
        };
        if chosen {
            self.clear_hint();
        }
        self.push_item();
    }

    /// Identity items: takes the typed student number as the pending decision, in place of a
    /// listed candidate. Its digits may be typed in Arabic (٠–٩) or Persian (۰–۹) digits and are
    /// kept as ASCII; spaces and dashes as written are dropped; anything else asks again.
    pub fn use_student(&self, text: &str) {
        let id = omr_app::digits_only(text);
        let ok = {
            let st = self.st.borrow();
            st.current
                .as_ref()
                .is_some_and(|c| c.kind == ReviewKind::Identity)
        };
        if !ok {
            self.say(
                "A student number decides identity items only: open the Identity lane",
                s::Tone::Info,
            );
            return;
        }
        let Some(id) = id else {
            self.hint("Type the student number as digits (the number written on the sheet)");
            return;
        };
        {
            let mut st = self.st.borrow_mut();
            st.pending = None;
            st.reason = None;
            st.typed_student = Some(id);
        }
        self.clear_hint();
        self.push_item();
    }

    /// True when the typed student number overrides the suggestion and no reason is chosen yet.
    fn typed_reason_missing(&self, id: &str) -> bool {
        let st = self.st.borrow();
        let (Some(exam), Some(item)) = (st.exam.as_ref(), st.item) else {
            return false;
        };
        st.reason.is_none()
            && self
                .backend
                .borrow()
                .needs_reason_for_student(exam, item, id)
    }

    /// The chosen reason needs a note the reviewer has not written (§14.4).
    fn note_missing(&self) -> Option<String> {
        let st = self.st.borrow();
        let reason = st.reason.as_ref()?;
        let c = st.current.as_ref()?;
        let note = self.ui().global::<s::ReviewVM>().get_note();
        (c.reasons_needing_note.contains(reason) && note.trim().is_empty())
            .then(|| reason_words(reason))
    }

    /// The reviewer changed the note: the warning that the chosen reason needs one goes once the
    /// note says why.
    fn note_edited(&self) {
        let asked = {
            let st = self.st.borrow();
            match (&st.hint, &st.reason) {
                (Some(hint), Some(reason)) => *hint == note_hint(&reason_words(reason)),
                _ => false,
            }
        };
        if asked && self.note_missing().is_none() {
            self.clear_hint();
        }
    }

    /// True when committing `d` on the current item needs a reason the reviewer has not given.
    fn reason_missing(&self, d: Decision) -> bool {
        let st = self.st.borrow();
        let (Some(exam), Some(item)) = (st.exam.as_ref(), st.item) else {
            return false;
        };
        st.reason.is_none() && self.backend.borrow().needs_reason(exam, item, d)
    }

    /// Commits the pending answer, or the suggestion when nothing was chosen.
    pub fn accept(&self) {
        let typed = self.st.borrow().typed_student.clone();
        if let Some(student_id) = typed {
            if self.typed_reason_missing(&student_id) {
                self.hint("This overrides the suggestion: choose a reason first");
                return;
            }
            if let Some(reason) = self.note_missing() {
                self.hint(note_hint(&reason));
                return;
            }
            let note = self.ui().global::<s::ReviewVM>().get_note().to_string();
            self.act(ReviewAction::SetStudent { student_id, note });
            return;
        }
        let (decision, accepted_suggestion) = {
            let st = self.st.borrow();
            let Some(c) = st.current.as_ref() else { return };
            // a blind item is never committed with the engine's reading
            let sugg = c
                .suggestion
                .as_ref()
                .filter(|_| c.kind != ReviewKind::BlindVerify)
                .map(|s| s.decision);
            match (st.pending, sugg, c.kind) {
                (_, _, ReviewKind::Notice) => (Decision::Acknowledge, true),
                (Some(p), s, _) => (p, Some(p) == s),
                (None, Some(s), _) => (s, true),
                (None, None, kind) => {
                    drop(st);
                    self.hint(if kind == ReviewKind::Identity {
                        "Choose a candidate (1–3), N (not on roster), or type the student number"
                    } else {
                        "Choose what is marked first (blind verify shows no suggestion)"
                    });
                    return;
                }
            }
        };
        if self.reason_missing(decision) {
            // acknowledging a notice that needs a reason keeps a probable mis-key's key
            self.hint(if decision == Decision::Acknowledge {
                "Keeping the key needs a reason and a note: choose a reason first"
            } else {
                "This overrides the suggestion: choose a reason first"
            });
            return;
        }
        if let Some(reason) = self.note_missing() {
            self.hint(note_hint(&reason));
            return;
        }
        let note = self.ui().global::<s::ReviewVM>().get_note().to_string();
        self.act(ReviewAction::Resolve {
            decision,
            accepted_suggestion,
            note,
        });
    }

    fn apply_group(&self) {
        let decision = {
            let st = self.st.borrow();
            let Some(c) = st.current.as_ref() else { return };
            if c.kind != ReviewKind::Mark || !c.group.allowed {
                let reason = c.group.reason.clone();
                drop(st);
                self.hint(reason);
                return;
            }
            st.pending.or(c.suggestion.as_ref().map(|s| s.decision))
        };
        if let Some(decision) = decision {
            if self.reason_missing(decision) {
                self.hint("This overrides the suggestion: choose a reason first");
                return;
            }
            if let Some(reason) = self.note_missing() {
                self.hint(note_hint(&reason));
                return;
            }
            self.act(ReviewAction::ApplyToGroup { decision });
        }
    }

    fn act(&self, action: ReviewAction) {
        let (exam, item, label, labels) = {
            let st = self.st.borrow();
            let (Some(exam), Some(c)) = (st.exam.clone(), st.current.as_ref()) else {
                return;
            };
            let label = if c.question > 0 {
                format!("Q{:02} ({})", c.question, c.serial)
            } else {
                format!("{} {}", c.code, c.serial)
            };
            let labels: Vec<String> = c.bubbles.iter().map(|b| b.label.clone()).collect();
            (exam, c.id, label, labels)
        };
        let what = match &action {
            ReviewAction::Resolve { decision, .. } => {
                format!("Recorded {label}: {}", decision_word(*decision, &labels))
            }
            ReviewAction::ApplyToGroup { decision } => format!(
                "Applied {} to the group of {label}",
                decision_word(*decision, &labels)
            ),
            ReviewAction::SetStudent { student_id, .. } => {
                format!("Recorded {label}: student {student_id}")
            }
            ReviewAction::Defer => format!("Deferred {label}"),
            ReviewAction::Escalate => format!("Escalated {label} to the instructor"),
            ReviewAction::AddToRescan => format!("Added {label} to the rescan list"),
        };
        let reason = self.st.borrow().reason.clone();
        let result = self
            .backend
            .borrow_mut()
            .apply_with_reason(&exam, item, action, reason);
        match result {
            Ok(out) => {
                let n = out.affected.len();
                self.say(
                    if n > 1 {
                        format!("{what} ({n} items)")
                    } else {
                        what
                    },
                    s::Tone::Success,
                );
                self.ui()
                    .global::<s::ReviewVM>()
                    .set_note(SharedString::new());
                // the next item, and the queue with it (one read of the lane)
                self.select_item(out.next);
                self.refresh_dashboard();
                self.refresh_if_shown(s::Page::Results);
            }
            Err(e) => self.say(e.to_string(), s::Tone::Error),
        }
    }

    fn undo(&self) {
        let Some(exam) = self.exam() else { return };
        let result = self.backend.borrow_mut().undo(&exam);
        match result {
            Ok(Some(id)) => {
                // the re-opened item may sit in another lane, or in none: a question about the
                // key closes when a key given since answers it
                let lane = Lane::ALL.into_iter().find(|&lane| {
                    let q = self.backend.borrow().review_queue(&exam, lane);
                    q.groups.iter().any(|g| g.items.iter().any(|i| i.id == id))
                });
                let said = match lane {
                    Some(_) => "Undone: the item is open again",
                    None => "Undone. The key has changed since, so the question is not open now",
                };
                self.say(said, s::Tone::Info);
                if let Some(lane) = lane {
                    self.st.borrow_mut().lane = lane;
                }
                self.select_item(lane.map(|_| id));
                self.refresh_dashboard();
                self.refresh_if_shown(s::Page::Results);
            }
            Ok(None) => self.say("Nothing to undo", s::Tone::Neutral),
            Err(e) => self.say(e.to_string(), s::Tone::Error),
        }
    }

    // -------------------------------------------------------------------------- setup edits

    fn setup_row(&self, row: usize) -> Option<(ExamId, b::ExamSetup, u32)> {
        let exam = self.exam()?;
        let setup = self.backend.borrow().exam_setup(&exam)?;
        let q = setup.mapping.get(row)?.question;
        Some((exam, setup, q))
    }

    fn cycle_key(&self, row: usize, version: usize) {
        let Some((exam, setup, q)) = self.setup_row(row) else {
            return;
        };
        let options = &setup.template.option_labels;
        let cur = setup
            .keys
            .get(version)
            .and_then(|k| k.answers.get(row))
            .cloned()
            .unwrap_or_default();
        let next = match options.iter().position(|o| *o == cur) {
            Some(i) => options[(i + 1) % options.len()].clone(),
            None => options.first().cloned().unwrap_or_default(),
        };
        let r = self.backend.borrow_mut().set_key(&exam, version, q, &next);
        let v = setup
            .keys
            .get(version)
            .map(|k| k.version.clone())
            .unwrap_or_default();
        self.after_setup_edit(
            r,
            &format!("Q{q:02} version {v} key"),
            format!("Key Q{q:02} version {v}: {next}"),
        );
    }

    fn set_key(&self, row: usize, version: usize, text: &str) {
        let Some((exam, setup, q)) = self.setup_row(row) else {
            return;
        };
        let v = setup
            .keys
            .get(version)
            .map(|k| k.version.clone())
            .unwrap_or_default();
        // Tab from a row's last weight reaches the next row's key cells: a weight typed there
        // (a digit, a decimal point) is never a key change, unless the options are digits
        let options = &setup.template.option_labels;
        let digits = options
            .iter()
            .all(|o| o.chars().all(|c| c.is_ascii_digit()));
        let weightlike =
            text.chars().all(|c| c == '.' || c == ',') || keymap::digit(text).is_some();
        if !text.is_empty() && weightlike && !digits {
            self.say(
                format!(
                    "Q{q:02} version {v} key: digits type weights, in the weight cells; type a \
                     key letter ({}) here",
                    match (options.first(), options.last()) {
                        (Some(a), Some(z)) => format!("{a}–{z}"),
                        _ => "a letter".into(),
                    }
                ),
                s::Tone::Warning,
            );
            return;
        }
        // typed key letters follow the label set; Arabic letters map by position (§20.2)
        let answer = if text.is_empty() {
            String::new()
        } else {
            match keymap::option_for(text, setup.template.option_labels.len()) {
                Some(i) => setup.template.option_labels[i as usize].clone(),
                None => text.to_uppercase(),
            }
        };
        // the answer the cell holds, typed again or held down, is no key change: it only takes
        // back the entry refused before it
        let holds = setup
            .keys
            .get(version)
            .and_then(|k| k.answers.get(row))
            .map_or("", String::as_str);
        if answer == holds {
            self.ui()
                .global::<s::SetupVM>()
                .set_error(SharedString::new());
            return;
        }
        let r = self
            .backend
            .borrow_mut()
            .set_key(&exam, version, q, &answer);
        self.after_setup_edit(
            r,
            &format!("Q{q:02} version {v} key"),
            format!(
                "Key Q{q:02} version {v}: {}",
                if answer.is_empty() {
                    "cleared"
                } else {
                    &answer
                }
            ),
        );
    }

    /// Saves the weight of a cell. The selection is left as it is: it follows the focus
    /// ([`Self::select_cell`]), which may already be on the next cell (Tab, or a click
    /// elsewhere, commits the cell it leaves).
    fn set_weight(&self, row: usize, clo: usize, text: &str) {
        let Some((exam, setup, q)) = self.setup_row(row) else {
            return;
        };
        let r = match parse_weight(text) {
            Ok(w) => self
                .backend
                .borrow_mut()
                .set_mapping_weight(&exam, q, clo, w),
            Err(e) => Err(b::BackendError::Invalid(e)),
        };
        let code = setup
            .clos
            .get(clo)
            .map(|c| c.code.clone())
            .unwrap_or_default();
        self.after_setup_edit(
            r,
            &format!("Q{q:02} × {code}"),
            format!(
                "Weight Q{q:02} × {code}: {}",
                if text.trim().is_empty() {
                    "cleared"
                } else {
                    text.trim()
                }
            ),
        );
    }

    /// Approves the imported CLO mapping rows (an audited approval by the signed-in principal).
    fn approve_mappings(&self) {
        let Some(exam) = self.exam() else { return };
        let r = self.backend.borrow_mut().approve_mappings(&exam);
        match r {
            Ok(what) => {
                // a mapping cell's refusal is older than the approval
                self.ui()
                    .global::<s::SetupVM>()
                    .set_error(SharedString::new());
                self.say(what, s::Tone::Success);
                self.refresh_setup();
                self.refresh_if_shown(s::Page::Outcomes);
                self.refresh_dashboard();
            }
            Err(e) => self.say(e.to_string(), tone_of(&e)),
        }
    }

    /// Replaces the CLOs and mapping from the typed CLO file.
    fn replace_clos(&self, path: &str) {
        let Some(exam) = self.exam() else { return };
        let path = self.path_in(PickTarget::SetupClo, path).unwrap_or_default();
        let r = self.backend.borrow_mut().replace_clos(&exam, &path);
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match r {
            Ok(what) => {
                su.set_clo_path(ss(""));
                su.set_clo_error(SharedString::new());
                // a mapping cell's refusal is the replaced mapping's
                su.set_error(SharedString::new());
                self.say(what, s::Tone::Success);
                self.refresh_setup();
                self.refresh_if_shown(s::Page::Outcomes);
                self.refresh_dashboard();
            }
            Err(e) => {
                su.set_clo_error(ss(e.to_string()));
                self.say(e.to_string(), tone_of(&e));
            }
        }
    }

    fn set_note(&self, row: usize, clo: usize, text: &str) {
        let Some((exam, setup, q)) = self.setup_row(row) else {
            return;
        };
        let r = self
            .backend
            .borrow_mut()
            .set_mapping_note(&exam, q, clo, text);
        let code = setup
            .clos
            .get(clo)
            .map(|c| c.code.clone())
            .unwrap_or_default();
        self.after_setup_edit(
            r,
            &format!("Q{q:02} × {code}"),
            format!("Note saved for Q{q:02} × {code}"),
        );
    }

    /// Says how the edit of `cell` ("Q01 × CLO2", "Q01 version A key") went. A refusal starts
    /// with the cell, on the cell editor's line too: by then Tab, or a click elsewhere, may have
    /// the selection on another cell.
    fn after_setup_edit(&self, r: Result<(), b::BackendError>, cell: &str, ok: String) {
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        match r {
            Ok(()) => {
                su.set_error(SharedString::new());
                self.say(ok, s::Tone::Success);
            }
            Err(e) => {
                let said = format!("{cell}: {e}");
                su.set_error(ss(&said));
                self.say(said, s::Tone::Error);
            }
        }
        self.refresh_setup();
        self.refresh_dashboard();
    }

    // -------------------------------------------------------------------------- refresh: chrome + exams

    fn refresh_dashboard(&self) {
        let ui = self.ui();
        let d = self.backend.borrow().dashboard();
        let app = ui.global::<s::App>();
        app.set_user_name(ss(&d.user.name));
        app.set_user_role(ss(&d.user.role));
        app.set_user_initials(ss(&d.user.initials));
        // the configuration of the exam on show, not of the one opened first
        let engine = self.backend.borrow().engine_line_for(self.exam().as_ref());
        app.set_engine(ss(&engine));
        app.set_workspace(ss(&d.workspace));
        // Settings names the exams folder whole, as it names the folder of Mizan's own data
        let ws = self.backend.borrow().workspace_dir();
        app.set_workspace_path(ss(ws.as_deref().map(folder_text).unwrap_or_default()));
        app.set_data_note(ss(&d.data_note));
        let data = self.backend.borrow().data_dir();
        app.set_data_folder(ss(data_folder_text(data.as_deref())));
        app.set_demo(self.backend.borrow().is_demo());

        let ex = ui.global::<s::ExamsVM>();
        ex.set_can_create(self.backend.borrow().can_create_exam());
        ex.set_can_open_workspace(self.backend.borrow().can_open_workspace());
        ex.set_unreadable(ss(self
            .backend
            .borrow()
            .unreadable_exams()
            .unwrap_or_default()));
        app.set_has_workspace(self.backend.borrow().workspace_dir().is_some());
        ex.set_new_note(ss(format!(
            "Give the scans: every value is proposed from them and the files you add, with where \
             it came from. What the card shows is what is graded, into a new folder of {}.",
            if d.workspace.is_empty() {
                "the exams folder"
            } else {
                d.workspace.as_str()
            }
        )));
        // a run that started or ended changes why Grade exam waits
        self.refresh_card();
        // a change since the run's exports were written makes them older
        self.refresh_notice_text();
        ex.set_term_label(ss(join(&[&d.term.label, &d.term.gregorian], " · ")));
        ex.set_sheets_week(ss(thousands(d.stats.sheets_this_week)));
        // a caption in colour only when there is something to count
        if d.stats.sheets_today > 0 {
            ex.set_sheets_today(ss(format!("+{} today", thousands(d.stats.sheets_today))));
            ex.set_sheets_today_tone(s::Tone::Success);
        } else {
            ex.set_sheets_today(ss("none today"));
            ex.set_sheets_today_tone(s::Tone::Neutral);
        }
        ex.set_open_exceptions(ss(thousands(d.stats.open_exceptions)));
        if d.stats.open_errors > 0 {
            ex.set_open_errors(ss(format!("{} ERROR or BLOCKER", d.stats.open_errors)));
            ex.set_open_errors_tone(s::Tone::Error);
        } else {
            ex.set_open_errors(ss("no ERROR or BLOCKER"));
            ex.set_open_errors_tone(s::Tone::Neutral);
        }
        match d.stats.median_review_secs {
            Some(m) => {
                ex.set_median_review(ss(format!("{m:.1}")));
                ex.set_median_caption(ss("Marks lane, this week"));
            }
            None => {
                ex.set_median_review(ss("–"));
                ex.set_median_caption(ss("review times are not recorded yet"));
            }
        }
        ex.set_throughput(ss(d
            .stats
            .throughput_pages_per_sec
            .map_or("–".to_string(), |t| format!("{t:.0}"))));
        ex.set_throughput_caption(ss(if d.stats.throughput_pages_per_sec.is_some() {
            "latest grading run"
        } else {
            "no grading run yet"
        }));

        let statuses = [
            ("All", None),
            ("Setup", Some(b::ExamStatus::Setup)),
            ("Scanning", Some(b::ExamStatus::Scanning)),
            ("In review", Some(b::ExamStatus::InReview)),
            ("Ready to release", Some(b::ExamStatus::Ready)),
            ("Released", Some(b::ExamStatus::Released)),
        ];
        ex.set_filters(sync(
            ex.get_filters(),
            statuses
                .iter()
                .map(|(label, st)| s::FilterChip {
                    label: ss(label),
                    count: d
                        .exams
                        .iter()
                        .filter(|e| st.is_none_or(|x| e.status == x))
                        .count() as i32,
                })
                .collect(),
        ));
        let (filter, current, drawer_open, search) = {
            let st = self.st.borrow();
            (
                st.exam_filter,
                st.exam.clone(),
                st.drawer_open,
                st.exam_search.clone(),
            )
        };
        ex.set_filter(filter as i32);
        ex.set_search_applied(ss(&search));
        let wanted = statuses.get(filter).and_then(|x| x.1);
        // the search: course code, titles or assessment containing it ("cs211" finds "CS 211"),
        // spelt as names are matched: hamza forms, ى and ي, ة and ه, Arabic-Indic digits alike
        let squash = |t: &str| omr_app::normalize_name(t).replace(' ', "");
        let needle = squash(&search);
        let found = |e: &b::ExamSummary| {
            needle.is_empty()
                || [
                    &e.course_code,
                    &e.course_title,
                    &e.course_title_ar,
                    &e.assessment,
                ]
                .iter()
                .any(|f| squash(f).contains(&needle))
        };
        let shown: Vec<&b::ExamSummary> = d
            .exams
            .iter()
            .filter(|e| wanted.is_none_or(|w| e.status == w) && found(e))
            .collect();
        let rows: Vec<s::ExamRow> = shown
            .iter()
            .map(|e| {
                let progress = if e.sheets_expected == 0 {
                    0.0
                } else {
                    e.sheets_scanned as f32 / e.sheets_expected as f32
                };
                let c = e.open_exceptions;
                s::ExamRow {
                    id: ss(&e.id.0),
                    code: ss(&e.course_code),
                    title: ss(&e.course_title),
                    title_ar: ss(&e.course_title_ar),
                    assessment: ss(&e.assessment),
                    date: ss(&e.date),
                    date_hijri: ss(&e.date_hijri),
                    term: ss(&e.term.label),
                    forms: model(e.versions.iter().map(ss).collect()),
                    scanned: ss(thousands(e.sheets_scanned)),
                    expected: ss(thousands(e.sheets_expected)),
                    progress,
                    progress_tone: if progress >= 1.0 {
                        s::Tone::Success
                    } else if e.status == b::ExamStatus::Setup {
                        s::Tone::Neutral
                    } else {
                        s::Tone::Warning
                    },
                    info: c.info as i32,
                    warn: c.warn as i32,
                    error: c.error as i32,
                    blocker: c.blocker as i32,
                    status: ss(e.status.label()),
                    status_tone: status_tone(e.status),
                    label: ss(format!(
                        "{} {}, {}, {}, {} of {} sheets, {} open exceptions",
                        e.course_code,
                        e.course_title,
                        e.assessment,
                        e.status.label(),
                        e.sheets_scanned,
                        e.sheets_expected,
                        c.total()
                    )),
                }
            })
            .collect();
        let selected = current
            .as_ref()
            .and_then(|id| shown.iter().position(|e| &e.id == id))
            .map_or(-1, |i| i as i32);
        self.st.borrow_mut().exam_rows = shown.iter().map(|e| e.id.clone()).collect();
        ex.set_rows(sync_with(ex.get_rows(), rows, |o, n| {
            adopt(&o.forms, &mut n.forms)
        }));
        ex.set_selected(selected);

        let cur = current
            .as_ref()
            .and_then(|id| d.exams.iter().find(|e| &e.id == id));
        ex.set_drawer_open(drawer_open && cur.is_some());
        app.set_has_exam(cur.is_some());
        if let Some(e) = cur {
            app.set_course(ss(join(&[&e.course_code, &e.course_title], " ")));
            app.set_assessment(ss(&e.assessment));
            app.set_term(ss(&e.term.label));
            app.set_term_gregorian(ss(&e.term.gregorian));
            let open = e.open_exceptions;
            let q = self.backend.borrow().review_queue(&e.id, Lane::Marks);
            let review_open: u32 = q.lanes.iter().map(|l| l.open).sum();
            app.set_review_open(review_open as i32);
            // A key read from key sheets that waits for its confirmation holds the exam: it
            // counts as a blocker, but nothing in Review lifts it (Setup does).
            let hold = self.backend.borrow().hold(&e.id);
            let blocking = open.blocking().saturating_sub(u32::from(hold.is_some()));
            // a no-break space keeps each figure on the line of its word
            let plural = |n: u32, one: &str, many: &str| {
                format!("{n}\u{a0}{}", if n == 1 { one } else { many })
            };
            let (title, text, t) = match (e.status, &hold) {
                (s, Some(why)) if s != b::ExamStatus::Released => (
                    "Key waits for confirmation".to_string(),
                    if review_open > 0 {
                        format!(
                            "{why}. {} open in Review as well.",
                            plural(review_open, "item is", "items are")
                        )
                    } else {
                        format!("{why}.")
                    },
                    b::Tone::Warning,
                ),
                (b::ExamStatus::InReview, _) if blocking > 0 => (
                    "Review required".to_string(),
                    {
                        let errors =
                            plural(blocking, "ERROR exception blocks", "ERROR exceptions block");
                        // the warnings are named only when some are open
                        if open.warn == 0 {
                            format!("{errors} release.")
                        } else {
                            format!(
                                "{errors} release, and {} a look.",
                                plural(open.warn, "warning needs", "warnings need"),
                            )
                        }
                    },
                    b::Tone::Warning,
                ),
                (b::ExamStatus::InReview, _) => (
                    "Review in progress".into(),
                    "Only warnings remain open.".into(),
                    b::Tone::Warning,
                ),
                (b::ExamStatus::Scanning, _) => (
                    "Scanning in progress".into(),
                    format!(
                        "{} of {} sheets recognised; exceptions reach the review queue as they appear.",
                        thousands(e.sheets_scanned),
                        thousands(e.sheets_expected)
                    ),
                    b::Tone::Info,
                ),
                (b::ExamStatus::Ready, _) => (
                    "Ready to release".into(),
                    "No ERROR exceptions are open. Release is a deliberate act of the instructor."
                        .into(),
                    b::Tone::Success,
                ),
                // a second person signs a later change only where the two-person rule is on
                (b::ExamStatus::Released, _) if q.two_person_rule => (
                    "Released".into(),
                    "Results were released; later changes need four-eyes approval.".into(),
                    b::Tone::Success,
                ),
                (b::ExamStatus::Released, _) => (
                    "Released".into(),
                    "Results were released. A later change (a review decision, a key change, \
                     added scans) supersedes the release; release again then."
                        .into(),
                    b::Tone::Success,
                ),
                // nothing stored yet, a new exam whose grading failed included
                (b::ExamStatus::Setup, _) => (
                    "Not graded".into(),
                    "No sheets yet.".into(),
                    b::Tone::Neutral,
                ),
            };
            ex.set_drawer(s::ExamDrawer {
                code: ss(&e.course_code),
                title: ss(&e.course_title),
                title_ar: ss(&e.course_title_ar),
                assessment: ss(&e.assessment),
                status: ss(e.status.label()),
                status_tone: status_tone(e.status),
                callout_title: ss(title),
                callout_text: ss(text),
                callout_tone: tone(t),
                review_label: ss(format!("Continue review ({review_open})")),
                can_review: review_open > 0,
                to_setup: hold.is_some() && e.status != b::ExamStatus::Released,
                key_status: ss(&e.key_status),
                key_ok: e.key_ok,
                mapped: e.mapped_items as i32,
                mapped_word: ss(if e.mapping_approval {
                    "approved"
                } else {
                    "mapped"
                }),
                total: e.total_items as i32,
                roster: ss(if e.roster_count == 0 {
                    "No roster".to_string()
                } else {
                    format!("{} students", thousands(e.roster_count))
                }),
                sections: ss(or_dash(e.sections.join(", "))),
                last_scan: ss(or_dash(&e.last_scan)),
                batch_id: ss(or_dash(&e.batch_id)),
                term: ss(join(&[&e.term.label, &e.term.gregorian], " · ")),
                term_ar: ss(&e.term.label_ar),
            });
        } else {
            // no exam open (an empty folder, none chosen yet): nothing of a previous exam stays
            app.set_course(SharedString::new());
            app.set_assessment(SharedString::new());
            app.set_term(SharedString::new());
            app.set_term_gregorian(SharedString::new());
            app.set_review_open(0);
            ex.set_drawer(s::ExamDrawer::default());
        }
    }

    fn lane_total(&self, exam: &ExamId) -> u32 {
        self.backend
            .borrow()
            .review_queue(exam, Lane::Marks)
            .lanes
            .iter()
            .map(|l| l.open)
            .sum()
    }

    // -------------------------------------------------------------------------- refresh: setup

    fn refresh_setup(&self) {
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        let setup = self
            .exam()
            .and_then(|e| self.backend.borrow().exam_setup(&e));
        su.set_available(setup.is_some());
        let Some(setup) = setup else {
            // nothing of a previous exam stays (the top bar shows the key tag and the steps)
            su.set_empty_text(ss(self.why_closed()));
            su.set_has_keysheets(false);
            su.set_ks_open(false);
            su.set_has_roster(false);
            su.set_can_set_roster(false);
            su.set_roster_open(false);
            su.set_roster_status(SharedString::new());
            su.set_key_status(SharedString::new());
            su.set_key_published(false);
            su.set_can_replace_key(false);
            su.set_can_read_keysheets(false);
            su.set_mappings_proposed(0);
            su.set_template_id(SharedString::new());
            su.set_template_kind(SharedString::new());
            su.set_mapping_mode(SharedString::new());
            su.set_template(model(Vec::new()));
            su.set_versions(model(Vec::new()));
            su.set_options(model(Vec::new()));
            su.set_clos(model(Vec::new()));
            su.set_rows(model(Vec::new()));
            su.set_lints(model(Vec::new()));
            return;
        };
        su.set_mappings_proposed(setup.mappings_proposed as i32);
        let t = &setup.template;
        su.set_template_id(ss(&t.id));
        su.set_template_kind(ss(match t.kind {
            b::TemplateKind::Legacy => format!("Legacy form · {}", t.name),
            b::TemplateKind::Generated => format!("Generated · {}", t.name),
        }));
        let labels = match t.label_set {
            b::LabelSet::Latin => "Latin labels",
            b::LabelSet::Arabic => "Arabic labels",
            b::LabelSet::Numeric => "numeric labels",
        };
        let kv = |l: &str, v: String| s::KV {
            label: ss(l),
            value: ss(v),
            tone: s::Tone::Neutral,
        };
        su.set_template(sync(
            su.get_template(),
            vec![
                kv(
                    "Questions",
                    format!("{} of {} printed", t.questions, t.capacity),
                ),
                kv(
                    "Options",
                    format!(
                        "{}–{} · {labels}",
                        t.option_labels.first().cloned().unwrap_or_default(),
                        t.option_labels.last().cloned().unwrap_or_default()
                    ),
                ),
                kv("Versions", t.versions.join(", ")),
                kv("Cancel mode", t.cancel_mode.label().into()),
                kv("Resolution", format!("{} dpi", t.dpi)),
                kv("Page identity", t.page_identity.clone()),
                kv("Digest", t.digest.trim_start_matches("sha384 ").to_string()),
            ],
        ));
        su.set_versions(sync(
            su.get_versions(),
            setup.keys.iter().map(|k| ss(&k.version)).collect(),
        ));
        su.set_options(sync(
            su.get_options(),
            t.option_labels.iter().map(ss).collect(),
        ));
        su.set_has_roster(setup.roster_students > 0);
        su.set_can_set_roster(self.backend.borrow().can_set_roster(&setup.exam));
        su.set_roster_status(ss(if setup.roster_students == 0 {
            "No roster: students are identified by the number they bubbled, and there is no \
             Blackboard upload"
                .to_string()
        } else {
            format!(
                "Roster: {} students; a new roster replaces it",
                thousands(setup.roster_students)
            )
        }));
        su.set_key_status(ss(&setup.key_status));
        su.set_key_published(setup.key_published);
        su.set_can_replace_key(self.backend.borrow().can_replace_key(&setup.exam));
        su.set_mapping_mode(ss(match setup.mapping_mode {
            b::MappingMode::Split => "Split mode: each row's weights sum to 1",
            b::MappingMode::Full => "Full mode: each mapped CLO counts the item at its weight",
        }));
        let total_points: f64 = setup
            .mapping
            .iter()
            .map(|r| r.points)
            .sum::<f64>()
            .max(1e-9);
        su.set_clos(sync(
            su.get_clos(),
            setup
                .clos
                .iter()
                .enumerate()
                .map(|(ci, c)| {
                    let weight = |r: &b::MappingRow| r.cells.get(ci).and_then(|c| c.weight);
                    let evidence: f64 = setup
                        .mapping
                        .iter()
                        .map(|r| weight(r).unwrap_or(0.0) * r.points)
                        .sum();
                    let items = setup.mapping.iter().filter(|r| weight(r).is_some()).count();
                    let share = (evidence / total_points) as f32;
                    s::CloHead {
                        code: ss(&c.code),
                        domain: ss(c.domain.letter()),
                        title: ss(&c.title),
                        title_ar: ss(&c.title_ar),
                        plo: ss(&c.plo),
                        share,
                        share_text: ss(format!("{:.0} %", share * 100.0)),
                        items: items as i32,
                    }
                })
                .collect(),
        ));
        let (sel_row, sel_col) = {
            let mut st = self.st.borrow_mut();
            st.sel_row = st.sel_row.min(setup.mapping.len().saturating_sub(1));
            st.sel_col = st.sel_col.min(setup.clos.len().saturating_sub(1));
            (st.sel_row, st.sel_col)
        };
        let rows: Vec<s::MapRow> = setup
            .mapping
            .iter()
            .enumerate()
            .map(|(ri, r)| {
                let sum: f64 = r.cells.iter().filter_map(|c| c.weight).sum();
                let any = r.cells.iter().any(|c| c.weight.is_some());
                let sum_ok = match setup.mapping_mode {
                    b::MappingMode::Split => !any || (sum - 1.0).abs() < 1e-9,
                    b::MappingMode::Full => true,
                };
                let label = format!("Q{:02}", r.question);
                s::MapRow {
                    q: r.question as i32,
                    label: ss(&label),
                    keys: model(
                        setup
                            .keys
                            .iter()
                            .map(|k| ss(k.answers.get(ri).cloned().unwrap_or_default()))
                            .collect(),
                    ),
                    points: ss(fmt_weight(Some(r.points))),
                    cells: model(
                        r.cells
                            .iter()
                            .enumerate()
                            .map(|(ci, c)| s::MapCell {
                                text: ss(fmt_weight(c.weight)),
                                weight: c.weight.unwrap_or(0.0) as f32,
                                mapped: c.weight.is_some(),
                                has_note: !c.note.is_empty(),
                                selected: ri == sel_row && ci == sel_col,
                                label: ss(format!(
                                    "{label} {} weight",
                                    setup.clos.get(ci).map_or("", |c| c.code.as_str())
                                )),
                            })
                            .collect(),
                    ),
                    sum: ss(if any {
                        fmt_weight(Some(sum))
                    } else {
                        "–".into()
                    }),
                    sum_ok,
                    status: ss(match r.status {
                        b::MappingStatus::Draft => "draft",
                        b::MappingStatus::Proposed => "proposed",
                        b::MappingStatus::Approved => "approved",
                        b::MappingStatus::InUse => "in use",
                    }),
                    status_tone: match r.status {
                        b::MappingStatus::Draft => s::Tone::Neutral,
                        b::MappingStatus::Proposed => s::Tone::Accent,
                        b::MappingStatus::Approved => s::Tone::Success,
                        b::MappingStatus::InUse => s::Tone::Primary,
                    },
                }
            })
            .collect();
        su.set_rows(sync_with(su.get_rows(), rows, |o, n| {
            adopt(&o.keys, &mut n.keys);
            adopt(&o.cells, &mut n.cells);
        }));
        su.set_lints(sync(
            su.get_lints(),
            setup
                .lints
                .iter()
                .map(|l| s::LintRow {
                    code: ss(&l.code),
                    severity: severity(l.severity),
                    message: ss(&l.message),
                })
                .collect(),
        ));
        show_selected_cell(&su, &setup, sel_row, sel_col);
        su.set_ks_option_labels(sync(
            su.get_ks_option_labels(),
            t.option_labels.iter().map(ss).collect(),
        ));
        self.refresh_keysheets();
    }

    /// Moves the matrix selection to the cell (`row`, `col`). A cell that takes focus calls this,
    /// so only the two cells' marks and the cell editor change: rebuilding the rows would destroy
    /// the text input that has just taken the focus.
    pub fn select_cell(&self, row: usize, col: usize) {
        let before = {
            let mut st = self.st.borrow_mut();
            let before = (st.sel_row, st.sel_col);
            st.sel_row = row;
            st.sel_col = col;
            before
        };
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        let rows = su.get_rows();
        let mark = |(r, c): (usize, usize), on: bool| {
            let Some(cells) = rows.row_data(r).map(|x| x.cells) else {
                return;
            };
            if let Some(mut cell) = cells.row_data(c)
                && cell.selected != on
            {
                cell.selected = on;
                cells.set_row_data(c, cell);
            }
        };
        mark(before, false);
        mark((row, col), true);
        let setup = self
            .exam()
            .and_then(|e| self.backend.borrow().exam_setup(&e));
        if let Some(setup) = setup {
            show_selected_cell(&su, &setup, row, col);
        }
    }

    /// The key read from key sheets (§10.1), as the instructor checks and confirms it: one
    /// version at a time, each row's scan beside what it gives the key, the rows that wait for
    /// a decision highlighted with what to do.
    fn refresh_keysheets(&self) {
        let ui = self.ui();
        let su = ui.global::<s::SetupVM>();
        let exam = self.exam();
        su.set_can_read_keysheets(
            exam.as_ref()
                .is_some_and(|e| self.backend.borrow().can_replace_key(e)),
        );
        let sum = exam
            .as_ref()
            .and_then(|e| self.backend.borrow().key_sheets(e));
        su.set_has_keysheets(sum.is_some());
        let Some(sum) = sum else {
            su.set_ks_open(false);
            return;
        };
        // the key sheets of a held exam (or files just read) are what Setup is about until
        // confirmed: shown on their own the first time the exam is
        if (sum.pending || sum.preview) && self.st.borrow().ks_seen != exam {
            self.st.borrow_mut().ks_seen = exam.clone();
            su.set_ks_open(true);
        }
        let vi = {
            let mut st = self.st.borrow_mut();
            st.ks_version = st.ks_version.min(sum.versions.len().saturating_sub(1));
            st.ks_version
        };
        let picks = self.st.borrow().ks_picks.clone();
        su.set_ks_source(ss(&sum.source));
        su.set_ks_preview(sum.preview);
        su.set_ks_pending(sum.pending);
        su.set_ks_consequence(ss(&sum.consequence));
        let undecided = |v: &b::KeySheetVersion| {
            v.rows
                .iter()
                .filter(|r| r.status.open() && !picks.contains_key(&(v.form, r.question)))
                .count()
        };
        su.set_ks_versions(sync(
            su.get_ks_versions(),
            sum.versions
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let state = if v.confirmed.is_some() {
                        "confirmed".to_string()
                    } else {
                        match undecided(v) {
                            0 => "ready to confirm".to_string(),
                            1 => "1 to decide".to_string(),
                            n => format!("{n} to decide"),
                        }
                    };
                    s::KsVersion {
                        label: ss(format!("Version {} · {state}", v.version)),
                        open: undecided(v) as i32,
                        confirmed: v.confirmed.is_some(),
                        selected: i == vi,
                        a11y: ss(format!("Key sheets version {}, {state}", v.version)),
                    }
                })
                .collect(),
        ));
        su.set_ks_version(vi as i32);
        let mut notes: Vec<SharedString> = sum
            .other_versions
            .iter()
            .map(|(v, from)| {
                ss(if sum.preview {
                    format!("Version {v}: no key sheet among these files; {from}")
                } else {
                    format!("Version {v}: no key sheet; its key comes from {from}")
                })
            })
            .collect();
        notes.extend(sum.notes.iter().map(ss));
        su.set_ks_notes(sync(su.get_ks_notes(), notes));
        let scan_row = |k: &b::KeySheetScan| s::KsScan {
            label: ss(&k.label),
            origin: ss(&k.origin),
            id_read: ss(&k.id_read),
            version: ss(&k.version),
            registration: ss(&k.registration),
            refusal: ss(k.refusal.as_deref().unwrap_or("")),
        };
        let Some(v) = sum.versions.get(vi) else {
            // no usable key sheet: only the refusals and what to do
            su.set_ks_version_title(ss("No key read"));
            su.set_ks_version_status(ss(
                "No key sheet gives a key: see why beside each sheet, rescan it, or replace the \
                 key from a key file",
            ));
            su.set_ks_rows(sync(su.get_ks_rows(), Vec::new()));
            su.set_ks_crops(sync(su.get_ks_crops(), Vec::new()));
            su.set_ks_scans(sync(
                su.get_ks_scans(),
                sum.unusable.iter().map(scan_row).collect(),
            ));
            su.set_ks_confirm_label(ss("Confirm"));
            su.set_ks_can_confirm(false);
            su.set_ks_can_confirm_all(false);
            su.set_ks_confirmed(false);
            return;
        };
        su.set_ks_version_letter(ss(&v.version));
        su.set_ks_scans(sync(
            su.get_ks_scans(),
            v.sheets
                .iter()
                .chain(sum.unusable.iter())
                .map(scan_row)
                .collect(),
        ));
        let left = undecided(v);
        let decided_here = v
            .rows
            .iter()
            .filter(|r| picks.contains_key(&(v.form, r.question)))
            .count();
        su.set_ks_version_title(ss(format!(
            "Version {} · {} questions",
            v.version,
            v.rows.len()
        )));
        su.set_ks_version_status(ss(match (&v.confirmed, left) {
            (Some(by), _) => format!("Confirmed: {by}"),
            (None, 0) if decided_here > 0 => format!(
                "Every row read or decided ({decided_here} by you): check them against the \
                 sheet, then confirm"
            ),
            (None, 0) => {
                "Every row read clearly: check them against the sheet, then confirm".to_string()
            }
            (None, 1) => "1 highlighted row needs your decision before you confirm".to_string(),
            (None, n) => format!("{n} highlighted rows need your decision before you confirm"),
        }));
        su.set_ks_confirmed(v.confirmed.is_some());
        su.set_ks_confirm_label(ss(format!("Confirm version {}", v.version)));
        su.set_ks_can_confirm(v.confirmed.is_none() && left == 0);
        let waiting: Vec<&b::KeySheetVersion> = sum
            .versions
            .iter()
            .filter(|x| x.confirmed.is_none())
            .collect();
        su.set_ks_can_confirm_all(
            sum.versions.len() > 1
                && !waiting.is_empty()
                && waiting.iter().all(|x| undecided(x) == 0),
        );
        let labels: Vec<String> = su
            .get_ks_option_labels()
            .iter()
            .map(|l| l.to_string())
            .collect();
        let letter = |o: u8| {
            labels
                .get(usize::from(o))
                .cloned()
                .unwrap_or_else(|| char::from(b'A' + o).to_string())
        };
        su.set_ks_rows(sync(
            su.get_ks_rows(),
            v.rows
                .iter()
                .map(|r| {
                    let pick = picks
                        .get(&(v.form, r.question))
                        .cloned()
                        .unwrap_or_default();
                    let marked = if r.status == b::KeyRowStatus::MultiMark && r.marked.len() > 1 {
                        r.marked
                            .iter()
                            .map(|&o| letter(o))
                            .collect::<Vec<_>>()
                            .join("|")
                    } else {
                        String::new()
                    };
                    let tone = match r.status {
                        b::KeyRowStatus::Read => s::Tone::Success,
                        b::KeyRowStatus::Decided => s::Tone::Accent,
                        b::KeyRowStatus::Blank | b::KeyRowStatus::Disagree => s::Tone::Error,
                        _ => s::Tone::Warning,
                    };
                    let gives = if r.status.open() {
                        if pick.is_empty() {
                            "needs your decision".to_string()
                        } else {
                            format!("your answer {pick}, recorded when you confirm")
                        }
                    } else if r.answer.is_empty() {
                        "gives no key entry".to_string()
                    } else {
                        format!("key {}", r.answer)
                    };
                    s::KsRow {
                        q: ss(format!("Q{:02}", r.question)),
                        read: ss(&r.read),
                        answer: ss(if r.answer.is_empty() {
                            "—"
                        } else {
                            &r.answer
                        }),
                        status: ss(r.status.label()),
                        status_tone: tone,
                        open: r.status.open(),
                        highlight: r.status != b::KeyRowStatus::Read,
                        pick: ss(&pick),
                        marked: ss(&marked),
                        detail: ss(&r.detail),
                        key_now: ss(r.key_file.as_ref().map_or(String::new(), |k| {
                            format!("exam's key now: {}", if k.is_empty() { "–" } else { k })
                        })),
                        has_crop: r.crop.is_some(),
                        label: ss(format!(
                            "Question {} version {}: the sheet reads {}, {}, {gives}",
                            r.question,
                            v.version,
                            r.read,
                            r.status.label()
                        )),
                    }
                })
                .collect(),
        ));
        let blank = blank_sheet();
        su.set_ks_crops(sync(
            su.get_ks_crops(),
            v.rows
                .iter()
                .map(|r| r.crop.as_ref().map_or_else(|| blank.clone(), image))
                .collect(),
        ));
    }

    // -------------------------------------------------------------------------- refresh: scan

    fn refresh_scan(&self) {
        let ui = self.ui();
        let sc = ui.global::<s::ScanVM>();
        let exam = self.exam();
        let p = exam
            .as_ref()
            .and_then(|e| self.backend.borrow().batch_progress(e));
        sc.set_available(p.is_some());
        sc.set_review_open(exam.as_ref().map_or(0, |e| self.lane_total(e) as i32));
        let cancel = exam
            .as_ref()
            .and_then(|e| self.backend.borrow().can_cancel(e));
        sc.set_can_cancel(cancel.is_some());
        sc.set_cancel_roster(cancel == Some(b::RunKind::RosterMatch));
        if cancel.is_none() {
            sc.set_cancel_confirm(false);
        }
        let Some(p) = p else {
            // nothing of a previous exam's batch stays (the top bar shows its label, its Pause
            // and Stop, the status bar its engine and state)
            sc.set_empty_text(ss(self.why_closed()));
            sc.set_batch_label(SharedString::new());
            sc.set_source(SharedString::new());
            sc.set_device(SharedString::new());
            sc.set_running(false);
            sc.set_state_text(ss("Idle"));
            sc.set_state_tone(s::Tone::Neutral);
            sc.set_pausable(false);
            sc.set_can_add(false);
            sc.set_add_open(false);
            sc.set_add_note(SharedString::new());
            sc.set_engine(SharedString::new());
            sc.set_workers(0);
            sc.set_stages(model(Vec::new()));
            sc.set_codes(model(Vec::new()));
            sc.set_codes_more(0);
            sc.set_thumbs(model(Vec::new()));
            sc.set_thumb_images(model(Vec::new()));
            sc.set_key_sheet_count(0);
            sc.set_recon(model(Vec::new()));
            sc.set_recon_code(SharedString::new());
            sc.set_activity(model(Vec::new()));
            return;
        };
        let total = p.pages_total.max(1);
        sc.set_batch_label(ss(&p.batch_label));
        sc.set_source(ss(&p.source));
        sc.set_device(ss(&p.device));
        sc.set_running(p.running());
        // a run that stopped reads as stopped, never as finished
        let (state, state_tone) = match p.state {
            b::BatchState::Running => ("Recognising", s::Tone::Info),
            b::BatchState::Paused => ("Paused", s::Tone::Warning),
            b::BatchState::Failed => ("Failed", s::Tone::Error),
            b::BatchState::Cancelled => ("Cancelled", s::Tone::Neutral),
            b::BatchState::Complete => ("Idle", s::Tone::Neutral),
        };
        sc.set_state_text(ss(state));
        sc.set_state_tone(state_tone);
        sc.set_pps(p.pages_per_sec as f32);
        sc.set_pps_max(p.max_pages_per_sec as f32);
        sc.set_pps_floor(p.floor_pages_per_sec as f32);
        sc.set_pps_text(ss(format!("{:.0}", p.pages_per_sec)));
        // a caption wraps in a narrow tile: a no-break space (U+00A0) keeps each figure on the
        // line of the word or sign it goes with ("0 refused", "77 %", "AR 0.6", "< 3 s")
        match p.pages {
            // a stored batch: the pages read, of the pages found (a blank back is no page read)
            Some(t) => {
                sc.set_pages_value(ss(thousands(t.read)));
                let duplicates = match t.duplicates {
                    0 => String::new(),
                    1 => ", 1\u{a0}duplicate".to_string(),
                    n => format!(", {}\u{a0}duplicates", thousands(n)),
                };
                sc.set_pages_caption(ss(format!(
                    "of {}\u{a0}found · {}\u{a0}blank, {}\u{a0}refused{duplicates}",
                    thousands(t.found),
                    thousands(t.blank),
                    thousands(t.refused)
                )));
            }
            None => {
                sc.set_pages_value(ss(thousands(p.pages_done)));
                sc.set_pages_caption(ss(format!(
                    "of {} · {:.0}\u{a0}%",
                    thousands(p.pages_total),
                    100.0 * p.pages_done as f64 / total as f64
                )));
            }
        }
        // what is not known yet (no question read, no page done, no rate) reads "–", never a
        // value the batch has not reached
        sc.set_auto_value(ss(p
            .auto_accepted
            .map_or("–".to_string(), |a| format!("{:.1}", a * 100.0))));
        sc.set_auto_caption(ss(p
            .abstention_rate
            .map_or("questions · AR\u{a0}–".to_string(), |ar| {
                format!("questions · AR\u{a0}{:.1}\u{a0}%", ar * 100.0)
            })));
        sc.set_first_value(ss(p
            .first_result
            .map_or("–".to_string(), |f| format!("{:.1}", f.as_secs_f64()))));
        sc.set_first_caption(ss("target <\u{a0}3\u{a0}s"));
        // the time counts from the start, reading the inputs included: over 3 s is a warning
        sc.set_first_tone(match p.first_result {
            Some(f) if f.as_secs_f64() < 3.0 => s::Tone::Success,
            Some(_) => s::Tone::Warning,
            None => s::Tone::Neutral,
        });
        // a stopped run has no time left
        let stopped = matches!(p.state, b::BatchState::Failed | b::BatchState::Cancelled);
        sc.set_remaining_value(ss(match p.remaining {
            Some(r) if !stopped => {
                let secs = r.as_secs();
                format!("{}:{:02}", secs / 60, secs % 60)
            }
            _ => "–".to_string(),
        }));
        let waiting = p.queued + p.in_flight;
        sc.set_remaining_caption(ss(match p.state {
            b::BatchState::Complete => "batch complete".to_string(),
            b::BatchState::Failed => "the run failed: the log below says why".to_string(),
            b::BatchState::Cancelled => "the run was cancelled".to_string(),
            b::BatchState::Paused => format!("paused · {}\u{a0}pages wait", thousands(waiting)),
            b::BatchState::Running if p.pages_total == 0 => "reading inputs".to_string(),
            b::BatchState::Running if waiting > 0 => {
                format!("time left · {}\u{a0}pages queued", thousands(waiting))
            }
            b::BatchState::Running if !p.stage.is_empty() => p.stage.clone(),
            b::BatchState::Running => "finishing".to_string(),
        }));
        sc.set_done_frac(p.pages_done as f32 / total as f32);
        sc.set_flight_frac(p.in_flight as f32 / total as f32);
        sc.set_stages(sync(
            sc.get_stages(),
            p.stages
                .iter()
                .map(|st| s::KV {
                    label: ss(&st.stage),
                    value: ss(thousands(st.count)),
                    // the pages that could not be graded
                    tone: if st.stage == "Not graded" && st.count > 0 {
                        s::Tone::Warning
                    } else {
                        s::Tone::Neutral
                    },
                })
                .collect(),
        ));
        let max = p
            .exceptions
            .iter()
            .map(|c| c.count)
            .max()
            .unwrap_or(1)
            .max(1);
        // Worst codes first (the backend sorts by severity, then count). Seven rows fit the column
        // at 1280 × 800; a longer list shows six and counts the rest (they are in the queue).
        const CODE_ROWS: usize = 7;
        let shown = if p.exceptions.len() > CODE_ROWS {
            CODE_ROWS - 1
        } else {
            p.exceptions.len()
        };
        sc.set_codes_more((p.exceptions.len() - shown) as i32);
        sc.set_codes(sync(
            sc.get_codes(),
            p.exceptions
                .iter()
                .take(shown)
                .map(|c| s::CodeBar {
                    code: ss(&c.code),
                    title: ss(&c.title),
                    severity: severity(c.severity),
                    count: c.count as i32,
                    frac: c.count as f32 / max as f32,
                })
                .collect(),
        ));
        let thumbs: Vec<s::Thumb> = p
            .thumbnails
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (state, code, sev, word) = match &t.state {
                    b::ThumbState::Auto => (
                        0,
                        String::new(),
                        b::Severity::Info,
                        "auto-accepted".to_string(),
                    ),
                    b::ThumbState::Review { code, severity } => {
                        (1, code.clone(), *severity, format!("needs review, {code}"))
                    }
                    b::ThumbState::Rejected { code, severity } => {
                        (2, code.clone(), *severity, format!("rejected, {code}"))
                    }
                    b::ThumbState::Reading => {
                        (3, String::new(), b::Severity::Info, "reading".into())
                    }
                    b::ThumbState::Queued => (4, String::new(), b::Severity::Info, "queued".into()),
                    // the instructor's key sheet: never a student (§10.1)
                    b::ThumbState::KeySheet {
                        version,
                        confirmed,
                        refused,
                    } => (
                        if *refused { 6 } else { 5 },
                        if version.is_empty() {
                            "KEY".to_string()
                        } else {
                            format!("KEY {version}")
                        },
                        if *refused {
                            b::Severity::Error
                        } else {
                            b::Severity::Info
                        },
                        format!(
                            "{}not a student, {}",
                            if version.is_empty() {
                                String::new()
                            } else {
                                format!("version {version}, ")
                            },
                            if *refused {
                                "gives no key: open Setup for why"
                            } else if *confirmed {
                                "its key is confirmed"
                            } else {
                                "its key waits for your confirmation in Setup"
                            }
                        ),
                    ),
                };
                let is_key = matches!(t.state, b::ThumbState::KeySheet { .. });
                s::Thumb {
                    serial: ss(&t.serial),
                    state,
                    code: ss(code),
                    severity: severity(sev),
                    variant: i as i32,
                    item: t.item.and_then(|id| i32::try_from(id.0).ok()).unwrap_or(-1),
                    label: ss(if is_key {
                        format!("Key sheet {}, {word}", t.serial)
                    } else {
                        format!("Sheet {}, {word}", t.serial)
                    }),
                }
            })
            .collect();
        sc.set_thumbs(sync(sc.get_thumbs(), thumbs));
        let blank = blank_sheet();
        sc.set_thumb_images(sync(
            sc.get_thumb_images(),
            p.thumbnails
                .iter()
                .map(|t| t.image.as_ref().map_or_else(|| blank.clone(), image))
                .collect(),
        ));
        // sheets, not exception items: a sheet with three open items is one sheet to review
        sc.set_rejected_count(ss(thousands(p.sheets.rejected)));
        sc.set_review_count(ss(thousands(p.sheets.review)));
        sc.set_auto_count(ss(thousands(p.sheets.auto)));
        sc.set_key_sheet_count(p.sheets.key_sheets as i32);
        sc.set_pausable(p.pausable);
        sc.set_can_add(p.append.allowed && !p.running());
        sc.set_add_note(ss(&p.append.note));
        sc.set_recon(sync(
            sc.get_recon(),
            p.reconciliation
                .iter()
                .map(|r| s::KV {
                    label: ss(&r.label),
                    value: ss(&r.value),
                    tone: tone(r.tone),
                })
                .collect(),
        ));
        match &p.reconciliation_code {
            Some((code, sev)) => {
                sc.set_recon_code(ss(code));
                sc.set_recon_severity(severity(*sev));
            }
            None => sc.set_recon_code(SharedString::new()),
        }
        sc.set_activity(sync(sc.get_activity(), p.activity.iter().map(ss).collect()));
        sc.set_engine(ss(&p.engine));
        sc.set_workers(p.workers as i32);
    }

    // -------------------------------------------------------------------------- refresh: review

    fn refresh_review(&self) {
        let ui = self.ui();
        let rv = ui.global::<s::ReviewVM>();
        let Some(exam) = self.exam() else {
            // no exam: no lanes, no queue and no item (nothing of a previous exam stays)
            rv.set_lanes(model(Vec::new()));
            rv.set_queue(model(Vec::new()));
            rv.set_resolved(0);
            rv.set_total(0);
            rv.set_median(SharedString::new());
            rv.set_audit_head(SharedString::new());
            rv.set_two_person(false);
            rv.set_empty_title(SharedString::new());
            rv.set_empty_text(SharedString::new());
            rv.set_other_lanes(sync(rv.get_other_lanes(), Vec::new()));
            ui.global::<s::App>().set_review_open(0);
            {
                let mut st = self.st.borrow_mut();
                st.order.clear();
                st.queue_ids.clear();
                st.item = None;
                st.current = None;
            }
            self.push_item();
            return;
        };
        let lane = self.st.borrow().lane;
        let q = self.backend.borrow().review_queue(&exam, lane);
        self.st.borrow_mut().lanes = q.lanes.iter().map(|l| l.lane).collect();
        rv.set_lanes(sync(
            rv.get_lanes(),
            q.lanes
                .iter()
                .map(|l| s::LaneChip {
                    label: ss(l.lane.label()),
                    count: l.open as i32,
                    selected: l.lane == lane,
                })
                .collect(),
        ));
        rv.set_resolved(q.resolved as i32);
        rv.set_total(q.total as i32);
        rv.set_median(ss(q
            .median_secs_per_item
            .map_or("median time not recorded".to_string(), |m| {
                format!("median {m:.1} seconds an item")
            })));
        rv.set_audit_head(ss(&q.audit_head));
        rv.set_two_person(q.two_person_rule);
        ui.global::<s::App>()
            .set_review_open(q.lanes.iter().map(|l| l.open).sum::<u32>() as i32);

        let (current, collapsed) = {
            let st = self.st.borrow();
            (st.item, st.collapsed.clone())
        };
        let mut entries = Vec::new();
        let mut order = Vec::new();
        let mut queue_ids = Vec::new();
        let mut selected_row = -1;
        for g in &q.groups {
            let expanded = !collapsed.contains(&g.code);
            entries.push(s::QueueEntry {
                header: true,
                code: ss(&g.code),
                title: ss(&g.title),
                severity: severity(g.severity),
                count: g.items.len() as i32,
                expanded,
                ..Default::default()
            });
            // the item on show in a folded group is where its header is
            if !expanded && g.items.iter().any(|it| Some(it.id) == current) {
                selected_row = entries.len() as i32 - 1;
            }
            for it in &g.items {
                order.push(it.id);
                if !expanded {
                    continue;
                }
                let selected = Some(it.id) == current;
                if selected {
                    selected_row = entries.len() as i32;
                }
                let blind = it.kind == ReviewKind::BlindVerify;
                let detail = id_caps(&it.detail);
                queue_ids.push(it.id);
                entries.push(s::QueueEntry {
                    header: false,
                    code: ss(&g.code),
                    severity: severity(it.severity),
                    id: queue_ids.len() as i32 - 1,
                    label: ss(&it.label),
                    detail: ss(&detail),
                    serial: ss(match it.kind {
                        ReviewKind::Mark | ReviewKind::BlindVerify => {
                            format!("Booklet {}", it.serial)
                        }
                        _ => g.code.clone(),
                    }),
                    // the sparkline of a blind item stays empty, whatever the backend sent
                    fills: model(if blind { Vec::new() } else { it.fills.clone() }),
                    selected,
                    blind,
                    deferred: it.deferred,
                    a11y: ss(format!(
                        "{}{}, {}{}{}",
                        it.label,
                        if it.question > 0 {
                            format!(" {detail}, booklet {}", it.serial)
                        } else {
                            format!(", {detail}")
                        },
                        g.code,
                        if blind { ", blind verify" } else { "" },
                        if it.deferred { ", deferred" } else { "" }
                    )),
                    ..Default::default()
                });
            }
        }
        rv.set_queue(sync_with(rv.get_queue(), entries, |o, n| {
            adopt(&o.fills, &mut n.fills)
        }));
        rv.set_selected_row(selected_row);
        match &q.unavailable {
            Some(why) => {
                rv.set_empty_title(ss("No review queue"));
                rv.set_empty_text(ss(why));
                rv.set_other_lanes(sync(rv.get_other_lanes(), Vec::new()));
            }
            None => {
                rv.set_empty_title(ss("Lane clear"));
                rv.set_empty_text(ss(format!("No open items in the {} lane", lane.label())));
                // a cleared lane leads on to the other lanes with open items (as indices of
                // their chips)
                let others: Vec<i32> = if q.groups.is_empty() {
                    q.lanes
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.lane != lane && c.open > 0)
                        .map(|(i, _)| i as i32)
                        .collect()
                } else {
                    Vec::new()
                };
                rv.set_other_lanes(sync(rv.get_other_lanes(), others));
            }
        }
        {
            let mut st = self.st.borrow_mut();
            st.order = order;
            st.queue_ids = queue_ids;
            // a closed exam (an added batch being graded, a failed grading) has no item to
            // decide: the canvas says why, and the item IDs change when the project reloads
            if q.unavailable.is_some() {
                st.item = None;
                st.current = None;
                st.pending = None;
                st.reason = None;
            }
        }
        self.push_item();
    }

    /// Pushes the current item and the reviewer's pending choice into the decision frame.
    fn push_item(&self) {
        let ui = self.ui();
        let rv = ui.global::<s::ReviewVM>();
        let st = self.st.borrow();
        rv.set_overlay(st.overlay);
        rv.set_show_all(st.show_all);
        // an item kept with no original shows its registered crop, overlays and all
        rv.set_registered(
            st.registered || st.current.as_ref().is_some_and(|c| c.original.is_none()),
        );
        rv.set_zoom(st.zoom);
        rv.set_help_open(st.help);
        let Some(c) = st.current.as_ref() else {
            // nothing of the last item stays (its crop, a previous exam's booklet even)
            rv.set_has_item(false);
            rv.set_item_key(SharedString::new());
            rv.set_code(SharedString::new());
            rv.set_code_title(SharedString::new());
            rv.set_sub_reason(SharedString::new());
            rv.set_caption(SharedString::new());
            rv.set_question_label(SharedString::new());
            rv.set_crop(Image::default());
            rv.set_original(Image::default());
            rv.set_has_original(false);
            rv.set_has_overlays(false);
            rv.set_bubbles(model(Vec::new()));
            rv.set_fill_bars(model(Vec::new()));
            rv.set_other_fills(model(Vec::new()));
            rv.set_other_caption(SharedString::new());
            rv.set_contact(model(Vec::new()));
            rv.set_candidates(model(Vec::new()));
            rv.set_summary(SharedString::new());
            rv.set_help_text(SharedString::new());
            rv.set_reason_needed(false);
            rv.set_note_required(false);
            return;
        };
        rv.set_has_item(true);
        // item ids are the exam's own: the exam is in the key, so another exam's item with the
        // same id is a new item too
        let exam = st
            .exam
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        rv.set_item_key(ss(format!("{exam}/{}", c.id)));
        let (remedy, demo, duplicates) = {
            let b = self.backend.borrow();
            (b.remedy(&c.code), b.is_demo(), b.records_duplicates())
        };
        // every help ends where the keys are all listed, its shortcut as the system writes it
        let settings = platform::shortcut(st.platform, &[Modifier::Ctrl], ShortcutKey::Comma);
        rv.set_help_text(ss(format!(
            "{} Every key is listed in Settings ({settings}).",
            help_for(
                &c.code,
                &c.code_title,
                remedy.as_deref(),
                c.original.is_some(),
                demo,
            )
        )));
        // an item with no scan (an exam-level notice): no paper, view chips or rescan
        rv.set_has_scan(c.has_scan);
        let kind = match c.kind {
            // a form item is decided in the mark frame: its options are the version bubbles
            ReviewKind::Mark | ReviewKind::Form => 0,
            ReviewKind::BlindVerify => 1,
            ReviewKind::Identity => 2,
            ReviewKind::Notice => 3,
        };
        rv.set_kind(kind);
        rv.set_version_item(c.kind == ReviewKind::Form);
        // an item with no scan, a blind item and a notice show no overlays, so Space has none to
        // toggle there (its key is refused there too)
        rv.set_has_overlays(
            c.has_scan && !matches!(c.kind, ReviewKind::BlindVerify | ReviewKind::Notice),
        );
        rv.set_code(ss(&c.code));
        rv.set_code_title(ss(&c.code_title));
        rv.set_sub_reason(ss(&c.sub_reason));
        rv.set_severity(severity(c.severity));
        // without a separate original the crop is the scan itself, overlays projected onto it
        let view = match (c.original.is_some(), st.registered) {
            (false, _) => "scan",
            (true, true) => "registered",
            (true, false) => "original scan",
        };
        rv.set_caption(ss(match c.kind {
            ReviewKind::Mark | ReviewKind::BlindVerify => format!(
                "Question {} · Version {} · booklet {} · page {} · {view}, {} dpi",
                c.question, c.form, c.serial, c.page, c.dpi
            ),
            ReviewKind::Form => format!(
                "Version bubbles · booklet {} · page {} · {view}, {} dpi",
                c.serial, c.page, c.dpi
            ),
            ReviewKind::Identity => format!(
                "Booklet {} · student number grid · {view}, {} dpi",
                c.serial, c.dpi
            ),
            ReviewKind::Notice => format!("{} · {}", c.code, c.code_title),
        }));
        rv.set_question_label(ss(if c.kind == ReviewKind::Form {
            "Version".to_string()
        } else {
            format!("Question {}", c.question)
        }));
        rv.set_crop(image(&c.crop));
        rv.set_crop_w(c.crop.width as f32);
        rv.set_crop_h(c.crop.height as f32);
        match &c.original {
            Some(o) => {
                rv.set_original(image(o));
                rv.set_has_original(true);
            }
            None => rv.set_has_original(false),
        }
        let labels: Vec<String> = c.bubbles.iter().map(|b| b.label.clone()).collect();
        // Blind verify (§13.4): the engine's reading is withheld. The shell masks it too, so a
        // backend that sends fills by mistake still cannot leak them into the frame.
        let blind = c.kind == ReviewKind::BlindVerify;
        let bubble = |b: &b::BubbleView| {
            let (fill, state) = if blind {
                (0.0, b::MarkState::Blank)
            } else {
                (b.fill, b.state)
            };
            s::BubbleVM {
                label: ss(&b.label),
                x: b.cx,
                y: b.cy,
                r: b.r,
                fill,
                fill_text: if blind {
                    SharedString::new()
                } else {
                    ss(format!("{fill:.2}"))
                },
                mark: mark(state),
                overlay: !blind && (state != b::MarkState::Blank || st.show_all),
            }
        };
        rv.set_bubbles(sync(
            rv.get_bubbles(),
            c.bubbles.iter().map(bubble).collect(),
        ));
        rv.set_fill_bars(sync(
            rv.get_fill_bars(),
            if matches!(c.kind, ReviewKind::Mark | ReviewKind::Form) {
                c.bubbles.iter().map(bubble).collect()
            } else {
                Vec::new()
            },
        ));
        rv.set_threshold(c.threshold);
        rv.set_threshold_text(ss(format!(
            "Threshold {:.2} · hysteresis band {:.2}–{:.2}",
            c.threshold, c.band.0, c.band.1
        )));
        rv.set_band_lo(c.band.0);
        rv.set_band_hi(c.band.1);
        // blind: no suggestion reaches the frame, whatever the backend sent (§13.4)
        let shown = c.suggestion.as_ref().filter(|_| !blind);
        let sugg = shown.map(|s| s.decision);
        rv.set_has_suggestion(shown.is_some());
        if let Some(sg) = shown {
            rv.set_suggestion_letter(ss(decision_word(sg.decision, &labels)));
            rv.set_suggestion_word(ss(decision_word(sg.decision, &labels)));
            rv.set_suggestion_source(ss(match &sg.source {
                b::SuggestionSource::Engine => "Engine suggestion".to_string(),
                b::SuggestionSource::Reviewer(_) => "Decided before".to_string(),
                b::SuggestionSource::Rule(r) => format!("Rule suggestion · {r}"),
                b::SuggestionSource::Ai { model } => format!("AI suggestion · {model}"),
            }));
            let detail = match (c.kind, sg.decision) {
                _ if let b::SuggestionSource::Reviewer(Some(now)) = &sg.source => {
                    format!("This run reads {now}")
                }
                (ReviewKind::Identity, Decision::Candidate(i)) => c
                    .identity
                    .as_ref()
                    .and_then(|e| e.candidates.get(i as usize))
                    .map(|cd| identity_detail(i as usize + 1, cd))
                    .unwrap_or_default(),
                (ReviewKind::Identity, d) => {
                    format!("{} · posterior {:.2}", decision_word(d, &labels), sg.fill)
                }
                // a form is inferred from the answers, not read from a fill
                (ReviewKind::Form, _) => {
                    format!("Likelihood margin {:.1} nats", sg.margin)
                }
                (_, Decision::Option(_)) => {
                    format!("Filled {:.2} · margin {:.2}", sg.fill, sg.margin)
                }
                _ => format!("Top fill {:.2} · margin {:.2}", sg.fill, sg.margin),
            };
            // a name in Arabic letters is drawn in the Arabic face: the faces of names and codes
            // have none
            rv.set_suggestion_arabic(detail.chars().any(arabic_letter));
            rv.set_suggestion_detail(ss(detail));
            rv.set_suggestion_tag(ss(join(
                &[&c.code, &id_caps(&c.sub_reason.replace('_', " "))],
                " · ",
            )));
        }
        let pending = st.pending;
        let mut options: Vec<s::ChipVM> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| s::ChipVM {
                label: ss(l),
                key: ss(l),
                suggested: sugg == Some(Decision::Option(i as u8)),
                selected: pending == Some(Decision::Option(i as u8)),
            })
            .collect();
        // the pane's column holds five chips a row: options six to ten take a row of their own
        let more = options.split_off(options.len().min(5));
        rv.set_options(sync(rv.get_options(), options));
        rv.set_options_more(sync(rv.get_options_more(), more));
        rv.set_arabic_labels(labels.iter().any(|l| l.chars().any(arabic_letter)));
        // a Ctrl shortcut as the window's system writes it ("⌘M" on a Mac)
        let ctrl =
            |letter| platform::shortcut(st.platform, &[Modifier::Ctrl], ShortcutKey::Char(letter));
        let specials: Vec<(Decision, &str, String)> = match c.kind {
            ReviewKind::Identity if duplicates => vec![
                (Decision::NotOnRoster, "Not on roster", "N".into()),
                (Decision::Duplicate, "Duplicate", "D".into()),
            ],
            // a real exam records no duplicate: a chip it could only refuse is not offered
            ReviewKind::Identity => vec![(Decision::NotOnRoster, "Not on roster", "N".into())],
            // a booklet has exactly one form: only a version letter decides it
            ReviewKind::Form => Vec::new(),
            _ => vec![
                (Decision::Blank, "Blank", "Bksp".into()),
                (Decision::Multi, "Multi", ctrl('M')),
                (Decision::Unreadable, "Unreadable", ctrl('U')),
            ],
        };
        rv.set_specials(sync(
            rv.get_specials(),
            specials
                .into_iter()
                .map(|(d, l, k)| s::ChipVM {
                    label: ss(l),
                    key: ss(k),
                    suggested: sugg == Some(d),
                    selected: pending == Some(d),
                })
                .collect(),
        ));
        if let Some(ev) = &c.identity {
            rv.set_read_id(ss(&ev.read_id));
            rv.set_boxes_read(ss(&ev.boxes_read));
            rv.set_hypothesis(ss(&ev.hypothesis));
            rv.set_neighbours(sync(
                rv.get_neighbours(),
                ev.neighbours.iter().map(ss).collect(),
            ));
            rv.set_candidates(sync_with(
                rv.get_candidates(),
                ev.candidates
                    .iter()
                    .take(3)
                    .enumerate()
                    .map(|(i, cd)| s::Candidate {
                        rank: i as i32 + 1,
                        name: ss(candidate_names(cd).0),
                        // a name that mixes Latin and Arabic letters stays here, and is drawn in
                        // the Arabic face, which has both
                        name_arabic: candidate_names(cd).0.chars().any(arabic_letter),
                        name_ar: ss(candidate_names(cd).1),
                        student_id: ss(&cd.student_id),
                        national_id: ss(&cd.national_id_masked),
                        meta: ss(candidate_meta(cd)),
                        description: ss(candidate_description(cd)),
                        posterior: ss(format!("{:.2}", cd.posterior)),
                        channels: model(
                            cd.channels
                                .iter()
                                .map(|ch| s::KV {
                                    label: ss(&ch.channel),
                                    value: ss(&ch.detail),
                                    tone: if ch.agrees {
                                        s::Tone::Success
                                    } else {
                                        s::Tone::Error
                                    },
                                })
                                .collect(),
                        ),
                        suggested: sugg == Some(Decision::Candidate(i as u8)),
                        selected: pending == Some(Decision::Candidate(i as u8)),
                    })
                    .collect(),
                |o, n| adopt(&o.channels, &mut n.channels),
            ));
        } else {
            rv.set_candidates(sync(rv.get_candidates(), Vec::new()));
        }
        if let Some(n) = &c.notice {
            rv.set_notice_headline(ss(&n.headline));
            rv.set_notice_lines(sync(
                rv.get_notice_lines(),
                n.lines
                    .iter()
                    .map(|(l, v)| s::KV {
                        label: ss(l),
                        value: ss(v),
                        tone: s::Tone::Neutral,
                    })
                    .collect(),
            ));
            rv.set_notice_consequence(ss(&n.consequence));
        }
        rv.set_other_fills(sync(
            rv.get_other_fills(),
            if blind {
                Vec::new()
            } else {
                c.other_fills.clone()
            },
        ));
        rv.set_other_caption(ss(format!(
            "Typical full fill {:.2} · {} answered",
            c.typical_full_fill, c.answered
        )));
        rv.set_summary(ss(&c.summary));
        // an override needs a reason (§13.4, the canonical codes of §14.4): the family's first
        // codes and OTHER, the chosen one, and a last chip that lists every code on offer
        let typed = st.typed_student.as_deref();
        let needs = match typed {
            Some(id) => st
                .exam
                .as_ref()
                .is_some_and(|e| self.backend.borrow().needs_reason_for_student(e, c.id, id)),
            // a notice is committed as Acknowledge, which keeping the key of a probable mis-key
            // is: it needs a reason (and a note) before the button commits it
            None => if c.kind == ReviewKind::Notice {
                Some(Decision::Acknowledge)
            } else {
                pending
            }
            .is_some_and(|p| {
                st.exam
                    .as_ref()
                    .is_some_and(|e| self.backend.borrow().needs_reason(e, c.id, p))
            }),
        };
        let mut codes: Vec<String> = if st.reasons_all {
            c.reasons.clone()
        } else {
            let mut v: Vec<String> = c.reasons.iter().take(FIRST_REASONS).cloned().collect();
            for extra in ["OTHER"].into_iter().chain(st.reason.as_deref()) {
                if c.reasons.iter().any(|r| r == extra) && !v.iter().any(|r| r == extra) {
                    v.push(extra.to_string());
                }
            }
            v
        };
        let hidden = c.reasons.len().saturating_sub(codes.len());
        if st.reasons_all || hidden > 0 {
            codes.push(MORE_REASONS.into());
        }
        rv.set_reason_needed(needs && !c.reasons.is_empty());
        rv.set_reasons(sync(
            rv.get_reasons(),
            codes
                .iter()
                .map(|code| {
                    if code == MORE_REASONS {
                        s::ChipVM {
                            label: ss(if st.reasons_all {
                                "Fewer reasons".to_string()
                            } else {
                                format!("{hidden} more reasons…")
                            }),
                            key: ss("more"),
                            suggested: false,
                            selected: false,
                        }
                    } else {
                        s::ChipVM {
                            label: ss(reason_words(code)),
                            key: SharedString::new(),
                            suggested: false,
                            selected: st.reason.as_deref() == Some(code.as_str()),
                        }
                    }
                })
                .collect(),
        ));
        rv.set_note_required(
            needs
                && st
                    .reason
                    .as_ref()
                    .is_some_and(|r| c.reasons_needing_note.contains(r)),
        );
        let reason_given = st.reason.is_some();
        rv.set_typed_student(ss(typed.unwrap_or("")));
        // Accept names the answer it records: the one chosen, else the suggestion (a blind
        // item has none)
        let (label, enabled) = match (c.kind, pending.or(sugg)) {
            _ if needs && !reason_given => ("Choose a reason".to_string(), false),
            (ReviewKind::Identity, _) if typed.is_some() => (
                format!("Accept student {}", typed.unwrap_or_default()),
                true,
            ),
            (ReviewKind::Notice, _) => ("Acknowledge".to_string(), true),
            (ReviewKind::Identity, None) => ("Choose a candidate".into(), false),
            (_, None) => ("Choose what is marked".to_string(), false),
            (_, Some(d)) => (format!("Accept {}", decision_word(d, &labels)), true),
        };
        rv.set_accept_label(ss(label));
        rv.set_accept_enabled(enabled);
        rv.set_group_label(ss(format!("Apply to group · {}", c.group.size)));
        rv.set_group_enabled(c.group.allowed && c.kind == ReviewKind::Mark);
        rv.set_group_reason(ss(&c.group.reason));
        // contact sheet: every open member of the group, so batch confirm is an informed act
        let mut tiles = Vec::new();
        let mut contact_ids = Vec::new();
        if c.kind == ReviewKind::Mark
            && c.group.members.len() >= 2
            && let Some(exam) = st.exam.as_ref()
        {
            for &m in c.group.members.iter().take(6) {
                if let Some(it) = self.backend.borrow().review_item(exam, m) {
                    contact_ids.push(m);
                    tiles.push(s::ContactTile {
                        image: image(&it.crop),
                        id: contact_ids.len() as i32 - 1,
                        serial: ss(format!("Booklet {}", it.serial)),
                        current: m == c.id,
                        label: ss(format!(
                            "Open booklet {} in the group{}",
                            it.serial,
                            if m == c.id { ", current" } else { "" }
                        )),
                    });
                }
            }
        }
        // the title counts the whole group, which Apply to group confirms; the caption says how
        // many of its crops the sheet shows
        let (n, shown) = (c.group.members.len(), tiles.len());
        rv.set_contact_total(n as i32);
        rv.set_contact_caption(ss(format!(
            "{n} open items look alike: same problem, question and suggestion, and a similar \
             fill{}",
            if n > shown {
                format!(". The first {shown} are shown")
            } else {
                String::new()
            }
        )));
        rv.set_contact(sync(rv.get_contact(), tiles));
        drop(st);
        let mut st = self.st.borrow_mut();
        st.contact_ids = contact_ids;
        st.reason_codes = codes;
    }

    // -------------------------------------------------------------------------- refresh: results

    /// Selects the item row of question `q` ("" none), with its place in the rows.
    fn select_item_row(rs: &s::ResultsVM, q: SharedString) {
        let at = rs
            .get_items()
            .iter()
            .position(|r| !q.is_empty() && r.q == q);
        rs.set_selected_index(at.map_or(-1, |i| i as i32));
        rs.set_selected_q(q);
    }

    fn refresh_results(&self) {
        let ui = self.ui();
        let rs = ui.global::<s::ResultsVM>();
        let exam = self.exam();
        let r = exam.as_ref().and_then(|e| self.backend.borrow().results(e));
        rs.set_available(r.is_some());
        let Some(r) = r else {
            // a previous exam's release block is never shown on this one
            rs.set_release_blocked(false);
            rs.set_release_reason(SharedString::new());
            rs.set_released(false);
            // why there is nothing to show, and where to go (a held key, §10.1)
            let closed = exam.as_ref().and_then(|e| self.backend.borrow().closed(e));
            let hold = exam.as_ref().and_then(|e| self.backend.borrow().hold(e));
            match (closed, hold) {
                (Some(why), _) => {
                    rs.set_empty_title(ss("No results yet"));
                    rs.set_empty_text(ss(why));
                    rs.set_empty_to_setup(false);
                }
                (None, Some(why)) => {
                    rs.set_empty_title(ss("Results wait for the key"));
                    rs.set_empty_text(ss(why));
                    rs.set_empty_to_setup(true);
                }
                (None, None) => {
                    rs.set_empty_title(ss("No results yet"));
                    rs.set_empty_text(ss(
                        "Results appear once every sheet of the exam is recognised and scored.",
                    ));
                    rs.set_empty_to_setup(false);
                }
            }
            return;
        };
        let st = &r.stats;
        rs.set_key_label(ss(&r.key_label));
        rs.set_students(ss(thousands(st.students)));
        let present = st.roster.saturating_sub(st.absent);
        rs.set_students_caption(ss(if st.roster == 0 {
            "no roster: absences are unknown".to_string()
        } else if present == st.students {
            format!("of {} on roster · {} absent", st.roster, st.absent)
        } else {
            // a sheet whose student is not on the roster counts in the tile, not here
            format!(
                "{present} of {} on roster · {} absent",
                st.roster, st.absent
            )
        }));
        // no student scored: no mean and no pass rate, never 0.0 % as if each scored nothing
        let scored = st.students > 0;
        rs.set_mean(ss(if scored {
            format!("{:.1}", st.mean_pct)
        } else {
            "–".to_string()
        }));
        rs.set_mean_caption(ss(if scored {
            format!("median {:.0} % · SD {:.1}", st.median_pct, st.sd_pct)
        } else {
            "no student has a score yet".to_string()
        }));
        rs.set_pass_rate(ss(if scored {
            format!("{:.1}", st.pass_rate * 100.0)
        } else {
            "–".to_string()
        }));
        // the lowest passing band of the scale in force (Saudi scale: D, 60 %)
        let lowest_pass = r
            .grades
            .iter()
            .filter(|g| !g.fail)
            .min_by(|a, b| a.lo.total_cmp(&b.lo));
        rs.set_pass_caption(ss(lowest_pass.map_or(String::new(), |g| {
            format!("≥ {:.0} % ({} or better)", g.lo, g.letter)
        })));
        rs.set_alpha(ss(st
            .alpha
            .map_or("–".to_string(), |a| format!("{a:.2}"))));
        rs.set_alpha_caption(ss(match (st.alpha, st.alpha_ci) {
            (Some(_), Some((lo, hi))) => format!("Feldt 95 % CI {lo:.2}–{hi:.2}"),
            (Some(_), None) => "no CI at this N".to_string(),
            (None, _) => "not computable at this N".to_string(),
        }));
        rs.set_sem(ss(st
            .sem_points
            .map_or("–".to_string(), |x| format!("{x:.1}"))));
        rs.set_sem_caption(ss(if st.sem_points.is_some() {
            "±1.96 SEM band at the cut"
        } else {
            "needs α"
        }));
        rs.set_open_errors(ss(st.open_errors.to_string()));
        rs.set_open_caption(ss(if st.open_errors > 0 {
            "ERROR · holds release"
        } else {
            "none open"
        }));
        let max = r.grades.iter().map(|g| g.count).max().unwrap_or(1).max(1);
        rs.set_grades(sync(
            rs.get_grades(),
            r.grades
                .iter()
                .map(|g| s::GradeBar {
                    letter: ss(&g.letter),
                    letter_ar: ss(crate::bidi::isolate(&g.letter_ar)),
                    band: ss(match g.hi {
                        None => format!("≥ {:.0}", g.lo),
                        Some(h) if g.fail => format!("< {h:.0}"),
                        Some(h) => format!("{:.0}–{h:.0}", g.lo),
                    }),
                    count: g.count as i32,
                    frac: g.count as f32 / max as f32,
                    fail: g.fail,
                })
                .collect(),
        ));
        rs.set_statuses(sync(
            rs.get_statuses(),
            r.statuses
                .iter()
                .map(|x| s::StatusBarVM {
                    code: ss(&x.code),
                    label: ss(&x.label),
                    label_ar: ss(&x.label_ar),
                    count: x.count as i32,
                })
                .collect(),
        ));
        rs.set_scale_label(ss(&r.scale_label));
        let hmax = r.histogram.counts.iter().copied().max().unwrap_or(1).max(1);
        rs.set_histogram(sync(
            rs.get_histogram(),
            r.histogram
                .counts
                .iter()
                .map(|&c| c as f32 / hmax as f32)
                .collect(),
        ));
        rs.set_histogram_counts(sync(
            rs.get_histogram_counts(),
            r.histogram.counts.iter().map(|&c| c as i32).collect(),
        ));
        rs.set_pass_mark(r.histogram.pass_mark as f32);
        rs.set_mean_pct(r.histogram.mean as f32);
        rs.set_has_mean(scored);
        rs.set_sem_pct(r.histogram.sem as f32);
        // no student scored: no mean to give or mark (▲), as the MEAN tile says
        let mean = if scored {
            format!("mean {:.1} % (▲)", r.histogram.mean)
        } else {
            "no student has a score yet".to_string()
        };
        rs.set_histogram_caption(ss(format!(
            "N = {} · {:.0} % bins · {mean} · pass mark {:.0} % with ±1.96 SEM",
            st.students, r.histogram.bin_width, r.histogram.pass_mark
        )));
        // the bars' counts in words, one clause a band: "0 to 5 %: 0 students · 5 to 10 %: 2"
        let w = r.histogram.bin_width;
        let edge = |x: f64| {
            if (x - x.round()).abs() < 1e-6 {
                format!("{x:.0}")
            } else {
                format!("{x:.1}")
            }
        };
        rs.set_histogram_description(ss(r
            .histogram
            .counts
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                let count = match (i, n) {
                    (0, 1) => "1 student".to_string(),
                    (0, _) => format!("{} students", thousands(n)),
                    _ => thousands(n),
                };
                format!(
                    "{} to {} %: {count}",
                    edge(i as f64 * w),
                    edge((i + 1) as f64 * w)
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")));
        // Flagged items first: mis-key and flawed-item flags (ranks 1–4) with high confidence,
        // then those of low confidence "(proposed)", then the informational ones; within each
        // by rank, then stability (§12.2 "sort by rank, then stability"; the backend lists each
        // item's flags in rank order), then by question.
        let share = |f: &b::ItemFlag| match &f.stability {
            b::FlagStability::High { share, .. } | b::FlagStability::Low { share, .. } => {
                share.unwrap_or(1.0)
            }
            _ => 1.0,
        };
        let flag_rank = |it: &b::ItemStats| match it.flags.first() {
            None => (2u8, 0u8, u8::MAX, 0i64),
            Some(f) => (
                u8::from(f.rank > 4),
                u8::from(!f.stable),
                f.rank,
                -((share(f) * 1000.0).round() as i64),
            ),
        };
        let mut items: Vec<&b::ItemStats> = r.items.iter().collect();
        items.sort_by_key(|it| (flag_rank(it), it.question));
        rs.set_items(sync_with(
            rs.get_items(),
            items
                .into_iter()
                .map(|it| {
                    let flag = it.flags.first();
                    let flag_text = flag
                        .map(|f| {
                            let mut t = f.message.clone();
                            if let Some(c) = &f.code {
                                t.push_str(&format!(" · {c}"));
                            }
                            if !f.stable {
                                t.push_str(" (proposed)");
                            }
                            t
                        })
                        .unwrap_or_default();
                    let pct = |s: &Option<f64>| s.map(|x| format!("{:.0} %", x * 100.0));
                    // (cell text, tone, kind, words for the row's label, the line under the
                    // table)
                    let (stab, stab_tone, stab_kind, stab_words, stab_note) =
                        match flag.map(|f| &f.stability) {
                            Some(b::FlagStability::High { share, note }) => (
                                pct(share).unwrap_or_else(|| "high".into()),
                                s::Tone::Success,
                                1,
                                format!("high confidence: {note}"),
                                format!("High confidence: {note}"),
                            ),
                            Some(b::FlagStability::Low { share, note }) => (
                                match pct(share) {
                                    Some(p) => format!("{p} · proposed"),
                                    None => "proposed".into(),
                                },
                                s::Tone::Accent,
                                2,
                                format!("low confidence, proposed: {note}"),
                                format!("Low confidence, proposed: {note}"),
                            ),
                            Some(b::FlagStability::Computing) => (
                                "computing…".into(),
                                s::Tone::Neutral,
                                3,
                                "stability computing".into(),
                                "Stability: computing…".into(),
                            ),
                            _ => (
                                String::new(),
                                s::Tone::Neutral,
                                0,
                                String::new(),
                                String::new(),
                            ),
                        };
                    let q = if it.label.is_empty() {
                        format!("Q{:02}", it.question)
                    } else {
                        it.label.clone()
                    };
                    // what was not computed reads "–", never 0, and in the row's label, which
                    // a screen reader reads out, "not computed"
                    let p = it.p.map_or("–".to_string(), |p| format!("{p:.2}"));
                    let r = it.r_ir.map_or("–".to_string(), |r| signed(r, 2));
                    let band = it.band.map_or("–", |b| b.word());
                    let figures = format!(
                        "p {}, r {}, {}",
                        if it.p.is_some() {
                            p.as_str()
                        } else {
                            "not computed"
                        },
                        if it.r_ir.is_some() {
                            r.as_str()
                        } else {
                            "not computed"
                        },
                        if it.band.is_some() {
                            band
                        } else {
                            "discrimination not computed"
                        },
                    );
                    s::ItemRow {
                        q: ss(&q),
                        p: ss(&p),
                        r: ss(&r),
                        r_ci: ss(it.r_ci.map_or("–".to_string(), |(lo, hi)| {
                            format!("[{}, {}]", signed(lo, 2), signed(hi, 2))
                        })),
                        r_negative: it.r_ir.is_some_and(|r| r < 0.0),
                        steps: it.band.map_or(0, |b| b.steps() as i32),
                        band: ss(band),
                        shares: model(it.option_shares.iter().map(|&x| x as f32).collect()),
                        keyed: it.keyed.map_or(-1, |k| k as i32),
                        flag: ss(&flag_text),
                        // a low-confidence flag is a proposal (gold, DESIGN §3.2), never the
                        // red of an established mis-key
                        flag_tone: flag.map_or(s::Tone::Neutral, |f| {
                            if f.stable {
                                tone(f.tone)
                            } else if f.rank <= 4 {
                                s::Tone::Accent
                            } else {
                                tone(f.tone)
                            }
                        }),
                        has_flag: flag.is_some(),
                        stability: ss(&stab),
                        stability_tone: stab_tone,
                        stability_kind: stab_kind,
                        selected: false,
                        label: ss(format!(
                            "{q}, {figures}{}{}",
                            if flag_text.is_empty() {
                                String::new()
                            } else {
                                format!(", {flag_text}")
                            },
                            if stab_words.is_empty() {
                                String::new()
                            } else {
                                format!(", {stab_words}")
                            }
                        )),
                        flag_full: ss(if flag_text.is_empty() {
                            String::new()
                        } else {
                            format!("{q} · {flag_text}")
                        }),
                        stability_note: ss(&stab_note),
                    }
                })
                .collect(),
            |o, n| adopt(&o.shares, &mut n.shares),
        ));
        // the selected question keeps its row wherever the rows moved
        Self::select_item_row(&rs, rs.get_selected_q());
        rs.set_option_labels(sync(
            rs.get_option_labels(),
            r.option_labels.iter().map(ss).collect(),
        ));
        rs.set_readiness(sync(
            rs.get_readiness(),
            r.readiness
                .iter()
                .map(|c| s::CheckRow {
                    tone: tone(c.tone),
                    text: ss(&c.text),
                    action: ss(&c.action),
                })
                .collect(),
        ));
        rs.set_release_blocked(r.release_blocked.is_some());
        rs.set_release_reason(ss(r.release_blocked.unwrap_or_default()));
        rs.set_released(
            exam.as_ref()
                .is_some_and(|e| self.backend.borrow().released(e)),
        );
        rs.set_can_export(true);
        let older = exam
            .as_ref()
            .is_some_and(|e| self.backend.borrow().exports_state(e) == b::ExportsState::Older);
        // said as a sentence of its own: capitalised
        let note = if older {
            let mut n = OLDER_EXPORTS.to_string();
            n[..1].make_ascii_uppercase();
            n
        } else {
            String::new()
        };
        rs.set_exports_note(ss(note));
        rs.set_blackboard_ready(r.blackboard_blocked.is_none());
        rs.set_blackboard_note(ss(r.blackboard_blocked.unwrap_or_else(|| {
            "Only final results go into the upload (Username = roster student ID, the raw score); \
             students with an open ERROR item are left out, so Blackboard keeps their current \
             value"
                .into()
        })));
    }

    // -------------------------------------------------------------------------- refresh: outcomes

    /// Fills `RemarkVM`: the import of the screen shown (the New-exam form's on Exams, the
    /// current exam's in Setup) and the current exam's parallel run.
    fn refresh_remark(&self) {
        let ui = self.ui();
        let rm = ui.global::<s::RemarkVM>();
        let exam = self.exam();
        let page = ui.global::<s::App>().get_page();
        {
            let be = self.backend.borrow();
            rm.set_can_new(be.can_import_remark(None));
            rm.set_can_setup(exam.as_ref().is_some_and(|e| be.can_import_remark(Some(e))));
            rm.set_can_compare(exam.is_some() && !be.is_demo());
        }
        let st = self.st.borrow();
        // the New-exam form's use of the import
        match (&st.remark_new_using, &st.remark_new) {
            (Some(files), Some(v)) => {
                let objectives: BTreeSet<&str> = v
                    .versions
                    .iter()
                    .flat_map(|x| x.objectives.iter().map(|o| o.code.as_str()))
                    .collect();
                rm.set_new_using(true);
                rm.set_new_using_text(ss(format!(
                    "From the Remark import ({files}): the key with exact points of version{} \
                     {}{} · {} excluded",
                    if v.versions.len() == 1 { "" } else { "s" },
                    v.versions
                        .iter()
                        .map(|x| x.form.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    if objectives.is_empty() {
                        String::new()
                    } else {
                        format!(
                            " · {} as CLO mappings, imported, needs review",
                            plural(objectives.len(), "learning objective")
                        )
                    },
                    plural(v.key_sheets.len(), "key-sheet row")
                )));
            }
            _ => {
                rm.set_new_using(false);
                rm.set_new_using_text(SharedString::new());
            }
        }
        let (context, view) = match page {
            s::Page::Exams => (1, st.remark_new.clone()),
            s::Page::Setup => (
                2,
                st.remark_setup
                    .as_ref()
                    .filter(|(e, _)| Some(e) == exam.as_ref())
                    .map(|(_, v)| v.clone()),
            ),
            _ => (0, None),
        };
        rm.set_context(context);
        if context == 2 && view.is_none() {
            rm.set_setup_open(false);
        }
        self.fill_import(&rm, view.as_ref(), st.remark_version, context);
        let run = st
            .parallel
            .as_ref()
            .filter(|(e, _)| Some(e) == exam.as_ref())
            .map(|(_, v)| v.clone());
        drop(st);
        self.fill_parallel(&rm, run.as_ref());
    }

    fn fill_import(
        &self,
        rm: &s::RemarkVM,
        view: Option<&b::RemarkImportView>,
        version: usize,
        context: i32,
    ) {
        let Some(v) = view else {
            rm.set_has(false);
            rm.set_refused(false);
            rm.set_versions(sync(rm.get_versions(), Vec::new()));
            rm.set_rows(sync(rm.get_rows(), Vec::new()));
            rm.set_facts(sync(rm.get_facts(), Vec::new()));
            rm.set_objectives(sync(rm.get_objectives(), Vec::new()));
            rm.set_key_sheets(sync(rm.get_key_sheets(), Vec::new()));
            rm.set_workbooks(sync(rm.get_workbooks(), Vec::new()));
            rm.set_notes(sync(rm.get_notes(), Vec::new()));
            return;
        };
        rm.set_apply_label(ss(if context == 1 {
            "Use this import"
        } else {
            "Apply key and points"
        }));
        if let Some(r) = &v.refusal {
            rm.set_has(false);
            rm.set_refused(true);
            rm.set_refusal(ss(&r.message));
            rm.set_remedy(ss(&r.remedy));
            rm.set_suggestion(ss(&r.suggestion));
            rm.set_title(ss("Remark import refused"));
            rm.set_files(ss(v.files.join(" · ")));
            rm.set_can_apply(false);
            rm.set_versions(sync(rm.get_versions(), Vec::new()));
            rm.set_rows(sync(rm.get_rows(), Vec::new()));
            rm.set_facts(sync(rm.get_facts(), Vec::new()));
            rm.set_objectives(sync(rm.get_objectives(), Vec::new()));
            rm.set_key_sheets(sync(rm.get_key_sheets(), Vec::new()));
            rm.set_workbooks(sync(rm.get_workbooks(), Vec::new()));
            rm.set_notes(sync(rm.get_notes(), Vec::new()));
            return;
        }
        rm.set_has(true);
        rm.set_refused(false);
        let vi = version.min(v.versions.len().saturating_sub(1));
        rm.set_version(vi as i32);
        rm.set_title(ss(format!(
            "Remark import · {} · version{} {} · {} questions",
            plural(v.workbooks.len(), "workbook"),
            if v.versions.len() == 1 { "" } else { "s" },
            v.versions
                .iter()
                .map(|x| x.form.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            v.questions
        )));
        rm.set_files(ss(v.files.join(" · ")));
        rm.set_versions(sync(
            rm.get_versions(),
            v.versions
                .iter()
                .enumerate()
                .map(|(i, x)| s::RmVersion {
                    label: ss(format!("Version {} · {} pts", x.form, x.total)),
                    selected: i == vi,
                    a11y: ss(format!(
                        "Remark import version {}, {} questions, {} points",
                        x.form, v.questions, x.total
                    )),
                })
                .collect(),
        ));
        rm.set_applies(ss(&v.applies));
        rm.set_can_apply(v.can_apply);
        let kv = |label: &str, value: String, t: s::Tone| s::KV {
            label: ss(label),
            value: ss(value),
            tone: t,
        };
        if let Some(x) = v.versions.get(vi) {
            let mut facts = vec![
                kv("Points", x.points_source.clone(), s::Tone::Neutral),
                kv(
                    "Total",
                    format!(
                        "{} points · {}",
                        x.total,
                        match x.distinct.rsplit_once(", ") {
                            Some((rest, last)) => format!("questions worth {rest} or {last}"),
                            None => format!("each question worth {}", x.distinct),
                        }
                    ),
                    s::Tone::Neutral,
                ),
                kv(
                    "Remark totals",
                    format!(
                        "{} of {} rows reproduced exactly{}",
                        x.reproduced,
                        x.rows_checked,
                        if x.group_points_checked > 0 {
                            format!(
                                " · objective points {} of {}",
                                x.group_points_checked, x.group_points_checked
                            )
                        } else {
                            String::new()
                        }
                    ),
                    if x.reproduced == x.rows_checked {
                        s::Tone::Success
                    } else {
                        s::Tone::Error
                    },
                ),
                kv(
                    "Rows",
                    format!(
                        "{} · {} excluded",
                        plural(x.students, "student"),
                        plural(x.key_sheet_rows, "key-sheet row")
                    ),
                    s::Tone::Neutral,
                ),
            ];
            if !v.points_note.is_empty() {
                facts.push(kv("Points given", v.points_note.clone(), s::Tone::Accent));
            }
            rm.set_facts(sync(rm.get_facts(), facts));
            rm.set_key_counts(ss(&x.key_counts));
            let objective_of = |q: usize| -> String {
                x.objectives
                    .iter()
                    .find(|o| in_ranges(&o.questions, q))
                    .map(|o| o.code.clone())
                    .unwrap_or_default()
            };
            rm.set_rows(sync(
                rm.get_rows(),
                (0..usize::from(v.questions))
                    .map(|q| s::RmRow {
                        q: ss(format!("{:02}", q + 1)),
                        key: ss(x.key.get(q).cloned().unwrap_or_default()),
                        points: ss(x.points.get(q).cloned().unwrap_or_default()),
                        objective: ss(objective_of(q + 1)),
                    })
                    .collect(),
            ));
        }
        // the learning objectives of every version (one CLO each), with their questions
        let mut codes: Vec<String> = Vec::new();
        for x in &v.versions {
            for o in &x.objectives {
                if !codes.contains(&o.code) {
                    codes.push(o.code.clone());
                }
            }
        }
        rm.set_objectives(sync(
            rm.get_objectives(),
            codes
                .iter()
                .map(|code| {
                    let per: Vec<(&str, &b::RemarkObjective)> = v
                        .versions
                        .iter()
                        .filter_map(|x| {
                            x.objectives
                                .iter()
                                .find(|o| &o.code == code)
                                .map(|o| (x.form.as_str(), o))
                        })
                        .collect();
                    let same = per.windows(2).all(|w| w[0].1.questions == w[1].1.questions);
                    let detail = if same {
                        per.first()
                            .map(|(_, o)| {
                                format!("questions {} · {} points", o.questions, o.points)
                            })
                            .unwrap_or_default()
                    } else {
                        per.iter()
                            .map(|(f, o)| {
                                format!(
                                    "version {f}: questions {} · {} points",
                                    o.questions, o.points
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("; ")
                    };
                    s::RmObjective {
                        code: ss(code),
                        label: ss(per.first().map(|(_, o)| o.label.as_str()).unwrap_or("")),
                        detail: ss(format!("{detail} · weight 1")),
                    }
                })
                .collect(),
        ));
        rm.set_key_sheets(sync(
            rm.get_key_sheets(),
            v.key_sheets
                .iter()
                .map(|k| s::RmKeySheet {
                    title: ss(format!("{} row {} · ID {}", k.workbook, k.row, k.masked_id)),
                    detail: ss(&k.why),
                })
                .collect(),
        ));
        rm.set_workbooks(sync(
            rm.get_workbooks(),
            v.workbooks
                .iter()
                .map(|w| s::KV {
                    label: ss(&w.file),
                    value: ss(format!(
                        "{} · {} · {}",
                        w.form,
                        plural(w.students, "student"),
                        plural(w.key_sheets, "key sheet")
                    )),
                    tone: s::Tone::Neutral,
                })
                .collect(),
        ));
        rm.set_notes(sync(rm.get_notes(), v.notes.iter().map(ss).collect()));
    }

    fn fill_parallel(&self, rm: &s::RemarkVM, run: Option<&b::ParallelRunView>) {
        let Some(v) = run else {
            rm.set_cmp_has(false);
            rm.set_cmp_open(false);
            rm.set_cmp_refused(false);
            rm.set_diffs(sync(rm.get_diffs(), Vec::new()));
            rm.set_diff_crops(sync(rm.get_diff_crops(), Vec::new()));
            rm.set_identity(sync(rm.get_identity(), Vec::new()));
            rm.set_totals(sync(rm.get_totals(), Vec::new()));
            rm.set_cmp_key_sheets(sync(rm.get_cmp_key_sheets(), Vec::new()));
            rm.set_cmp_workbooks(sync(rm.get_cmp_workbooks(), Vec::new()));
            rm.set_cmp_tiles(sync(rm.get_cmp_tiles(), Vec::new()));
            rm.set_cmp_hold(ss(""));
            rm.set_cmp_can_queue(false);
            return;
        };
        rm.set_cmp_has(true);
        rm.set_banner(ss(&v.banner));
        rm.set_cmp_title(ss(v.files.join(" · ")));
        rm.set_cmp_points(ss(&v.points));
        if let Some(r) = &v.refusal {
            rm.set_cmp_refused(true);
            rm.set_cmp_refusal(ss(&r.message));
            rm.set_cmp_remedy(ss(&r.remedy));
            rm.set_cmp_suggestion(ss(&r.suggestion));
            rm.set_cmp_exam_points(r.exam_points);
            rm.set_diffs(sync(rm.get_diffs(), Vec::new()));
            rm.set_diff_crops(sync(rm.get_diff_crops(), Vec::new()));
            rm.set_cmp_tiles(sync(rm.get_cmp_tiles(), Vec::new()));
            rm.set_cmp_hold(ss(""));
            rm.set_cmp_can_queue(false);
            return;
        }
        rm.set_cmp_refused(false);
        let c = &v.counts;
        let paired = c.paired_by_id + c.paired_by_partial_id + c.paired_by_answers;
        let tile = |label: &str, value: String, caption: String, tone: s::Tone| s::CmpTile {
            label: ss(label),
            value: ss(value),
            caption: ss(caption),
            tone,
        };
        let open = c.differ + c.differ_pending;
        rm.set_cmp_hold(ss(&v.hold));
        rm.set_cmp_can_queue(c.not_queued > 0);
        rm.set_cmp_tiles(sync(
            rm.get_cmp_tiles(),
            vec![
                tile(
                    "BOOKLETS PAIRED",
                    format!("{paired}/{}", c.booklets),
                    format!(
                        "ID {} · partial {} · answers {}",
                        c.paired_by_id, c.paired_by_partial_id, c.paired_by_answers
                    ),
                    s::Tone::Neutral,
                ),
                tile(
                    "QUESTIONS EQUAL",
                    c.agree.to_string(),
                    format!("of {} · {} pending, same", c.questions, c.agree_pending),
                    s::Tone::Neutral,
                ),
                tile(
                    "TO ADJUDICATE",
                    open.to_string(),
                    if c.not_queued > 0 {
                        format!(
                            "{} settled · {} pending · {} not in Review",
                            c.differ, c.differ_pending, c.not_queued
                        )
                    } else {
                        format!(
                            "{} settled · {} pending · {} held in Review",
                            c.differ, c.differ_pending, c.held_in_review
                        )
                    },
                    if c.differ > 0 {
                        s::Tone::Error
                    } else if open > 0 {
                        s::Tone::Warning
                    } else {
                        s::Tone::Success
                    },
                ),
                tile(
                    "TOTALS EQUAL",
                    format!("{}/{}", c.totals_settled_equal, c.totals_settled),
                    if c.maximum_differences > 0 {
                        "the exam's maximum is not Remark's: other points".to_string()
                    } else {
                        format!(
                            "this exam's grades · provisional {}/{} if resolved",
                            c.totals_provisional_equal_if_remark, c.totals_provisional
                        )
                    },
                    if c.totals_settled_equal == c.totals_settled && c.maximum_differences == 0 {
                        s::Tone::Success
                    } else {
                        s::Tone::Error
                    },
                ),
                tile(
                    "IDENTITY",
                    c.identity.to_string(),
                    "differences to check".into(),
                    if c.identity > 0 {
                        s::Tone::Warning
                    } else {
                        s::Tone::Success
                    },
                ),
                tile(
                    "KEY SHEETS",
                    c.key_sheet_rows.to_string(),
                    "graded as students".into(),
                    if c.key_sheet_rows > 0 {
                        s::Tone::Warning
                    } else {
                        s::Tone::Neutral
                    },
                ),
            ],
        ));
        let mut crops = Vec::new();
        let diffs: Vec<s::CmpDiff> = v
            .differences
            .iter()
            .map(|d| {
                let (status, tone) = match d.agreement {
                    b::ParallelAgreement::Differ => {
                        (format!("differs · ours {}", d.status), s::Tone::Error)
                    }
                    b::ParallelAgreement::DifferPending => (
                        "differs · ours pending review".to_string(),
                        s::Tone::Warning,
                    ),
                    b::ParallelAgreement::AgreePending => (
                        "same reading · ours pending review".to_string(),
                        s::Tone::Info,
                    ),
                };
                crops.push(d.crop.as_ref().map_or_else(blank_sheet, image));
                s::CmpDiff {
                    q: ss(format!("Q{:02}", d.question)),
                    booklet: ss(&d.booklet),
                    student: ss(&d.student),
                    remark: ss(&d.remark),
                    ours: ss(&d.ours),
                    label: ss(format!(
                        "Q{} {}: Remark {}, ours {}, {status}",
                        d.question, d.booklet, d.remark, d.ours
                    )),
                    status: ss(status),
                    tone,
                    findings: ss(&d.findings),
                    has_crop: d.crop.is_some(),
                }
            })
            .collect();
        rm.set_diffs(sync(rm.get_diffs(), diffs));
        rm.set_diff_crops(sync(rm.get_diff_crops(), crops));
        let line = |title: String, detail: String, tone: s::Tone| s::CmpLine {
            title: ss(title),
            detail: ss(detail),
            tone,
        };
        rm.set_identity(sync(
            rm.get_identity(),
            v.identity
                .iter()
                .map(|i| {
                    line(
                        i.kind.clone(),
                        format!(
                            "{} · ours {} · Remark {} · {}",
                            if i.booklet.is_empty() {
                                "no booklet"
                            } else {
                                i.booklet.as_str()
                            },
                            i.ours,
                            i.remark,
                            i.detail
                        ),
                        s::Tone::Warning,
                    )
                })
                .collect(),
        ));
        // the points first: totals cannot agree where the exam carries other points
        let mut totals: Vec<s::CmpLine> = Vec::new();
        if !v.maximum_differences.is_empty() {
            totals.push(line(
                format!("Maximum differs: {}", v.maximum_differences.join("; ")),
                "this exam is graded with other points than Remark's, so no total can equal \
                 Remark's; check the key's points (the totals are this exam's own grades)"
                    .into(),
                s::Tone::Error,
            ));
        }
        if !v.points_differences.is_empty() {
            totals.push(line(
                format!(
                    "Points differ on {}",
                    plural(v.points_differences.len(), "question")
                ),
                v.points_differences
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
                    + if v.points_differences.len() > 6 {
                        " …"
                    } else {
                        ""
                    },
                s::Tone::Warning,
            ));
        }
        totals.extend(v.totals.iter().map(|t| {
            let pending = !t.pending.is_empty();
            line(
                format!("{}: ours {}, Remark {}", t.booklet, t.ours, t.remark),
                if pending {
                    format!(
                        "{} · pending Q{}: {} if resolved as Remark read · {}",
                        t.student, t.pending, t.if_remark, t.grades
                    )
                } else {
                    format!("{} · {}", t.student, t.grades)
                },
                if pending {
                    s::Tone::Info
                } else {
                    s::Tone::Error
                },
            )
        }));
        rm.set_totals(sync(rm.get_totals(), totals));
        rm.set_cmp_key_sheets(sync(
            rm.get_cmp_key_sheets(),
            v.key_sheets
                .iter()
                .map(|k| {
                    line(
                        format!("{}: {}", k.workbook, plural(k.rows, "key-sheet row")),
                        format!(
                            "Remark reported {} · without them {}",
                            k.reported, k.without
                        ),
                        s::Tone::Warning,
                    )
                })
                .collect(),
        ));
        let mut books: Vec<s::CmpLine> = v
            .workbooks
            .iter()
            .map(|w| {
                if w.in_scope {
                    line(
                        format!(
                            "{} · {} · {}/{} paired · {}",
                            w.file,
                            w.form,
                            w.paired,
                            w.rows,
                            plural(w.key_sheets, "key sheet")
                        ),
                        String::new(),
                        s::Tone::Success,
                    )
                } else {
                    line(
                        format!("{} · {} · another section, not compared", w.file, w.form),
                        String::new(),
                        s::Tone::Neutral,
                    )
                }
            })
            .collect();
        for k in &v.key_differences {
            books.push(line(
                format!("Remark's key differs: {k}"),
                "the exam's key and Remark's Answer Key row disagree; check the key".into(),
                s::Tone::Error,
            ));
        }

        rm.set_cmp_workbooks(sync(rm.get_cmp_workbooks(), books));
    }

    fn refresh_outcomes(&self) {
        let ui = self.ui();
        let ov = ui.global::<s::OutcomesVM>();
        let exam = self.exam();
        let o = exam
            .as_ref()
            .and_then(|e| self.backend.borrow().outcomes(e));
        ov.set_available(o.is_some());
        let Some(o) = o else {
            // why there is no attainment, and whether a CLO file in Setup is what it needs
            let be = self.backend.borrow();
            let closed = exam.as_ref().and_then(|e| be.closed(e));
            let hold = exam.as_ref().and_then(|e| be.hold(e));
            let no_clos = closed.is_none()
                && exam
                    .as_ref()
                    .and_then(|e| be.exam_setup(e))
                    .is_some_and(|s| s.clos.is_empty());
            drop(be);
            let (title, text, to_setup) = match (closed, hold) {
                (Some(why), _) => ("No outcomes yet", why, false),
                (None, Some(why)) => ("Outcomes wait for the key", why, false),
                (None, None) if no_clos => (
                    "No CLOs for this exam",
                    "CLO attainment needs the exam's course learning outcomes and the item → CLO \
                     mapping: load a CLO file in Setup."
                        .to_string(),
                    true,
                ),
                (None, None) => (
                    "No outcomes yet",
                    "CLO attainment appears once the exam is scored and its items are mapped to \
                     CLOs."
                        .to_string(),
                    false,
                ),
            };
            ov.set_empty_title(ss(title));
            ov.set_empty_text(ss(text));
            ov.set_empty_to_setup(to_setup);
            return;
        };
        let p = &o.policy;
        let method = match p.class_method {
            b::ClassMethod::Average => "average μ",
            b::ClassMethod::ThresholdProportion => "π",
            b::ClassMethod::PerQuestion => "ρ (per question)",
            b::ClassMethod::Levels => "attainment levels",
            b::ClassMethod::Eamu => "EAMU bands",
        };
        ov.set_policy(ss(format!(
            "Direct evidence · {} · T = {}, τ = {} · verdict on {method}, {} basis",
            p.mapping_basis,
            pct(p.target),
            pct(p.tau),
            p.verdict_basis
        )));
        ov.set_method_label(ss(format!(
            "{} · τ {} · T {}",
            match p.class_method {
                b::ClassMethod::Average => "Average",
                b::ClassMethod::ThresholdProportion => "Threshold-proportion",
                b::ClassMethod::PerQuestion => "Per-question",
                b::ClassMethod::Levels => "Levels",
                b::ClassMethod::Eamu => "EAMU",
            },
            pct(p.tau),
            pct(p.target)
        )));
        ov.set_policy_version(ss(&p.version));
        ov.set_target(p.target as f32);
        ov.set_classification(ss(&o.classification));
        let deciding = match p.class_method {
            b::ClassMethod::Average => 0,
            b::ClassMethod::ThresholdProportion => 1,
            b::ClassMethod::PerQuestion | b::ClassMethod::Levels | b::ClassMethod::Eamu => -1,
        };
        // a figure not computed (a CLO with no evidence has none) reads "–", never 0 %
        let pct0 = |v: Option<f64>| v.map_or_else(|| "–".into(), |v| format!("{:.0} %", v * 100.0));
        let ci = |c: Option<(f64, f64)>| {
            c.map_or_else(
                || "–".into(),
                |(lo, hi)| format!("{:.0}–{:.0} %", lo * 100.0, hi * 100.0),
            )
        };
        let value = |sym: &str, v: Option<f64>| {
            v.map_or_else(|| format!("{sym} –"), |v| format!("{sym} {}", pct(v)))
        };
        // no whisker without a CI
        let lo = |c: Option<(f64, f64)>| c.map_or(-1.0, |c| c.0 as f32);
        let hi = |c: Option<(f64, f64)>| c.map_or(-1.0, |c| c.1 as f32);
        // a CLO not assessed has no verdict to hold
        let provisional =
            |c: &b::CloAttainment| c.provisional && c.verdict != b::Verdict::NotAssessed;
        let rows: Vec<s::CloRow> = o
            .clos
            .iter()
            .map(|c| {
                let (verdict, vt) = match c.verdict {
                    b::Verdict::Attained => ("Attained", s::Tone::Success),
                    b::Verdict::NotAttained => ("Not attained", s::Tone::Error),
                    b::Verdict::InsufficientEvidence => ("Insufficient evidence", s::Tone::Warning),
                    b::Verdict::NotAssessed => ("Not assessed", s::Tone::Neutral),
                };
                s::CloRow {
                    code: ss(&c.code),
                    domain: ss(c.domain.letter()),
                    title: ss(&c.title),
                    title_ar: ss(&c.title_ar),
                    target: c.target as f32,
                    average: c.average.unwrap_or_default() as f32,
                    average_text: ss(value("μ", c.average)),
                    average_lo: lo(c.average_ci),
                    average_hi: hi(c.average_ci),
                    proportion: c.proportion.unwrap_or_default() as f32,
                    proportion_text: ss(value("π", c.proportion)),
                    proportion_lo: lo(c.proportion_ci),
                    proportion_hi: hi(c.proportion_ci),
                    average_ci_text: ss(format!("μ CI {}", ci(c.average_ci))),
                    proportion_ci_text: ss(format!("π CI {}", ci(c.proportion_ci))),
                    deciding,
                    n: ss(c.n.to_string()),
                    verdict: ss(verdict),
                    verdict_tone: vt,
                    badge: c.ci_contains_target,
                    note: ss(if provisional(c) {
                        format!("{} · provisional", c.mapping_note)
                    } else {
                        c.mapping_note.clone()
                    }),
                    label: ss(format!(
                        "{} {}, domain {}, average {} (95 % CI {}), share at or above threshold {} (95 % CI {}), verdict on {method}: {verdict}{}{}, n {}",
                        c.code,
                        c.title,
                        c.domain.letter(),
                        pct0(c.average),
                        ci(c.average_ci),
                        pct0(c.proportion),
                        ci(c.proportion_ci),
                        if provisional(c) { ", provisional" } else { "" },
                        if c.ci_contains_target { ", within the 95 % CI of the target" } else { "" },
                        c.n
                    )),
                }
            })
            .collect();
        let attained = o
            .clos
            .iter()
            .filter(|c| c.verdict == b::Verdict::Attained)
            .count();
        let near = o.clos.iter().filter(|c| c.ci_contains_target).count();
        let missing: Vec<&str> = o
            .clos
            .iter()
            .filter(|c| c.verdict == b::Verdict::NotAttained)
            .map(|c| c.code.as_str())
            .collect();
        let unassessed = o
            .clos
            .iter()
            .filter(|c| c.verdict == b::Verdict::NotAssessed)
            .count();
        ov.set_attained_summary(ss(format!(
            "{attained} of {} CLOs attained · {near} within the 95 % CI of the target{}{}{}",
            o.clos.len(),
            if missing.is_empty() {
                String::new()
            } else {
                format!(
                    " · {} need{} a B.2 recommendation",
                    missing.join(", "),
                    if missing.len() == 1 { "s" } else { "" }
                )
            },
            if unassessed > 0 {
                format!(" · {unassessed} not assessed")
            } else {
                String::new()
            },
            if o.clos.iter().any(provisional) {
                " · provisional while answers wait in Review"
            } else {
                ""
            }
        )));
        ov.set_clos(sync(ov.get_clos(), rows));
        // §11.4: the TP-154 Actual level prints μ and π; the footnote names the deciding method,
        // τ and T (and the policy version the result is bound to). The core marks the figures
        // of an Actual level with " *", as its exported sheet does: the footnote they point to
        // starts with "* ".
        let marked = o.tp154_b1.iter().any(|r| r.actual.contains(" *"));
        ov.set_footnote(ss(format!(
            "{}Actual level: π is the share of students with P ≥ τ = {}; μ is the class average. \
             The verdict uses {method} against T = {} ({} basis) · {}.",
            if marked { "* " } else { "" },
            pct(p.tau),
            pct(p.target),
            p.verdict_basis,
            p.version
        )));
        let mut b1 = Vec::new();
        let mut last = None;
        for r in &o.tp154_b1 {
            if last != Some(r.domain) {
                let n = match r.domain {
                    b::NqfDomain::Knowledge => "1.0",
                    b::NqfDomain::Skills => "2.0",
                    b::NqfDomain::Values => "3.0",
                };
                b1.push(s::B1Row {
                    header: true,
                    number: ss(n),
                    domain_title: ss(r.domain.title()),
                    domain_title_ar: ss(r.domain.title_ar()),
                    ..Default::default()
                });
                last = Some(r.domain);
            }
            b1.push(s::B1Row {
                header: false,
                number: ss(&r.number),
                clo: ss(&r.clo),
                plo: ss(&r.plo),
                methods: ss(&r.methods),
                targeted: ss(&r.targeted),
                actual: ss(&r.actual),
                comment: ss(&r.comment),
                comment_tone: if r.comment.starts_with("Not attained") {
                    s::Tone::Error
                } else {
                    s::Tone::Neutral
                },
                ..Default::default()
            });
        }
        ov.set_b1(sync(ov.get_b1(), b1));
    }
}

/// Current pending choice and item, for tests and the accessible review list.
impl Shell {
    /// Switches the review lane without selecting an item.
    /// Selects a cell of the mapping matrix (row = item index, col = CLO index).
    /// Opens or closes the Add scans bar (Scan) and the Exports bar (Results).
    /// Opens or closes the floating bars (screenshots): Add scans, Exports and the New-exam
    /// form (opened only where the backend can create an exam).
    pub fn set_bars(&self, add_scans: bool, exports: bool, new_exam: bool) {
        let ui = self.ui();
        ui.global::<s::ScanVM>().set_add_open(add_scans);
        ui.global::<s::ResultsVM>().set_export_open(exports);
        // the demo shows its invented card
        let open = new_exam && {
            let b = self.backend.borrow();
            b.can_create_exam() || b.is_demo()
        };
        ui.global::<s::ExamsVM>().set_new_open(open);
        if open && !self.backend.borrow().is_demo() {
            self.propose_card();
        } else {
            self.refresh_card();
        }
    }

    /// Shows Results' grades as a table or as the chart, and opens its Release bar or its
    /// Compare bar where their buttons would, else closes them (screenshots: Results shows the
    /// exam already). The Compare bar opens as it first does, its field empty.
    pub fn set_results_view(&self, table: bool, release: bool, compare: bool) {
        let ui = self.ui();
        let rs = ui.global::<s::ResultsVM>();
        let rm = ui.global::<s::RemarkVM>();
        let shown = rs.get_available();
        rs.set_grade_table(table);
        rs.set_release_open(release && shown && !rs.get_release_blocked() && !rs.get_released());
        let compare = compare && shown && rm.get_can_compare();
        rm.set_cmp_bar(compare);
        if compare {
            rm.set_cmp_path(SharedString::new());
            rm.set_cmp_error(SharedString::new());
        }
    }

    /// Types `fields` into the New-exam card, every other text field emptied, and proposes the
    /// card at once, as a pause in typing does (screenshots: the card of an exam to grade).
    /// *Advanced options* are open exactly when one of their fields is typed.
    pub fn fill_card(&self, fields: &[(b::CardField, &str)]) {
        use b::CardField as F;
        let ui = self.ui();
        let ex = ui.global::<s::ExamsVM>();
        let text = |field: F| {
            fields
                .iter()
                .find(|(f, _)| *f == field)
                .map_or_else(SharedString::new, |(_, t)| ss(t))
        };
        ex.set_new_title(text(F::Title));
        ex.set_new_course(text(F::Course));
        ex.set_new_scans(text(F::Scans));
        ex.set_new_sheet(text(F::Sheet));
        ex.set_new_questions(text(F::Questions));
        ex.set_new_options(text(F::Options));
        ex.set_new_forms(text(F::Versions));
        ex.set_new_key(text(F::Key));
        ex.set_new_roster(text(F::Roster));
        ex.set_new_clo(text(F::Clo));
        ex.set_new_key_sheets(text(F::KeySheets));
        ex.set_new_term(text(F::Term));
        ex.set_new_id_scheme(text(F::IdScheme));
        ex.set_new_cancel_mode(text(F::CancelMode));
        ex.set_new_multi_review(text(F::MultiReview));
        ex.set_new_out(text(F::Folder));
        ex.set_new_advanced(fields.iter().any(|(f, _)| f.advanced()));
        // typed, not picked
        self.st
            .borrow_mut()
            .picked
            .retain(|t, _| t.card_field().is_none());
        self.propose_card();
    }

    /// Shows the completion notice of the run that ended last, taken from the backend if the
    /// window has not taken it yet, or hides it while keeping it for a later shot (screenshots:
    /// one shot shows it, the others do not).
    pub fn show_notice(&self, show: bool) {
        if show && self.st.borrow().notice.is_none() {
            self.pump();
        }
        let held = self.st.borrow().notice.is_some();
        self.ui().global::<s::App>().set_notice_open(show && held);
    }

    /// Closes the Remark panels, bars and views and clears the status line (screenshots stage
    /// each screen afresh).
    pub fn close_remark(&self) {
        self.say("", s::Tone::Neutral);
        let ui = self.ui();
        let rm = ui.global::<s::RemarkVM>();
        rm.set_new_panel(false);
        rm.set_setup_bar(false);
        rm.set_setup_open(false);
        rm.set_cmp_bar(false);
        rm.set_cmp_open(false);
    }

    /// Reads Remark's workbooks (`;` between several) for the screen shown, as *Read export*
    /// does: the New-exam form's import on Exams (its panel open), Setup's import in Setup.
    pub fn remark_import(&self, workbooks: &str) {
        let ui = self.ui();
        let rm = ui.global::<s::RemarkVM>();
        rm.set_path(ss(workbooks));
        if ui.global::<s::App>().get_page() == s::Page::Exams {
            rm.set_new_panel(true);
        }
        self.read_remark(workbooks, "");
    }

    /// Runs the parallel run with Remark's workbooks, as *Compare* does.
    pub fn remark_compare(&self, workbooks: &str) {
        let ui = self.ui();
        ui.global::<s::RemarkVM>().set_cmp_path(ss(workbooks));
        self.compare_remark(compare_request(scan_paths(workbooks)));
    }

    /// Shows (or hides) Setup's key summary of the key read from key sheets. Asks the backend
    /// whether the current exam has one (Setup's view-model is read only when Setup is shown),
    /// and counts as the exam's first look at it, so Setup does not open the summary on its
    /// own when it is shown next.
    pub fn show_key_sheets(&self, open: bool) {
        let exam = self.exam();
        let has = exam
            .as_ref()
            .is_some_and(|e| self.backend.borrow().key_sheets(e).is_some());
        self.st.borrow_mut().ks_seen = exam;
        self.ui().global::<s::SetupVM>().set_ks_open(open && has);
    }

    pub fn set_lane(&self, lane: Lane) {
        let mut st = self.st.borrow_mut();
        st.lane = lane;
        st.item = None;
        st.current = None;
        st.pending = None;
    }
    pub fn current_item(&self) -> Option<ItemId> {
        self.st.borrow().item
    }
    pub fn pending(&self) -> Option<Decision> {
        self.st.borrow().pending
    }
    pub fn lane(&self) -> Lane {
        self.st.borrow().lane
    }
    /// Model row count helper for tests.
    pub fn queue_len(&self) -> usize {
        self.ui().global::<s::ReviewVM>().get_queue().row_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_help_in_the_reviewers_words() {
        // the fallback named "Appendix A of the specification", a document reviewers do not have
        for def in omr_model::catalogue::CATALOGUE {
            for remedy in [None, Some("rescan the sheet and add it")] {
                for (original, demo) in [(false, false), (true, false), (false, true), (true, true)]
                {
                    let help = help_for(def.code, def.title, remedy, original, demo);
                    assert!(help.starts_with(def.code), "{help}");
                    for w in ["Appendix", "specification", "§"] {
                        assert!(!help.contains(w), "{}: {help}", def.code);
                    }
                    // F2 has nothing to switch to without an original
                    assert!(original || !help.contains("F2"), "{help}");
                }
            }
        }
        let fallback = help_for(
            "CAP-009",
            "Torn corner",
            Some("rescan it flat"),
            false,
            false,
        );
        assert_eq!(fallback, "CAP-009 Torn corner. Rescan it flat.");
        assert!(help_for("SCO-003", "", None, false, false).contains("Replace key"));
    }

    /// IDN-003 is raised only when the sheet's own version (bubbled, or printed and verified)
    /// is beaten by the version its answers fit: a blank or doubly marked version bubble is
    /// SCO-005, whose help says so.
    #[test]
    fn the_version_codes_help_says_when_each_is_raised() {
        let h = help_for("IDN-003", "Version conflict", None, false, false);
        assert!(h.contains("another version's key"), "{h}");
        assert!(!h.contains("blank") && !h.contains("doubly"), "{h}");
        let h = help_for("SCO-005", "", None, false, false);
        assert!(h.contains("blank or unclear"), "{h}");
    }

    /// A real exam reads the student number alone (no write-in boxes or seat map) and does not
    /// record a duplicate (D): an unresolved identity's help names what it has. The demo keeps
    /// every channel and D.
    #[test]
    fn an_unresolved_identity_names_what_the_session_has() {
        let real = help_for("IDN-004", "Identity unresolved", None, false, false);
        assert!(
            real.contains("student number read from the sheet"),
            "{real}"
        );
        for w in ["write-in", "seat map", "D = duplicate"] {
            assert!(!real.contains(w), "{real}");
        }
        let demo = help_for("IDN-004", "Identity unresolved", None, false, true);
        assert!(
            demo.contains("seat map") && demo.contains("D = duplicate"),
            "{demo}"
        );
    }

    /// A page the core did not read: a file that cannot be read, a compact PDF, a sheet whose
    /// printed bubbles or corner marks are not found, one printed or scanned at the wrong size,
    /// one whose page code cannot be read or names another exam, a second copy that differs. Its
    /// help says what was found and what to do in this window, never in the core's own words.
    #[test]
    fn a_page_that_was_not_read_has_help_in_the_windows_words() {
        for code in [
            "CAP-001", "CAP-004", "REG-001", "REG-004", "IDN-001", "IDN-002", "COL-004",
        ] {
            let def = omr_model::catalogue::CATALOGUE
                .iter()
                .find(|d| d.code == code)
                .expect("a catalogue code");
            for demo in [false, true] {
                let help = help_for(code, def.title, omr_app::review::remedy(code), false, demo);
                let lower = help.to_lowercase();
                for w in ["regrade", "template", "fiducial", "quarantine", "jbig2"] {
                    assert!(!lower.contains(w), "{code} says {w:?}: {help}");
                }
            }
        }
    }

    /// A page scanned at too low a resolution is rescanned at the resolutions the core names:
    /// a greyscale scan and a black-and-white one each have their own.
    #[test]
    fn a_page_scanned_too_coarse_is_rescanned_at_both_resolutions() {
        let both = "200 to 300 dpi in greyscale, or 600 dpi in black and white";
        let core = omr_app::review::remedy("CAP-002").expect("a remedy");
        assert!(core.contains(both), "{core}");
        for demo in [false, true] {
            let help = help_for("CAP-002", "Effective DPI too low", Some(core), false, demo);
            assert!(help.contains(both), "{help}");
        }
    }

    /// A file that cannot be read because Mizan is not allowed to open it ("Mizan is not allowed
    /// to use it", the core says beside the help) or because another program has it open is
    /// helped for those causes too, with what to do about the second.
    #[test]
    fn a_file_mizan_may_not_open_or_another_program_has_open_has_help() {
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            omr_app::export::io_words(&denied),
            "Mizan is not allowed to use it"
        );
        let core = omr_app::review::remedy("CAP-001");
        for demo in [false, true] {
            let help = help_for("CAP-001", "File that cannot be read", core, false, demo);
            for cause in [
                "another program has it open",
                "Mizan is not allowed to open it",
                "Close the program that has it open",
            ] {
                assert!(help.contains(cause), "{cause:?}: {help}");
            }
        }
    }

    #[test]
    fn weights_parse_in_latin_and_arabic_digits() {
        assert_eq!(parse_weight(""), Ok(None));
        assert_eq!(parse_weight(" 0.5 "), Ok(Some(0.5)));
        assert_eq!(parse_weight("0,25"), Ok(Some(0.25)));
        assert_eq!(parse_weight("٠٫٥"), Ok(Some(0.5)));
        assert_eq!(parse_weight("½"), Ok(Some(0.5)));
        assert!(parse_weight("abc").is_err());
    }

    #[test]
    fn scan_paths_split_and_expand_home() {
        let home = std::env::home_dir();
        let p = scan_paths(" day2/ ; \"b c.pdf\";;~/scans\n");
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], std::path::PathBuf::from("day2/"));
        assert_eq!(p[1], std::path::PathBuf::from("b c.pdf"));
        if let Some(home) = &home {
            assert_eq!(p[2], home.join("scans"));
            let native = format!("~{}scans", std::path::MAIN_SEPARATOR);
            assert_eq!(scan_paths(&native), vec![home.join("scans")]);
        }
        assert!(scan_paths(" ; ").is_empty());
    }

    #[test]
    fn home_path_writes_the_home_folder_as_a_tilde() {
        let sep = std::path::MAIN_SEPARATOR;
        if let Some(home) = std::env::home_dir() {
            let p = home.join("OMR Exams").join("cs-213-quiz-1");
            assert_eq!(home_path(&p), format!("~{sep}OMR Exams{sep}cs-213-quiz-1"));
            // read back as the same path
            assert_eq!(one_path(&home_path(&p)), Some(p));
        }
        let elsewhere: PathBuf = [&sep.to_string(), "srv", "exams"].iter().collect();
        assert_eq!(home_path(&elsewhere), elsewhere.display().to_string());
    }

    /// Settings names the folder of Mizan's own data whole, as one left-to-right run when it
    /// holds Arabic, so its folders stay in their order; a path in Latin letters as it is; an
    /// account with no such folder is told so.
    #[test]
    fn the_folder_of_mizans_own_data_keeps_its_folders_in_order() {
        let root = std::path::MAIN_SEPARATOR_STR;
        let arabic: PathBuf = [root, "بيانات", "ميزان"].iter().collect();
        let said = data_folder_text(Some(&arabic));
        assert!(
            said.contains('\u{2066}') && said.contains('\u{2069}'),
            "{said:?}"
        );
        assert_eq!(crate::bidi::plain(&said), home_path(&arabic));
        let latin: PathBuf = [root, "srv", "mizan"].iter().collect();
        assert_eq!(data_folder_text(Some(&latin)), home_path(&latin));
        assert_eq!(data_folder_text(None), "No folder for this account");
    }

    #[test]
    fn one_path_keeps_the_whole_name() {
        // Explorer's "Copy as path" quotes it; a ; is part of a file name
        assert_eq!(
            one_path(" \"C:\\Keys\\key;v2.csv\" "),
            Some(PathBuf::from("C:\\Keys\\key;v2.csv"))
        );
        assert_eq!(one_path("'b c.csv'"), Some(PathBuf::from("b c.csv")));
        if let Some(home) = std::env::home_dir() {
            let native = format!("~{}key.csv", std::path::MAIN_SEPARATOR);
            assert_eq!(one_path(&native), Some(home.join("key.csv")));
        }
        assert_eq!(one_path("  \"\" "), None);
    }

    #[test]
    fn number_formatting() {
        assert_eq!(thousands(1284), "1,284");
        assert_eq!(thousands(12), "12");
        assert_eq!(signed(-0.14, 2), "\u{2212}0.14");
        assert_eq!(signed(-0.001, 2), "0.00");
        assert_eq!(fmt_weight(Some(1.0)), "1");
        assert_eq!(fmt_weight(Some(0.5)), "0.5");
        assert_eq!(fmt_weight(None), "");
    }

    /// An identity suggestion's line is cut at its end: the posterior comes before the name,
    /// which a long name would otherwise take off the line, and the name stays a run of its own.
    #[test]
    fn an_identity_suggestion_gives_the_posterior_before_the_name() {
        let candidate = |name: &str, name_ar: &str| b::IdentityCandidate {
            name: name.into(),
            name_ar: name_ar.into(),
            student_id: String::new(),
            national_id_masked: String::new(),
            section: String::new(),
            campus: String::new(),
            track: String::new(),
            seat: String::new(),
            posterior: 0.91,
            channels: Vec::new(),
        };
        let long = "Test Student Example Northern Second Name Longer Than A Line";
        assert_eq!(
            identity_detail(1, &candidate(long, "طالب تجريبي")),
            format!("Candidate 1 · 0.91 · \u{2068}{long}\u{2069}")
        );
        assert_eq!(
            identity_detail(2, &candidate("", "طالب تجريبي")),
            "Candidate 2 · 0.91 · \u{2068}طالب تجريبي\u{2069}"
        );
        assert_eq!(identity_detail(3, &candidate("", "")), "Candidate 3 · 0.91");
    }

    /// A candidate row says, after its label, what its lines show, in their order: the student
    /// number, the national ID when there is one, the section, campus, track and seat, and
    /// whether each channel agrees.
    #[test]
    fn a_candidate_row_says_what_its_lines_show() {
        let channel = |channel: &str, agrees: bool| b::ChannelEvidence {
            channel: channel.into(),
            agrees,
            detail: String::new(),
        };
        let mut cd = b::IdentityCandidate {
            name: "Test Student".into(),
            name_ar: String::new(),
            student_id: "9261000001".into(),
            national_id_masked: "••••••0001".into(),
            section: "101".into(),
            campus: "Test campus".into(),
            track: "Test track".into(),
            seat: "A-01".into(),
            posterior: 0.91,
            channels: vec![channel("ID grid", false), channel("Name", true)],
        };
        assert_eq!(
            candidate_description(&cd),
            "Student number 9261000001, national ID ••••••0001. Sec 101 · Test campus · \
             Test track · seat A-01. ID grid disagrees, Name agrees"
        );
        // as a real exam gives it: no national ID, the section alone, the grid's vote alone
        cd.national_id_masked.clear();
        (cd.campus, cd.track, cd.seat) = (String::new(), String::new(), String::new());
        cd.channels = vec![channel("ID grid", true)];
        assert_eq!(
            candidate_description(&cd),
            "Student number 9261000001. Sec 101. ID grid agrees"
        );
        // the number alone
        cd.section.clear();
        cd.channels.clear();
        assert_eq!(candidate_description(&cd), "Student number 9261000001");
    }

    /// The sheet's student number is its ID, in capitals: a reason chip said "Id correction",
    /// and a queue row and a suggestion's tag "id blank". A word that only holds the letters
    /// keeps its own.
    #[test]
    fn a_student_number_is_its_id_in_capitals() {
        assert_eq!(id_caps("id blank"), "ID blank");
        assert_eq!(id_caps("not on roster"), "not on roster");
        assert_eq!(id_caps("identity said"), "identity said");
        assert_eq!(reason_words("ID_CORRECTION"), "ID correction");
        assert_eq!(reason_words("AMBIGUOUS_MARK"), "Ambiguous mark");
    }
}
