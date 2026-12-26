//! Review keyboard map (spec §13.3, DESIGN §9.4) with physical-key positions.
//!
//! Slint 1.19 delivers the *produced* text of a key, not its scan code (ADR-001 S4 is still
//! unverified for Slint). To keep bindings on physical positions, the produced text is mapped
//! back through the layouts the university uses: a key pressed under the Arabic (101) layout
//! produces e.g. "ش" on the A position, so "ش" selects option A. Option keys also accept typed
//! Arabic option letters in abjad order (أ ب ج د هـ …, §13.3, §20.2), and Arabic-Indic digits.
//!
//! Resolution order for an option key: Latin letter, digit, abjad letter, Arabic (101) layout
//! position. For items with up to five options (A–E) the readings never disagree. On wider
//! items three keys overlap (ب sits on F, ا on H, ه on I); there the abjad reading wins, because
//! the printed label set is what the reviewer reads.
//!
//! No binding uses Alt or Meta, and a key pressed with either is no command: no answer, no
//! letter command, no Ctrl chord. Meta is the Windows key, Super on Linux and, on a Mac, the
//! Control key: there Slint gives the Command key as Ctrl, so the Ctrl shortcuts are Command
//! shortcuts, and Control+D must not choose answer D.
//!
//! Settings lists the keys a backend takes, line by line, in the words of the system the window
//! runs on ([`lines`]).

use crate::platform::{Modifier, Platform, ShortcutKey, shortcut};
use slint::platform::Key;

/// What the focused review item expects from option keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyContext {
    /// Mark item with `options` options: letters and digits set the answer.
    Mark { options: usize },
    /// Identity item with `candidates` candidates: `1`–`n` choose, `N` / `D` (§13.3).
    Identity { candidates: usize },
    /// Page- or exam-level item: no option keys.
    Notice,
}

/// A review command produced by a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewKey {
    /// Set the answer to option `n` (0-based position).
    Option(u8),
    /// Choose identity candidate `n` (0-based).
    Candidate(u8),
    /// `N` in identity context.
    NotOnRoster,
    /// `D` in identity context.
    Duplicate,
    /// Enter: accept the suggestion, or commit the chosen value.
    Accept,
    /// Shift+Enter: apply to the rest of the group.
    ApplyToGroup,
    Next,
    Previous,
    /// Backspace.
    Blank,
    /// Ctrl+M.
    Multi,
    /// Ctrl+U.
    Unreadable,
    /// Ctrl+D.
    Defer,
    /// Ctrl+E.
    Escalate,
    /// Ctrl+R.
    Rescan,
    /// Ctrl+Z.
    Undo,
    /// Space.
    ToggleOverlay,
    /// F2.
    ToggleOriginal,
    /// F1.
    Help,
    /// "/" or Ctrl+F.
    Search,
    ZoomIn,
    ZoomOut,
}

impl ReviewKey {
    /// Whether each repeat the system sends while the key is held down gives the command again.
    /// Moving through the queue and zooming do; every other command is given once, by the press
    /// itself: a key held a moment too long must not accept the next item too, undo a second
    /// decision or take a chosen answer back.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Self::Next | Self::Previous | Self::ZoomIn | Self::ZoomOut
        )
    }
}

/// A global (any screen) command produced by a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalKey {
    /// Ctrl+1 … Ctrl+6: jump to the n-th screen (0-based); Ctrl+0 / Ctrl+, opens Settings.
    Screen(u8),
    Settings,
    /// Escape.
    Dismiss,
    /// F5: read the list shown again (the exams folder).
    Refresh,
    /// PageUp, PageDown, Home and End, with no modifier: the screen's main list scrolls.
    Scroll(Scroll),
    /// F1 that Review's canvas does not take as [`ReviewKey::Help`]: away from Review, says where
    /// every key is listed.
    Help,
}

/// Where a page key scrolls the screen's main list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// PageUp: 0.9 of the list's height up, or to its top.
    Up,
    /// PageDown: 0.9 of the list's height down, or to its end.
    Down,
    /// Home.
    Top,
    /// End.
    Bottom,
}

