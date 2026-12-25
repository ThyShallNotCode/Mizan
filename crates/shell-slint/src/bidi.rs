//! Direction marks for the names and folders the window's sentences hold.
//!
//! The window writes English sentences; the course code and title of an exam, and the folders
//! of a path, may be written in Arabic. Laid out by Unicode's bidirectional algorithm, a
//! right-to-left run takes the neutral characters that touch it (a space, a colon, a count, the
//! separator between two Arabic folders) into its own direction, and a sentence that begins
//! with one runs right to left as a whole. "Opened …\مقررات\الاختبارات: 3 exams" would show its
//! count inside the folder's name and its two folders swapped, and an Arabic exam's "… is being
//! graded" would read from the right.
//!
//! [`isolate`] makes a name a run of its own (FSI … PDI): the sentence around it reads left to
//! right, its words after the name, and the name keeps its own direction. [`path_text`] makes a
//! path one left-to-right run (LRI … PDI) with a left-to-right mark after each separator, so its
//! folders stay in their order, each in its own direction. Text with no right-to-left letter,
//! and no direction mark of its own, needs neither and is left as it is.
//!
//! The marks have no glyph and take no room: the toolkit's text layout shapes no format
//! character. They are for what the window shows only: an export, a file name or the console
//! never carries them ([`plain`]).

/// First strong isolate: what follows, up to [`PDI`], takes the direction of its first letter,
/// apart from the text around it.
const FSI: char = '\u{2068}';
/// Left-to-right isolate: what follows, up to [`PDI`], runs left to right, apart from the text
/// around it.
const LRI: char = '\u{2066}';
/// Pop directional isolate: ends the run an [`FSI`] or an [`LRI`] began.
const PDI: char = '\u{2069}';
/// Left-to-right mark: a left-to-right letter with no glyph.
const LRM: char = '\u{200E}';

/// Whether `text` holds a letter or a digit written right to left (Hebrew, Arabic, Syriac,
/// Thaana, N'Ko and the other scripts of their blocks, their presentation forms, and the
/// right-to-left blocks beyond the first plane), or a direction mark of its own (a right-to-left
/// mark, an embedding, an override or an isolate), whose reach a run of its own ends.
fn right_to_left(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{0590}'..='\u{08FF}'
                | '\u{FB1D}'..='\u{FDFF}'
                | '\u{FE70}'..='\u{FEFE}'
                | '\u{10800}'..='\u{10FFF}'
                | '\u{1E800}'..='\u{1EFFF}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
    })
}

/// `name` as a run of its own in a sentence (FSI … PDI) when it holds right-to-left text (a
/// letter or digit written right to left, or a direction mark of its own): "احص 101 اختبار
/// قصير is being graded" then reads left to right, its words after the name, which keeps its
/// own direction. Any other name is given back as it is.
pub fn isolate(name: &str) -> String {
    if right_to_left(name) {
        format!("{FSI}{name}{PDI}")
    } else {
        name.to_string()
    }
}

/// `path`, as the window writes it, as one left-to-right run in a sentence when it holds
/// right-to-left text, as [`isolate`] says: LRI, the path with a left-to-right mark after each
/// separator, PDI. Its folders then stay in their order, each in its own direction, and what
/// follows the path (": 3 exams") stays out of it. Any other path is given back as it is.
pub fn path_text(path: &str) -> String {
    if !right_to_left(path) {
        return path.to_string();
    }
    let mut text = String::from(LRI);
    for c in path.chars() {
        text.push(c);
        if std::path::is_separator(c) {
            text.push(LRM);
        }
    }
    text.push(PDI);
    text
}

/// `text` without direction isolates and left-to-right marks ([`isolate`], [`path_text`]): for
/// text that leaves the window, and for comparing a sentence whole.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(*c, '\u{2066}'..='\u{2069}' | LRM))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An exam named in Arabic, or partly, is a run of its own, and so is a name holding Hebrew,
    /// Arabic-Indic digits, a presentation form or a direction mark of its own (an override,
    /// which the run ends with the name); a name in Latin letters, digits and punctuation is
    /// left as it is.
    #[test]
    fn a_name_written_right_to_left_is_a_run_of_its_own() {
        assert_eq!(
            isolate("احص 101 اختبار قصير"),
            "\u{2068}احص 101 اختبار قصير\u{2069}"
        );
        assert_eq!(isolate("CS 213 اختبار"), "\u{2068}CS 213 اختبار\u{2069}");
        for name in ["מבחן 1", "CS ٢١٣", "\u{FEFB}", "Quiz\u{202E}1"] {
            assert_eq!(isolate(name), format!("\u{2068}{name}\u{2069}"), "{name}");
        }
        for name in ["CS 213 Quiz 1", "Another exam", "Prüfung – 2 (é)", ""] {
            assert_eq!(isolate(name), name);
        }
    }

    /// A path written in Arabic is one left-to-right run, a left-to-right mark after each
    /// separator, whether whole or shortened as the status bar shortens it; a path in Latin
    /// letters is left as it is.
    #[test]
    fn a_path_written_right_to_left_keeps_its_folders_in_order() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            path_text(&format!("D:{sep}مقررات{sep}الاختبارات")),
            format!("\u{2066}D:{sep}\u{200E}مقررات{sep}\u{200E}الاختبارات\u{2069}")
        );
        assert_eq!(
            path_text(&format!("…{sep}exams{sep}احص-101-اختبار-قصير")),
            format!("\u{2066}…{sep}\u{200E}exams{sep}\u{200E}احص-101-اختبار-قصير\u{2069}")
        );
        let latin = format!("~{sep}OMR Exams{sep}cs-213-quiz-1");
        assert_eq!(path_text(&latin), latin);
    }

    /// Plain text keeps everything but the marks: a sentence reads as it was written.
    #[test]
    fn plain_text_leaves_out_the_marks() {
        assert_eq!(
            plain(
                "Opened \u{2066}D:/\u{200E}مقررات/\u{200E}الاختبارات\u{2069}: 1 exam; \
                 \u{2068}احص 101\u{2069} is selected"
            ),
            "Opened D:/مقررات/الاختبارات: 1 exam; احص 101 is selected"
        );
        assert_eq!(plain("CS 213 Quiz 1 is graded"), "CS 213 Quiz 1 is graded");
    }
}