/// A Ctrl chord whose meaning depends on the screen showing (DESIGN §9): Ctrl+N, Ctrl+K (or
/// Ctrl+F) and Ctrl+O on Exams, Ctrl+Space and Ctrl+R on Scan, Ctrl+P on Results. Letters are
/// physical positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chord {
    /// Ctrl + the letter at this physical position (`'a'`…`'z'`).
    Letter(char),
    /// Ctrl+Space.
    Space,
}

/// Physical key positions A–Z under the Arabic (101) layout (Windows; macOS "Arabic - PC").
const ARABIC_101: [&str; 26] = [
    "ش", "لا", "ؤ", "ي", "ث", "ب", "ل", "ا", "ه", "ت", "ن", "م", "ة", "ى", "خ", "ح", "ض", "ق", "س",
    "ف", "ع", "ر", "ص", "ء", "غ", "ئ",
];

/// Arabic option letters in abjad order (the template's Arabic label set, §6.5).
fn abjad_index(c: char) -> Option<usize> {
    Some(match c {
        'ا' | 'أ' | 'إ' | 'آ' => 0,
        'ب' => 1,
        'ج' => 2,
        'د' => 3,
        'ه' | 'ة' => 4,
        'و' => 5,
        'ز' => 6,
        'ح' => 7,
        'ط' => 8,
        'ي' | 'ى' => 9,
        _ => return None,
    })
}

/// Physical letter position (0 = A … 25 = Z) of a produced text under Latin or Arabic (101).
pub fn physical_letter(text: &str) -> Option<usize> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if first.is_ascii_alphabetic() && chars.next().is_none() {
        return Some((first.to_ascii_lowercase() as u8 - b'a') as usize);
    }
    // "لا" arrives as two code points (or as the U+FEFB ligature on some systems)
    let t = if text == "\u{FEFB}" { "لا" } else { text };
    ARABIC_101.iter().position(|&a| a == t)
}

/// Digit value of a produced text: Latin, Arabic-Indic or Extended Arabic-Indic.
pub fn digit(text: &str) -> Option<u32> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match c {
        '0'..='9' => c.to_digit(10),
        '\u{0660}'..='\u{0669}' => Some(c as u32 - 0x0660),
        '\u{06F0}'..='\u{06F9}' => Some(c as u32 - 0x06F0),
        _ => None,
    }
}

/// Whether a produced text is something typed (a letter, digit or sign), not the text Slint
/// gives a key that types nothing: a control character (Escape, Backspace, a lone Shift, Caps
/// Lock or Meta press) or a private-use code (the arrows, Home, the function keys).
pub fn typed_entry(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c))
}

/// Option position selected by a produced text, for an item with `options` options.
pub fn option_for(text: &str, options: usize) -> Option<u8> {
    let within = |i: usize| (i < options).then_some(i as u8);
    let mut chars = text.chars();
    let c = chars.next()?;
    let single = chars.next().is_none();
    if single && c.is_ascii_alphabetic() {
        return within((c.to_ascii_lowercase() as u8 - b'a') as usize);
    }
    if let Some(d) = digit(text) {
        return if d == 0 { None } else { within(d as usize - 1) };
    }
    if single && let Some(i) = abjad_index(c).and_then(within) {
        return Some(i);
    }
    physical_letter(text).and_then(within)
}

fn key_char(k: Key) -> char {
    char::from(k)
}

fn is_key(text: &str, k: Key) -> bool {
    let mut chars = text.chars();
    chars.next() == Some(key_char(k)) && chars.next().is_none()
}

/// Maps a key press in the review frame to a command. `single_key` is the user's
/// "single-key shortcuts" setting (WCAG 2.1.4): when off, only non-character keys and Ctrl
/// chords work.
pub fn review_key(
    text: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
    context: KeyContext,
    single_key: bool,
) -> Option<ReviewKey> {
    if alt || meta {
        // no Alt+letter bindings (Windows menu mnemonics, §13.3), and no Meta ones (a Mac's
        // Control key, see the module notes)
        return None;
    }
    if is_key(text, Key::Return) || text == "\r" {
        return Some(if shift {
            ReviewKey::ApplyToGroup
        } else {
            ReviewKey::Accept
        });
    }
    if ctrl {
        return match physical_letter(text).map(|i| (b'a' + i as u8) as char) {
            Some('m') => Some(ReviewKey::Multi),
            Some('u') => Some(ReviewKey::Unreadable),
            Some('d') => Some(ReviewKey::Defer),
            Some('e') => Some(ReviewKey::Escalate),
            Some('r') => Some(ReviewKey::Rescan),
            Some('z') => Some(ReviewKey::Undo),
            Some('f') => Some(ReviewKey::Search),
            _ => None,
        };
    }
    if is_key(text, Key::DownArrow) {
        return Some(ReviewKey::Next);
    }
    if is_key(text, Key::UpArrow) {
        return Some(ReviewKey::Previous);
    }
    if is_key(text, Key::Backspace) {
        return Some(ReviewKey::Blank);
    }
    if is_key(text, Key::Space) {
        return Some(ReviewKey::ToggleOverlay);
    }
    if is_key(text, Key::F2) {
        return Some(ReviewKey::ToggleOriginal);
    }
    if is_key(text, Key::F1) {
        return Some(ReviewKey::Help);
    }
    if !single_key {
        return None;
    }
    // options letters reach J (position 9) and K (10) only on very wide items
    let letter_options = match context {
        KeyContext::Mark { options } => {
            if let Some(i) = option_for(text, options) {
                return Some(ReviewKey::Option(i));
            }
            options
        }
        KeyContext::Identity { candidates } => {
            if let Some(d) = digit(text)
                && d >= 1
                && (d as usize) <= candidates
            {
                return Some(ReviewKey::Candidate(d as u8 - 1));
            }
            match physical_letter(text) {
                Some(13) => return Some(ReviewKey::NotOnRoster),
                Some(3) => return Some(ReviewKey::Duplicate),
                _ => {}
            }
            0
        }
        KeyContext::Notice => 0,
    };
    // J / K navigate only when no option uses them (positions 9 and 10)
    match physical_letter(text) {
        Some(9) if letter_options <= 9 => return Some(ReviewKey::Next),
        Some(10) if letter_options <= 10 => return Some(ReviewKey::Previous),
        _ => {}
    }
    match text {
        "/" => Some(ReviewKey::Search),
        "+" | "=" => Some(ReviewKey::ZoomIn),
        "-" => Some(ReviewKey::ZoomOut),
        _ => None,
    }
}

/// Maps a Ctrl chord to its physical form, for the screen-level shortcuts (see [`Chord`]).
/// Ctrl with Alt or Meta held as well is no chord.
pub fn page_chord(text: &str, ctrl: bool, alt: bool, meta: bool) -> Option<Chord> {
    if !ctrl || alt || meta {
        return None;
    }
    if is_key(text, Key::Space) {
        return Some(Chord::Space);
    }
    physical_letter(text).map(|i| Chord::Letter((b'a' + i as u8) as char))
}

/// Maps a key press anywhere in the window to a global command. A key pressed with Alt or Meta
/// is none, and so is a page key pressed with Ctrl or Shift.
pub fn global_key(text: &str, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Option<GlobalKey> {
    if alt || meta {
        return None;
    }
    if is_key(text, Key::Escape) {
        return Some(GlobalKey::Dismiss);
    }
    if is_key(text, Key::F5) && !ctrl {
        return Some(GlobalKey::Refresh);
    }
    if is_key(text, Key::F1) && !ctrl {
        return Some(GlobalKey::Help);
    }
    let page = [
        (Key::PageUp, Scroll::Up),
        (Key::PageDown, Scroll::Down),
        (Key::Home, Scroll::Top),
        (Key::End, Scroll::Bottom),
    ]
    .into_iter()
    .find(|&(k, _)| is_key(text, k));
    if let Some((_, to)) = page {
        return (!ctrl && !shift).then_some(GlobalKey::Scroll(to));
    }
    if !ctrl {
        return None;
    }
    if text == "," || text == "،" {
        return Some(GlobalKey::Settings);
    }
    match digit(text) {
        Some(0) => Some(GlobalKey::Settings),
        Some(d @ 1..=6) => Some(GlobalKey::Screen(d as u8 - 1)),
        _ => None,
    }
}

/// A line of Settings' review keymap: what the keys do, the keys as the system writes them, and
/// a note ("" when there is none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapLine {
    pub action: String,
    pub keys: String,
    pub note: String,
}

impl KeymapLine {
    fn new(action: &str, keys: impl Into<String>, note: impl Into<String>) -> Self {
        Self {
            action: action.to_string(),
            keys: keys.into(),
            note: note.into(),
        }
    }
}

/// The keys a backend takes beyond those every exam takes ([`lines`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// It opens another exams folder and reads its own again (Ctrl+O and F5 on Exams).
    pub folders: bool,
    /// The demo: an item's original scan beside its crop (F2), the capture agent's pause and
    /// rescan list (Ctrl+Space and R on Scan) and the what-if preview (Ctrl+P on Results).
    pub demo: bool,
    /// It records a duplicate on an identity item (D).
    pub duplicates: bool,
}

/// Settings' review keymap, top to bottom: the keys a backend with `offers` takes, written as
/// `platform` writes them ("Ctrl+M"; "⌘M" on a Mac).
pub fn lines(platform: Platform, offers: Offers) -> Vec<KeymapLine> {
    use ShortcutKey::{Char, Comma, Enter, Space};
    let ctrl = |key| shortcut(platform, &[Modifier::Ctrl], key);
    let mut lines = vec![
        KeymapLine::new(
            "Set answer",
            "A–E · 1–5",
            "A=أ or ش · B=ب or لا · C=ج or ؤ · D=د or ي · E=هـ or ث",
        ),
        KeymapLine::new(
            "Accept suggestion / commit",
            "Enter",
            "Commits the chosen value when one is chosen",
        ),
        KeymapLine::new(
            "Apply to group",
            shortcut(platform, &[Modifier::Shift], Enter),
            "Only when the group may be confirmed at once",
        ),
        KeymapLine::new(
            "Next / previous",
            "↓ ↑ · J K",
            "J and K only when no option uses them",
        ),
        KeymapLine::new("Blank", "Backspace", ""),
        KeymapLine::new("Multiple marks", ctrl(Char('M')), "Invalid response"),
        KeymapLine::new("Unreadable", ctrl(Char('U')), "Rescan needed; never Blank"),
        KeymapLine::new(
            "Defer · Escalate · Rescan list",
            format!(
                "{} · {} · {}",
                ctrl(Char('D')),
                ctrl(Char('E')),
                ctrl(Char('R'))
            ),
            "",
        ),
        KeymapLine::new(
            "Undo",
            ctrl(Char('Z')),
            "Recorded as a new entry; nothing is erased",
        ),
        // F2 switches to the demo's originals: a real exam keeps none beside an item's crop
        if offers.demo {
            KeymapLine::new("Overlay · Original", "Space · F2", "")
        } else {
            KeymapLine::new("Overlay", "Space", "")
        },
        // the roster search: "/", or Ctrl+F, which works with single-key shortcuts off too
        KeymapLine::new(
            "Roster search · Code help",
            format!("/ or {} · F1", ctrl(Char('F'))),
            "Away from Review, F1 says where this list is",
        ),
        if offers.duplicates {
            KeymapLine::new(
                "Identity: candidate · N · D",
                "1–3 · N · D",
                "Not on roster · duplicate",
            )
        } else {
            KeymapLine::new("Identity: candidate · N", "1–3 · N", "Not on roster")
        },
        KeymapLine::new(
            "Screens",
            format!("{} … {}", ctrl(Char('1')), ctrl(Char('6'))),
            format!("Exams … Outcomes; {} opens Settings", ctrl(Comma)),
        ),
        // the search: Ctrl+K, the key its field shows, or Ctrl+F
        KeymapLine::new(
            "Exams: search · new exam",
            format!(
                "{} or {} · {}",
                ctrl(Char('K')),
                ctrl(Char('F')),
                ctrl(Char('N'))
            ),
            "↑ ↓ move table rows, Enter opens the drawer",
        ),
        // the page keys scroll the main list of these four screens; Scan, Review and Settings
        // take none
        KeymapLine::new(
            "Lists: page · top · bottom",
            "PgUp PgDn Home End",
            "Exams, Setup, Results, Outcomes; selection stays",
        ),
    ];
    if offers.folders {
        lines.push(KeymapLine::new(
            "Exams: open folder · refresh",
            format!("{} · F5", ctrl(Char('O'))),
            "Another exams folder · exams graded meanwhile",
        ));
    }
    // the demo's capture agent and previews only: a real session has neither
    if offers.demo {
        lines.push(KeymapLine::new(
            "Scan: pause · rescan list",
            format!("{} · {}", ctrl(Space), ctrl(Char('R'))),
            "",
        ));
        lines.push(KeymapLine::new(
            "Results: what-if preview",
            ctrl(Char('P')),
            "",
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(key: Key) -> String {
        key_char(key).to_string()
    }

    #[test]
    fn page_chords_use_physical_positions() {
        let c = |t: &str, ctrl, alt| page_chord(t, ctrl, alt, false);
        assert_eq!(c("n", true, false), Some(Chord::Letter('n')));
        // Ctrl+N under the Arabic (101) layout produces ى on the N position
        assert_eq!(c("ى", true, false), Some(Chord::Letter('n')));
        // Ctrl+O under the Arabic (101) layout produces خ on the O position
        assert_eq!(c("خ", true, false), Some(Chord::Letter('o')));
        assert_eq!(c(" ", true, false), Some(Chord::Space));
        assert_eq!(c("n", false, false), None);
        assert_eq!(c("n", true, true), None);
    }

    #[test]
    fn latin_letters_digits_and_arabic_select_the_same_positions() {
        for (i, latin) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            assert_eq!(option_for(latin, 5), Some(i as u8));
            assert_eq!(option_for(&latin.to_uppercase(), 5), Some(i as u8));
            assert_eq!(option_for(&(i + 1).to_string(), 5), Some(i as u8));
        }
        // typed Arabic option letters, abjad order
        for (i, ar) in ["أ", "ب", "ج", "د", "ه"].iter().enumerate() {
            assert_eq!(option_for(ar, 5), Some(i as u8), "{ar}");
        }
        assert_eq!(option_for("ا", 5), Some(0));
        // physical positions A..E under the Arabic (101) layout
        for (i, ar) in ["ش", "لا", "ؤ", "ي", "ث"].iter().enumerate() {
            assert_eq!(option_for(ar, 5), Some(i as u8), "{ar}");
        }
        assert_eq!(option_for("\u{FEFB}", 5), Some(1), "lam-alef ligature is B");
        // Arabic-Indic digits
        assert_eq!(option_for("٣", 5), Some(2));
        assert_eq!(option_for("۴", 5), Some(3));
        // out of range
        assert_eq!(option_for("f", 5), None);
        assert_eq!(option_for("6", 5), None);
        assert_eq!(option_for("0", 5), None);
        assert_eq!(option_for("و", 5), None);
    }

    #[test]
    fn layouts_never_disagree_up_to_five_options() {
        // No Arabic-101 character on positions A–E is also an abjad letter for A–E, and no
        // abjad letter for A–E sits on positions A–E: the two readings cannot conflict.
        for (pos, ar) in ARABIC_101.iter().enumerate() {
            let ab = ar
                .chars()
                .next()
                .filter(|_| ar.chars().count() == 1)
                .and_then(abjad_index);
            if let Some(ab) = ab
                && ab < 5
            {
                assert!(pos >= 5, "{ar} is abjad {ab} and sits on position {pos}");
            }
            if pos < 5 {
                assert!(ab.is_none_or(|ab| ab >= 5), "{ar} on position {pos}");
            }
        }
        // the documented overlaps on wider items: abjad wins
        assert_eq!(option_for("ب", 8), Some(1));
        assert_eq!(option_for("ا", 8), Some(0));
    }

    #[test]
    fn review_commands() {
        let m5 = KeyContext::Mark { options: 5 };
        let r = |t: &str, ctrl, shift| review_key(t, ctrl, shift, false, false, m5, true);
        assert_eq!(r(&k(Key::Return), false, false), Some(ReviewKey::Accept));
        assert_eq!(
            r(&k(Key::Return), false, true),
            Some(ReviewKey::ApplyToGroup)
        );
        assert_eq!(r(&k(Key::DownArrow), false, false), Some(ReviewKey::Next));
        assert_eq!(r(&k(Key::UpArrow), false, false), Some(ReviewKey::Previous));
        assert_eq!(r("j", false, false), Some(ReviewKey::Next));
        assert_eq!(r("k", false, false), Some(ReviewKey::Previous));
        assert_eq!(r(&k(Key::Backspace), false, false), Some(ReviewKey::Blank));
        assert_eq!(r("m", true, false), Some(ReviewKey::Multi));
        assert_eq!(
            r("ة", true, false),
            Some(ReviewKey::Multi),
            "Ctrl+M on Arabic layout"
        );
        assert_eq!(r("u", true, false), Some(ReviewKey::Unreadable));
        assert_eq!(r("d", true, false), Some(ReviewKey::Defer));
        assert_eq!(
            r("ي", true, false),
            Some(ReviewKey::Defer),
            "Ctrl+D on Arabic layout"
        );
        assert_eq!(r("e", true, false), Some(ReviewKey::Escalate));
        assert_eq!(r("r", true, false), Some(ReviewKey::Rescan));
        assert_eq!(r("z", true, false), Some(ReviewKey::Undo));
        assert_eq!(r("ئ", true, false), Some(ReviewKey::Undo));
        assert_eq!(r(" ", false, false), Some(ReviewKey::ToggleOverlay));
        assert_eq!(
            r(&k(Key::F2), false, false),
            Some(ReviewKey::ToggleOriginal)
        );
        assert_eq!(r(&k(Key::F1), false, false), Some(ReviewKey::Help));
        assert_eq!(r("/", false, false), Some(ReviewKey::Search));
        assert_eq!(r("b", false, false), Some(ReviewKey::Option(1)));
        assert_eq!(r("b", true, false), None, "Ctrl+B is not bound");
        assert_eq!(
            review_key(
                "b",
                false,
                false,
                true,
                false,
                KeyContext::Mark { options: 5 },
                true
            ),
            None,
            "no Alt bindings"
        );
    }

    #[test]
    fn single_key_switch_disables_character_keys_only() {
        let r = |t: &str, ctrl| {
            review_key(
                t,
                ctrl,
                false,
                false,
                false,
                KeyContext::Mark { options: 5 },
                false,
            )
        };
        assert_eq!(r("b", false), None);
        assert_eq!(r("/", false), None);
        assert_eq!(r(&k(Key::Return), false), Some(ReviewKey::Accept));
        assert_eq!(r("m", true), Some(ReviewKey::Multi));
        assert_eq!(r(&k(Key::DownArrow), false), Some(ReviewKey::Next));
    }

    #[test]
    fn j_and_k_belong_to_options_on_wide_items() {
        assert_eq!(
            review_key(
                "j",
                false,
                false,
                false,
                false,
                KeyContext::Mark { options: 10 },
                true
            ),
            Some(ReviewKey::Option(9))
        );
        assert_eq!(
            review_key(
                "k",
                false,
                false,
                false,
                false,
                KeyContext::Mark { options: 10 },
                true
            ),
            Some(ReviewKey::Previous)
        );
        assert_eq!(
            review_key(
                "k",
                false,
                false,
                false,
                false,
                KeyContext::Mark { options: 11 },
                true
            ),
            Some(ReviewKey::Option(10))
        );
    }

    #[test]
    fn identity_context_uses_digits_and_n_d() {
        let id = KeyContext::Identity { candidates: 3 };
        let r = |t: &str| review_key(t, false, false, false, false, id, true);
        assert_eq!(r("1"), Some(ReviewKey::Candidate(0)));
        assert_eq!(r("٣"), Some(ReviewKey::Candidate(2)));
        assert_eq!(r("4"), None);
        assert_eq!(r("n"), Some(ReviewKey::NotOnRoster));
        assert_eq!(
            r("ى"),
            Some(ReviewKey::NotOnRoster),
            "N on the Arabic layout"
        );
        assert_eq!(r("d"), Some(ReviewKey::Duplicate));
        assert_eq!(r("a"), None);
        assert_eq!(r("j"), Some(ReviewKey::Next));
        let notice = |t: &str| review_key(t, false, false, false, false, KeyContext::Notice, true);
        assert_eq!(notice("a"), None);
        assert_eq!(notice(&k(Key::Return)), Some(ReviewKey::Accept));
    }

    #[test]
    fn only_typed_characters_are_entries() {
        for key in [
            Key::Shift,
            Key::ShiftR,
            Key::CapsLock,
            Key::Meta,
            Key::Escape,
            Key::RightArrow,
            Key::UpArrow,
            Key::Home,
            Key::F1,
        ] {
            assert!(!typed_entry(&k(key)), "{key:?}");
        }
        for text in ["b", "B", "*", "د", "3", "٣", "لا"] {
            assert!(typed_entry(text), "{text}");
        }
        assert!(!typed_entry(""));
    }

    #[test]
    fn global_navigation() {
        let g = |t: &str, ctrl| global_key(t, ctrl, false, false, false);
        assert_eq!(g("1", true), Some(GlobalKey::Screen(0)));
        assert_eq!(g("٤", true), Some(GlobalKey::Screen(3)));
        assert_eq!(g("6", true), Some(GlobalKey::Screen(5)));
        assert_eq!(g("7", true), None);
        assert_eq!(g(",", true), Some(GlobalKey::Settings));
        assert_eq!(g("1", false), None);
        assert_eq!(g(&k(Key::Escape), false), Some(GlobalKey::Dismiss));
        assert_eq!(g(&k(Key::F5), false), Some(GlobalKey::Refresh));
        assert_eq!(g(&k(Key::F5), true), None);
        assert_eq!(g(&k(Key::F1), false), Some(GlobalKey::Help));
        assert_eq!(g(&k(Key::F1), true), None);
    }

    #[test]
    fn the_page_keys_scroll_with_no_modifier() {
        // PageUp, PageDown, Home and End scroll the screen's main list; with Ctrl, Shift, Alt or
        // Meta held they are no command
        for (key, to) in [
            (Key::PageUp, Scroll::Up),
            (Key::PageDown, Scroll::Down),
            (Key::Home, Scroll::Top),
            (Key::End, Scroll::Bottom),
        ] {
            let t = k(key);
            assert_eq!(
                global_key(&t, false, false, false, false),
                Some(GlobalKey::Scroll(to)),
                "{key:?}"
            );
            for (ctrl, shift, alt, meta) in [
                (true, false, false, false),
                (false, true, false, false),
                (false, false, true, false),
                (false, false, false, true),
            ] {
                assert_eq!(
                    global_key(&t, ctrl, shift, alt, meta),
                    None,
                    "{key:?} ctrl {ctrl} shift {shift} alt {alt} meta {meta}"
                );
            }
        }
    }

    #[test]
    fn meta_is_no_part_of_any_binding() {
        // On a Mac Slint gives the Control key as Meta and the Command key as Ctrl: Control+D
        // chose answer D there. Every key bound without Meta, the Ctrl chords included, is no
        // command with it (Shift or not), as with Alt.
        let m5 = KeyContext::Mark { options: 5 };
        let id = KeyContext::Identity { candidates: 3 };
        let mut review: Vec<(String, bool, KeyContext)> = Vec::new();
        // option keys, letter commands and signs
        for t in ["d", "2", "ج", "ش", "j", "k", "/", "+", "-"] {
            review.push((t.into(), false, m5));
        }
        for key in [
            Key::Return,
            Key::Backspace,
            Key::DownArrow,
            Key::UpArrow,
            Key::Space,
            Key::F1,
            Key::F2,
        ] {
            review.push((k(key), false, m5));
        }
        // the Ctrl chords (ة and ي are M and D under the Arabic layout)
        for t in ["m", "u", "d", "e", "r", "z", "f", "ة", "ي"] {
            review.push((t.into(), true, m5));
        }
        // the identity keys: candidates, not on roster, duplicate
        for t in ["1", "٣", "n", "d"] {
            review.push((t.into(), false, id));
        }
        for (t, ctrl, context) in &review {
            for shift in [false, true] {
                let press = |meta| review_key(t, *ctrl, shift, false, meta, *context, true);
                assert!(press(false).is_some(), "{t:?} ctrl {ctrl} shift {shift}");
                assert_eq!(press(true), None, "Meta+{t:?} ctrl {ctrl} shift {shift}");
            }
        }
        // the window's keys and the screens' Ctrl chords
        let window = [
            (k(Key::Escape), false),
            (k(Key::F5), false),
            (k(Key::F1), false),
            ("1".into(), true),
            (",".into(), true),
        ];
        for (t, ctrl) in &window {
            assert!(global_key(t, *ctrl, false, false, false).is_some(), "{t:?}");
            assert_eq!(global_key(t, *ctrl, false, false, true), None, "Meta+{t:?}");
        }
        for t in ["n", "ى", "k", "o", " "] {
            assert!(page_chord(t, true, false, false).is_some(), "{t:?}");
            assert_eq!(page_chord(t, true, false, true), None, "Ctrl+Meta+{t:?}");
        }
    }

    #[test]
    fn the_keymap_lists_the_keys_its_backend_takes() {
        let said = |platform, offers| {
            lines(platform, offers)
                .into_iter()
                .map(|l| (l.action, l.keys, l.note))
                .collect::<Vec<_>>()
        };
        let line = |action: &str, keys: &str, note: &str| {
            (action.to_string(), keys.to_string(), note.to_string())
        };
        // the keys every backend takes, as Windows writes them; Overlay and the identity line
        // take more where the backend does
        let every = |overlay, identity| {
            vec![
                line(
                    "Set answer",
                    "A–E · 1–5",
                    "A=أ or ش · B=ب or لا · C=ج or ؤ · D=د or ي · E=هـ or ث",
                ),
                line(
                    "Accept suggestion / commit",
                    "Enter",
                    "Commits the chosen value when one is chosen",
                ),
                line(
                    "Apply to group",
                    "Shift+Enter",
                    "Only when the group may be confirmed at once",
                ),
                line(
                    "Next / previous",
                    "↓ ↑ · J K",
                    "J and K only when no option uses them",
                ),
                line("Blank", "Backspace", ""),
                line("Multiple marks", "Ctrl+M", "Invalid response"),
                line("Unreadable", "Ctrl+U", "Rescan needed; never Blank"),
                line(
                    "Defer · Escalate · Rescan list",
                    "Ctrl+D · Ctrl+E · Ctrl+R",
                    "",
                ),
                line(
                    "Undo",
                    "Ctrl+Z",
                    "Recorded as a new entry; nothing is erased",
                ),
                overlay,
                line(
                    "Roster search · Code help",
                    "/ or Ctrl+F · F1",
                    "Away from Review, F1 says where this list is",
                ),
                identity,
                line(
                    "Screens",
                    "Ctrl+1 … Ctrl+6",
                    "Exams … Outcomes; Ctrl+comma opens Settings",
                ),
                line(
                    "Exams: search · new exam",
                    "Ctrl+K or Ctrl+F · Ctrl+N",
                    "↑ ↓ move table rows, Enter opens the drawer",
                ),
                line(
                    "Lists: page · top · bottom",
                    "PgUp PgDn Home End",
                    "Exams, Setup, Results, Outcomes; selection stays",
                ),
            ]
        };
        // the real core: exams folders, no original beside a crop, no duplicate recorded
        let mut real = every(
            line("Overlay", "Space", ""),
            line("Identity: candidate · N", "1–3 · N", "Not on roster"),
        );
        real.push(line(
            "Exams: open folder · refresh",
            "Ctrl+O · F5",
            "Another exams folder · exams graded meanwhile",
        ));
        let core = Offers {
            folders: true,
            demo: false,
            duplicates: false,
        };
        assert_eq!(said(Platform::Windows, core), real);
        // the demo: its originals, duplicates, capture agent and previews, and no folder
        let mut demo = every(
            line("Overlay · Original", "Space · F2", ""),
            line(
                "Identity: candidate · N · D",
                "1–3 · N · D",
                "Not on roster · duplicate",
            ),
        );
        demo.push(line("Scan: pause · rescan list", "Ctrl+Space · Ctrl+R", ""));
        demo.push(line("Results: what-if preview", "Ctrl+P", ""));
        let invented = Offers {
            folders: false,
            demo: true,
            duplicates: true,
        };
        assert_eq!(said(Platform::Windows, invented), demo);
        assert_eq!(said(Platform::Linux, invented), demo);
        // a Mac writes the same keys in its own words
        let mac = |t: &str| {
            t.replace("Ctrl+comma", "⌘,")
                .replace("Ctrl+", "⌘")
                .replace("Shift+", "⇧")
        };
        let demo_on_a_mac: Vec<_> = demo
            .iter()
            .map(|(a, k, n)| (a.clone(), mac(k), mac(n)))
            .collect();
        assert_eq!(said(Platform::MacOs, invented), demo_on_a_mac);
    }
}
