//! Motion: every animation in the window's markup takes its time from the theme's three
//! durations, which the Reduce motion setting turns to 0 ms, and nothing else in the markup moves
//! on its own: no time written out, no timer, no scaled or turned element, no scroll the toolkit
//! may glide. The guard reads `ui/**/*.slint`, and samples show what it refuses and what it lets
//! through; a second guard finds every fill that answers the pointer and checks that it answers
//! a press too, a third that the icon button shows the pointer as a button does, a fourth that no
//! text is set below 11 px, and a fifth that a magnified scan crop shows the scan's own pixels.
//! On the motion and pixel bench
//! (`support::stage`: the demo shell drawn by the software renderer on a clock the test moves),
//! each kind of button shows its rest, hover and pressed fills, every control that takes a press
//! shows it at once, an empty key cell's mark darkens while pressed, a hovered button takes the
//! fast duration to its hover fill, a key stops the hover fades until a click on a button, the
//! action a screen reader takes on a button or an icon button stops the fades as a key does, a
//! switch moves at once by a key and over the base duration by a click, a switch moved by its
//! accessible action lands at once under a resting pointer, a theme switch lands at
//! once, a progress bar moves to a new value at an even pace, a meter bar keeps up with a window
//! resize, Review's progress and a CLO's share land at once after a key, a disabled button and a
//! disabled text field look disabled to their edge and key hint, a cell being edited shows its
//! edge, a press and a release on a button click it, the stage lays the window out again at a new
//! size, the wheel scrolls the list under the pointer, a control of the New exam card, of the Exams
//! drawer's details or of Settings' cards that the keyboard reaches out of view comes into view at
//! once (in Settings with its focus ring and clear of the fade), an icon-only button shows its
//! label in a tooltip once the pointer has rested on it for half a second, a special decision chip
//! is never narrower than its glyph and word, only a marks decision chip draws a mark glyph, the
//! Blank glyph can be seen on a light chip, a floating bar or card fades in when the pointer opens
//! it and shows at once when a key opens it or Reduce motion is on, the close dialog shows at once,
//! and an Exams row's bar lands at once when the row shows another exam. Synthetic data only.

mod support;

use i_slint_backend_testing::{ElementHandle, ElementQuery};
use shell_slint::screenshot::{HEIGHT, MIN_HEIGHT, MIN_WIDTH, WIDTH};
use shell_slint::ui::{
    App, AppWindow, ExamsVM, FieldHint, Page, ResultsVM, ReviewVM, ScanVM, Theme,
};
use slint::platform::Key;
use slint::{Color, ComponentHandle, Model};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use support::a11::{
    by_label, centre, click, hover, key, leave, one, press_on, release_at, release_on, settle,
    special, tab, type_text, undo_label, wheel, with_prefix,
};
use support::stage::{Frame, Rgb, Stage, between, rgb, stage};

// ---------------------------------------------------------------- the guard

/// The theme's durations: the only times an animation takes, each 0 ms while Reduce motion is on.
const DURATIONS: [&str; 3] = [
    "Theme.duration-fast",
    "Theme.duration-base",
    "Theme.duration-slow",
];

/// The curves an animation may take: those of the `Motion` global in theme.slint.
const EASINGS: &[&str] = &[
    "Motion.ease-enter",
    "Motion.ease-move",
    "Motion.ease-state",
    "Motion.ease-progress",
];

/// Every `animate` block the markup holds, by file, component and what it animates (two
/// properties in one block are one block). Any other block fails the guard until it is listed.
const ANIMATIONS: &[(&str, &str, &str)] = &[
    ("theme.slint", "Button", "background"),
    ("theme.slint", "IconButton", "background"),
    ("theme.slint", "ProgressBar", "shown"), // the value its fill shows
    ("theme.slint", "MeterBar", "shown"),
    ("theme.slint", "FloatingSurface", "opacity"),
    ("widgets.slint", "Switch", "background"), // the track
    ("widgets.slint", "Switch", "x"),          // the knob's place
    ("widgets.slint", "Switch", "background"), // the knob's colour
];

/// The `.slint` files under `ui/`, each by its path below `ui/` (with `/`) and its text.
fn markup() -> Vec<(String, String)> {
    fn slint_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).expect("ui folder") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                slint_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "slint") {
                out.push(p);
            }
        }
    }
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    slint_files(&ui, &mut files);
    files.sort();
    assert!(files.len() > 5, "{files:?}");
    files
        .into_iter()
        .map(|p| {
            let name = p.strip_prefix(&ui).expect("below ui").to_string_lossy();
            (
                name.replace('\\', "/"),
                std::fs::read_to_string(&p).expect("read"),
            )
        })
        .collect()
}

/// Whether `c` may be part of a Slint name (a name may hold `-`).
fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// `text` with its comments and the insides of its strings blanked (a space for each character,
/// line ends kept): the code alone, each part where it was.
fn code_only(text: &str) -> Vec<char> {
    #[derive(Clone, Copy)]
    enum In {
        Code,
        Text,
        // `\{…}` inside a text, with the braces opened in it
        Embedded(usize),
    }
    let chars: Vec<char> = text.chars().collect();
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    let mut out = Vec::with_capacity(chars.len());
    let mut stack = vec![In::Code];
    let mut i = 0;
    while i < chars.len() {
        let (c, next) = (chars[i], chars.get(i + 1).copied());
        match *stack.last().expect("code at the bottom") {
            In::Code if c == '/' && next == Some('/') => {
                while i < chars.len() && chars[i] != '\n' {
                    out.push(' ');
                    i += 1;
                }
                continue;
            }
            In::Code if c == '/' && next == Some('*') => {
                let end = (i + 2..chars.len().saturating_sub(1))
                    .find(|&j| chars[j] == '*' && chars[j + 1] == '/')
                    .map_or(chars.len(), |j| j + 2);
                out.extend(chars[i..end].iter().map(|&c| blank(c)));
                i = end;
                continue;
            }
            In::Code => {
                if c == '"' {
                    stack.push(In::Text);
                    out.push(' ');
                } else {
                    out.push(c);
                }
            }
            In::Text if c == '\\' => {
                // an escaped character, or the start of `\{…}`
                if next == Some('{') {
                    stack.push(In::Embedded(0));
                }
                out.push(' ');
                if let Some(n) = next {
                    out.push(blank(n));
                }
                i += 2;
                continue;
            }
            In::Text => {
                if c == '"' {
                    stack.pop();
                }
                out.push(blank(c));
            }
            In::Embedded(open) => {
                match c {
                    '"' => stack.push(In::Text),
                    '{' => *stack.last_mut().expect("embedded") = In::Embedded(open + 1),
                    '}' if open == 0 => {
                        stack.pop();
                    }
                    '}' => *stack.last_mut().expect("embedded") = In::Embedded(open - 1),
                    _ => {}
                }
                out.push(blank(c));
            }
        }
        i += 1;
    }
    out
}

/// The names and numbers of `code`, each with where it starts.
fn words(code: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if !is_name(code[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < code.len() && is_name(code[i]) {
            i += 1;
        }
        out.push((start, code[start..i].iter().collect()));
    }
    out
}

/// The times written out in `code`, other than 0 (`150ms`, `2s`, `0.5s`), each with where it
/// starts.
fn times(code: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, &c) in code.iter().enumerate() {
        let starts = c.is_ascii_digit()
            && match i.checked_sub(1).map(|p| code[p]) {
                None => true,
                // a minus sign, not a dash inside a name
                Some('-') => i < 2 || !is_name(code[i - 2]),
                Some(b) => !is_name(b) && b != '.' && b != '#',
            };
        if !starts {
            continue;
        }
        let end = (i..code.len())
            .find(|&j| !(code[j].is_ascii_digit() || code[j] == '.'))
            .unwrap_or(code.len());
        let unit = match (code.get(end).copied(), code.get(end + 1).copied()) {
            (Some('m'), Some('s')) => 2,
            (Some('s'), _) => 1,
            _ => continue,
        };
        if code.get(end + unit).is_some_and(|&c| is_name(c)) {
            continue;
        }
        let number: String = code[i..end].iter().collect();
        if number.parse::<f64>().is_ok_and(|n| n != 0.0) {
            out.push((i, code[i..end + unit].iter().collect()));
        }
    }
    out
}

/// One `animate` block: where it starts, the component it is in, what it animates and its fields
/// (`duration`, `easing`, …).
struct Block {
    at: usize,
    component: String,
    animates: String,
    fields: Vec<(String, String)>,
}

/// The `animate` blocks of `code`.
fn blocks(code: &[char]) -> Vec<Block> {
    let words = words(code);
    let mut out = Vec::new();
    for (n, (at, word)) in words.iter().enumerate() {
        if word != "animate" {
            continue;
        }
        let after = at + word.len();
        let Some(open) = (after..code.len()).find(|&i| code[i] == '{') else {
            continue;
        };
        let mut depth = 0;
        let Some(close) = (open..code.len()).find(|&i| {
            match code[i] {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            depth == 0
        }) else {
            continue;
        };
        let animates = code[after..open]
            .iter()
            .collect::<String>()
            .split(',')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(", ");
        let body: String = code[open + 1..close].iter().collect();
        let fields = body
            .split(';')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(|f| {
                let (k, v) = f.split_once(':').unwrap_or((f, ""));
                (k.trim().to_string(), v.trim().to_string())
            })
            .collect();
        let component = words[..n]
            .iter()
            .rposition(|(_, w)| w == "component")
            .and_then(|k| words.get(k + 1))
            .map(|(_, w)| w.clone())
            .unwrap_or_default();
        out.push(Block {
            at: *at,
            component,
            animates,
            fields,
        });
    }
    out
}

/// The theme duration a line of theme.slint declares, when it declares it the way Reduce motion
/// stops it: `out property <duration> duration-fast: self.reduce-motion ? 0ms : 120ms;`.
fn token_line(line: &str) -> Option<&'static str> {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    DURATIONS.into_iter().find(|token| {
        let name = token.trim_start_matches("Theme.");
        line.strip_prefix(&format!(
            "out property <duration> {name}: self.reduce-motion ? 0ms : "
        ))
        .and_then(|rest| rest.strip_suffix("ms;"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Whether an animation's duration is the theme's: one of its durations, or a condition that
/// gives one of them or 0 ms.
fn theme_time(value: &str) -> bool {
    let value = value.trim();
    if DURATIONS.contains(&value) {
        return true;
    }
    let Some((head, otherwise)) = value.rsplit_once(':') else {
        return false;
    };
    let Some((condition, then)) = head.rsplit_once('?') else {
        return false;
    };
    let (then, otherwise) = (then.trim(), otherwise.trim());
    !condition.contains([':', '?'])
        && ((DURATIONS.contains(&then) && otherwise == "0ms")
            || (then == "0ms" && DURATIONS.contains(&otherwise)))
}

/// The toolkit's calls that scroll to a place, each told by its last argument whether to jump
/// (`ScrollBehavior.instant`) or to glide (`ScrollBehavior.smooth`).
const SCROLLS: [&str; 3] = ["ensure-visible", "ensure-row-visible", "scroll-to"];

/// The scrolls in `code` the toolkit may glide, each with where it starts and what it is: a
/// `ScrollBehavior.smooth`, or a call of [`SCROLLS`] not told `ScrollBehavior.instant` (a name may
/// be written with `_` for `-`; a function, callback or handler of the name is not a call).
fn gliding_scrolls(code: &[char]) -> Vec<(usize, String)> {
    let words = words(code);
    let next = |from: usize| (from..code.len()).find(|&i| !code[i].is_whitespace());
    let mut out = Vec::new();
    for (n, (at, word)) in words.iter().enumerate() {
        let end = at + word.len();
        if word == "ScrollBehavior"
            && let Some((then, value)) = words.get(n + 1)
            && value == "smooth"
            && code[end..*then]
                .iter()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                == "."
        {
            out.push((*at, "ScrollBehavior.smooth".to_string()));
            continue;
        }
        let call = word.replace('_', "-");
        let declared = n
            .checked_sub(1)
            .is_some_and(|p| ["function", "callback"].contains(&words[p].1.as_str()));
        if !SCROLLS.contains(&call.as_str()) || declared {
            continue;
        }
        let Some(open) = next(end).filter(|&i| code[i] == '(') else {
            continue;
        };
        // the closing bracket, and where the last argument starts
        let mut depth = 0;
        let mut last = open + 1;
        let Some(close) = (open..code.len()).find(|&i| {
            match code[i] {
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                ',' if depth == 1 => last = i + 1,
                _ => {}
            }
            depth == 0
        }) else {
            continue;
        };
        if next(close + 1).is_some_and(|i| code[i..].starts_with(&['=', '>'])) {
            continue;
        }
        let how: String = code[last..close]
            .iter()
            .filter(|c| !c.is_whitespace())
            .collect();
        if how != "ScrollBehavior.instant" {
            out.push((*at, format!("{call}() scrolls with `{how}`")));
        }
    }
    out
}

/// What breaks the motion rules in `files` (each by its name below `ui/` and its text), one line
/// each, given the `animate` blocks they may hold.
fn motion_faults(files: &[(String, String)], animations: &[(&str, &str, &str)]) -> Vec<String> {
    let mut faults = Vec::new();
    for (file, component, animates) in animations {
        if !files.iter().any(|(name, _)| name.as_str() == *file) {
            faults.push(format!(
                "the list holds {component} {animates} in {file}, which is not there"
            ));
        }
    }
    for (name, text) in files {
        let code = code_only(text);
        let line = |at: usize| code[..at].iter().filter(|&&c| c == '\n').count() + 1;
        // the theme's durations, each 0 ms while Reduce motion is on
        let mut declared = Vec::new();
        if name == "theme.slint" {
            let lines: Vec<String> = code
                .iter()
                .collect::<String>()
                .lines()
                .map(str::to_string)
                .collect();
            for token in DURATIONS {
                match lines.iter().position(|l| token_line(l) == Some(token)) {
                    Some(n) => declared.push(n + 1),
                    None => faults.push(format!(
                        "{name}: {token} is not `self.reduce-motion ? 0ms : <time>`, so Reduce \
                         motion cannot stop what takes it"
                    )),
                }
            }
        }
        for (at, time) in times(&code) {
            if !declared.contains(&line(at)) {
                faults.push(format!(
                    "{name}:{}: {time} is written out, so Reduce motion cannot stop it: take one \
                     of the theme's durations",
                    line(at)
                ));
            }
        }
        for (at, word) in words(&code) {
            let why = match word.as_str() {
                "Timer" => {
                    "a timer moves things outside the theme: an animation is an `animate` block \
                     on one of the theme's durations"
                }
                "animation-tick" => {
                    "animation-tick() moves with time, and Reduce motion cannot stop it"
                }
                w if w.starts_with("transform-scale") || w.starts_with("transform-rotation") => {
                    "the software renderer draws no transform, while the toolkit moves clicks \
                     with it"
                }
                _ => continue,
            };
            faults.push(format!("{name}:{}: {word}: {why}", line(at)));
        }
        for (at, scroll) in gliding_scrolls(&code) {
            faults.push(format!(
                "{name}:{}: {scroll}: the toolkit may glide this scroll, and Reduce motion cannot \
                 stop it: scroll with ScrollBehavior.instant",
                line(at)
            ));
        }
        let held = blocks(&code);
        for b in &held {
            let at = format!(
                "{name}:{} ({} animates {})",
                line(b.at),
                b.component,
                b.animates
            );
            match b.fields.iter().find(|(k, _)| k == "duration") {
                None => faults.push(format!("{at}: no duration")),
                Some((_, v)) if !theme_time(v) => faults.push(format!(
                    "{at}: takes `{v}`, not one of {DURATIONS:?} or `condition ? <one> : 0ms`"
                )),
                Some(_) => {}
            }
            if let Some((_, v)) = b.fields.iter().find(|(k, _)| k == "easing")
                && !EASINGS.contains(&v.as_str())
            {
                faults.push(format!("{at}: eases with `{v}`, not one of {EASINGS:?}"));
            }
        }
        let mut found: Vec<(String, String)> = held
            .iter()
            .map(|b| (b.component.clone(), b.animates.clone()))
            .collect();
        let mut listed: Vec<(String, String)> = animations
            .iter()
            .filter(|(f, _, _)| *f == name.as_str())
            .map(|(_, c, a)| (c.to_string(), a.to_string()))
            .collect();
        found.sort();
        listed.sort();
        if found != listed {
            let show = |v: &[(String, String)]| {
                v.iter()
                    .map(|(c, a)| format!("{c} {a}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            faults.push(format!(
                "{name} holds {} animate blocks [{}], the list {} [{}]",
                found.len(),
                show(&found),
                listed.len(),
                show(&listed)
            ));
        }
    }
    faults
}

/// The faults of one sample file.
fn faults_in(name: &str, text: &str, animations: &[(&str, &str, &str)]) -> Vec<String> {
    motion_faults(&[(name.to_string(), text.to_string())], animations)
}

/// Every animation in the markup takes its time from the theme, so the Reduce motion setting
/// stops it, and nothing else in the markup moves on its own.
#[test]
fn every_animation_takes_its_time_from_the_theme() {
    let faults = motion_faults(&markup(), ANIMATIONS);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// What the guard refuses, each in a sample of its own, and the fault it names.
#[test]
fn the_motion_guard_refuses_motion_outside_the_theme() {
    type Sample<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str, &'a str)], &'a str);
    let samples: [Sample; 14] = [
        (
            "a time written in an animation",
            "animate opacity { duration: 150ms; }",
            &[("sample.slint", "Sample", "opacity")],
            "takes `150ms`",
        ),
        (
            "an animation without a duration",
            "animate x { }",
            &[("sample.slint", "Sample", "x")],
            "no duration",
        ),
        (
            "a curve that is not the theme's",
            "animate background { duration: Theme.duration-fast; easing: ease-in-out; }",
            &[("sample.slint", "Sample", "background")],
            "ease-in-out",
        ),
        (
            "a built-in curve the theme has a name for",
            "animate width { duration: Theme.duration-slow; easing: ease-out; }",
            &[("sample.slint", "Sample", "width")],
            "eases with `ease-out`",
        ),
        ("a timer", "Timer { }", &[], "Timer"),
        (
            "a scaled element",
            "Rectangle { transform-scale: 0.97; }",
            &[],
            "transform-scale",
        ),
        (
            "a turned element",
            "Rectangle { transform-rotation: 2deg; }",
            &[],
            "transform-rotation",
        ),
        (
            "the animation tick",
            "property <duration> now: animation-tick();",
            &[],
            "animation-tick",
        ),
        (
            "a time written in a property",
            "in property <duration> fade: 180ms;",
            &[],
            "180ms is written out",
        ),
        (
            "a time behind a condition",
            "animate x { duration: root.visible ? 90ms : 0ms; }",
            &[("sample.slint", "Sample", "x")],
            "90ms is written out",
        ),
        (
            "the toolkit's gliding scroll",
            "property <ScrollBehavior> how: ScrollBehavior . smooth;",
            &[],
            "ScrollBehavior.smooth",
        ),
        (
            "a list that glides to its row",
            "function show(row: int) { lv.ensure-row-visible(row, ScrollBehavior.smooth); }",
            &[],
            "ensure-row-visible() scrolls with `ScrollBehavior.smooth`",
        ),
        (
            "a scroll that may glide",
            "function show() { self.ensure-visible(root.how); }",
            &[],
            "ensure-visible() scrolls with `root.how`",
        ),
        (
            "a scroll to a point, its name written with underscores",
            "function top() { flick.scroll_to({ x: 0px, y: 0px }, root.how); }",
            &[],
            "scroll-to() scrolls with `root.how`",
        ),
    ];
    for (what, body, animations, names) in samples {
        let text = format!("component Sample inherits Rectangle {{\n    {body}\n}}\n");
        let faults = faults_in("sample.slint", &text, animations);
        assert!(
            faults.iter().any(|f| f.contains(names)),
            "{what}: {faults:?}"
        );
    }
    // a theme duration that Reduce motion cannot stop
    let theme = "export global Theme {
    in-out property <bool> reduce-motion: false;
    out property <duration> duration-fast: 120ms;
    out property <duration> duration-base: self.reduce-motion ? 0ms : 180ms;
    out property <duration> duration-slow: self.reduce-motion ? 0ms : 260ms;
}
";
    let faults = faults_in("theme.slint", theme, &[]);
    assert!(
        faults
            .iter()
            .any(|f| f.contains("Theme.duration-fast is not"))
            && faults.iter().any(|f| f.contains("120ms is written out")),
        "{faults:?}"
    );
    // one block more in widgets.slint
    let (name, widgets) = markup()
        .into_iter()
        .find(|(n, _)| n == "widgets.slint")
        .expect("widgets.slint");
    let listed: Vec<_> = ANIMATIONS
        .iter()
        .copied()
        .filter(|(f, _, _)| *f == "widgets.slint")
        .collect();
    assert_eq!(faults_in(&name, &widgets, &listed), Vec::<String>::new());
    let more = format!(
        "{widgets}\ncomponent Extra inherits Rectangle {{\n    animate background {{ duration: \
         Theme.duration-fast; }}\n}}\n"
    );
    let faults = faults_in(&name, &more, &listed);
    assert!(
        faults.iter().any(|f| f.contains("Extra background")),
        "{faults:?}"
    );
}

/// What the guard lets through: a theme duration alone or behind a condition that gives 0 ms, a
/// curve of the theme, two properties in one block, scrolls that jump, an image drawn smooth,
/// and words in comments and texts.
#[test]
fn the_motion_guard_accepts_what_the_theme_allows() {
    let sample = r#"component Sample inherits Rectangle {
    in property <bool> moving;
    ta := TouchArea { }
    animate background { duration: Theme.duration-fast; }
    animate x, y { duration: ta.pressed ? 0ms : Theme.duration-base; easing: Motion.ease-move; }
    animate opacity {
        duration: root.moving && ta.has-hover ? Theme.duration-slow : 0ms;
        easing: Motion.ease-enter;
    }
    function show(row: int) {
        lv.ensure-row-visible(row, ScrollBehavior.instant);
        self.ensure_visible(ScrollBehavior.instant);
        flick.scroll-to({ x: 0px, y: 0px },
            ScrollBehavior.instant);
    }
    callback ensure-visible(length);
    ensure-visible(by) => { }
    Image {
        image-rendering: ImageRendering.smooth;
    }
    // a comment may name 150ms, a Timer, transform-scale, animate x { } and ScrollBehavior.smooth
    /* so may a block: animation-tick() */
    Text {
        text: "Wait 2s: \{root.moving ? "a Timer" : "transform-scale: 0.5"} \"animate x { }\" ScrollBehavior.smooth";
    }
}
"#;
    let animations = [
        ("sample.slint", "Sample", "background"),
        ("sample.slint", "Sample", "x, y"),
        ("sample.slint", "Sample", "opacity"),
    ];
    assert_eq!(
        faults_in("sample.slint", sample, &animations),
        Vec::<String>::new()
    );
}

/// The lines of `text` where a `background` reads the pointer (`has-hover`) and not a press
/// (`pressed`): a control that answers the pointer and shows nothing more until the release.
/// A colour named after the press, such as `Theme.surface-pressed`, is no press.
fn hover_without_press(text: &str) -> Vec<usize> {
    let code = code_only(text);
    let words = words(&code);
    let line = |at: usize| code[..at].iter().filter(|&&c| c == '\n').count() + 1;
    let mut out = Vec::new();
    for (at, word) in &words {
        if word != "background" {
            continue;
        }
        let after = at + word.len();
        let Some(colon) = (after..code.len()).find(|&i| !code[i].is_whitespace()) else {
            continue;
        };
        if code[colon] != ':' {
            continue;
        }
        let end = (colon..code.len())
            .find(|&i| code[i] == ';')
            .unwrap_or(code.len());
        let reads = |name: &str| {
            words
                .iter()
                .any(|(w_at, w)| (colon..end).contains(w_at) && w == name)
        };
        if reads("has-hover") && !reads("pressed") {
            out.push(line(*at));
        }
    }
    out
}

/// Every fill in `ui/**/*.slint` that answers the pointer answers a press as well, so a press
/// shows before the release: each `background` that reads `has-hover` reads `pressed` too. A
/// sample shows the guard finds one that does not, over a pressed colour's name and past a
/// binding written on two lines and a comment.
#[test]
fn every_fill_that_answers_the_pointer_answers_a_press() {
    let faults: Vec<String> = markup()
        .iter()
        .flat_map(|(name, text)| {
            hover_without_press(text)
                .into_iter()
                .map(move |line| format!("{name}:{line}"))
        })
        .collect();
    assert!(
        faults.is_empty(),
        "these fills answer the pointer and not a press:\n{}",
        faults.join("\n")
    );
    let sample = "component Sample inherits Rectangle {
    ta := TouchArea { }
    background: ta.has-hover ? Theme.surface-hover : Theme.surface-pressed;
    Rectangle {
        background: ta.pressed ? Theme.surface-pressed
            : ta.has-hover ? Theme.surface-hover : transparent;
    }
    // background: ta.has-hover ? Theme.surface-hover : transparent;
}
";
    assert_eq!(hover_without_press(sample), vec![3]);
}

/// The icon button shows the pointer as a button does (and the arrow while it is disabled): the
/// cursor its touch area sets is the button's.
#[test]
fn the_icon_button_shows_the_pointer_as_a_button_does() {
    let (_, theme) = markup()
        .into_iter()
        .find(|(name, _)| name == "theme.slint")
        .expect("theme.slint");
    // the cursor set in the component `name`, from its first line to the next component's
    let cursor = |name: &str| {
        let head = format!("export component {name} inherits");
        let start = theme.find(&head).expect("the component") + head.len();
        let body = &theme[start..];
        let body = &body[..body.find("\nexport component ").unwrap_or(body.len())];
        body.lines()
            .map(str::trim)
            .find(|line| line.starts_with("mouse-cursor:"))
            .map(str::to_owned)
    };
    let button = cursor("Button").expect("the button's cursor");
    assert_eq!(
        cursor("IconButton"),
        Some(button),
        "the icon button's cursor"
    );
}

// ---------------------------------------------------------------- the bench

/// A button: its label, its kind, and its fills at rest, under the pointer and pressed (`None` at
/// rest: no fill of its own, the colour behind it shows).
type Fills = (&'static str, &'static str, Option<Color>, Color, Color);

/// One button's fills at rest, hovered and pressed, then at rest again once the pointer is
/// released away from it (which is no click) and has left the window.
fn fills(stage: &Stage, (label, kind, rest, hover_fill, pressed): Fills) {
    let ui = &stage.ui;
    let button = one(ui, label);
    // 4 px in from its left edge, at mid-height: its fill, clear of its corners and its label
    let fill = |f: &Frame| f.inset(&button, 4.0);
    let at_rest = stage.frame();
    let rest = rest.map_or_else(|| at_rest.inset(&button, -6.0), rgb);
    assert_eq!(fill(&at_rest), rest, "{label} ({kind}) at rest");
    hover(ui, &button);
    assert_eq!(
        fill(&stage.frame()),
        rgb(hover_fill),
        "{label} ({kind}) under the pointer"
    );
    press_on(ui, &button);
    assert_eq!(
        fill(&stage.frame()),
        rgb(pressed),
        "{label} ({kind}) pressed"
    );
    release_at(ui, 1.0, 1.0);
    leave(ui);
    assert_eq!(
        stage.frame().changed(&at_rest),
        None,
        "{label} ({kind}) is at rest again, and nothing else changed"
    );
}

/// Each kind of button shows its fill at rest, under the pointer and pressed (demo, light, motion
/// off, so each lands at once), and nothing of it stays once the pointer has gone.
#[test]
fn every_button_kind_shows_its_rest_hover_and_pressed_fills() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    // the Exams top bar and the exam drawer
    let exams: [Fills; 4] = [
        (
            "New exam",
            "primary",
            Some(t.get_primary()),
            t.get_primary_hover(),
            t.get_primary_pressed(),
        ),
        (
            "Open results",
            "secondary",
            Some(t.get_surface()),
            t.get_surface_hover(),
            t.get_surface_pressed(),
        ),
        (
            "Scan and recognise",
            "ghost",
            None,
            t.get_surface_hover(),
            t.get_surface_pressed(),
        ),
        (
            "Dark theme",
            "icon",
            None,
            t.get_surface_hover(),
            t.get_surface_pressed(),
        ),
    ];
    for button in exams {
        fills(&stage, button);
    }
    // Scan's cancel bar, as if a run were going
    stage.shell.navigate(Page::Scan);
    let scan = ui.global::<ScanVM>();
    scan.set_can_cancel(true);
    scan.set_cancel_confirm(true);
    fills(
        &stage,
        (
            "Cancel grading",
            "danger",
            Some(t.get_error()),
            t.get_error_hover(),
            t.get_error_pressed(),
        ),
    );
}

/// `top`, a colour that lets what lies under it show through, drawn over `under`.
fn over(top: Color, under: Rgb) -> Rgb {
    let a = f32::from(top.alpha()) / 255.0;
    let mix = |t: u8, u: u8| (f32::from(t) * a + f32::from(u) * (1.0 - a)).round() as u8;
    (
        mix(top.red(), under.0),
        mix(top.green(), under.1),
        mix(top.blue(), under.2),
    )
}

/// `e` under the pointer, then pressed, with motion on, as the pixel `at` shows it: under the
/// pointer once the hover has had the theme's longest duration, then pressed at +0 ms, before
/// any time passes, each within `off` of the colour given on every channel. Released away from
/// `e` (which is no click) and left, it is as it was at rest once its fills have faded back.
fn press_shows_at_once(
    stage: &Stage,
    what: &str,
    e: &ElementHandle,
    at: impl Fn(&Frame) -> Rgb,
    (hovered, pressed): (Rgb, Rgb),
    off: u8,
) {
    let ui = &stage.ui;
    let longest = u64::try_from(ui.global::<Theme>().get_duration_slow()).expect("a duration");
    let near = |c: Rgb, want: Rgb| {
        c.0.abs_diff(want.0) <= off && c.1.abs_diff(want.1) <= off && c.2.abs_diff(want.2) <= off
    };
    let rest = at(&stage.frame());
    hover(ui, e);
    stage.advance(longest);
    let c = at(&stage.frame());
    assert!(
        near(c, hovered),
        "{what} under the pointer: {c:?}, not {hovered:?}"
    );
    press_on(ui, e);
    let c = at(&stage.frame());
    assert!(
        near(c, pressed),
        "{what} pressed, +0 ms: {c:?}, not {pressed:?}"
    );
    release_at(ui, 1.0, 1.0);
    leave(ui);
    stage.advance(longest);
    assert_eq!(at(&stage.frame()), rest, "{what} at rest again");
}

/// With motion on, every control that takes a press shows it at once, at +0 ms (demo, light):
/// each kind of button, the icon button, a filter chip, a table row, a tab of the rail (the shown
/// tab's fill), a row of Scan's exceptions by code, a decision chip (and the suggested one's
/// underline, `accent-ink` under the pointer and pressed; a chosen one `primary-pressed`), a
/// queue row and an identity candidate (rows that select press to `primary-soft`), a group
/// header, a key cell, a step of Setup's stepper, a segment, and a switch on (its track) and off
/// (its knob).
#[test]
fn every_control_that_takes_a_press_shows_it_at_once() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let pair = |hovered: Color, pressed: Color| (rgb(hovered), rgb(pressed));
    let quiet = pair(t.get_surface_hover(), t.get_surface_pressed());
    let selects = pair(t.get_surface_hover(), t.get_primary_soft());
    // Exams: the top bar, the exam drawer, a filter chip, a table row and the rail
    for (label, f) in [
        (
            "New exam",
            pair(t.get_primary_hover(), t.get_primary_pressed()),
        ),
        ("Open results", quiet),
        ("Scan and recognise", quiet),
        ("Dark theme", quiet),
        ("Setup, 1", quiet),
    ] {
        let e = one(ui, label);
        press_shows_at_once(&stage, label, &e, |fr| fr.inset(&e, 4.0), f, 0);
    }
    let rows = with_prefix(ui, "MATH 101 ");
    assert_eq!(rows.len(), 1, "one MATH 101 row");
    let (label, row) = &rows[0];
    press_shows_at_once(&stage, label, row, |fr| fr.inset(row, 4.0), selects, 0);
    let results = tab(ui, "Results");
    let at = |fr: &Frame| fr.inset(&results, 4.0);
    let rail = at(&stage.frame());
    let f = (
        over(t.get_nav_hover_bg(), rail),
        over(t.get_nav_active_bg(), rail),
    );
    press_shows_at_once(&stage, "the Results tab", &results, at, f, 1);
    // Scan: a row of the exceptions by code, and the cancel bar as if a run were going
    stage.shell.navigate(Page::Scan);
    let label = "MRK-001 Low-confidence mark, 8 open";
    let code = one(ui, label);
    press_shows_at_once(&stage, label, &code, |fr| fr.inset(&code, 2.0), quiet, 0);
    let scan = ui.global::<ScanVM>();
    scan.set_can_cancel(true);
    scan.set_cancel_confirm(true);
    let cancel = one(ui, "Cancel grading");
    // no key has been pressed: the bar fades in
    stage.advance(ms(t.get_duration_base()));
    let f = pair(t.get_error_hover(), t.get_error_pressed());
    press_shows_at_once(
        &stage,
        "Cancel grading",
        &cancel,
        |fr| fr.inset(&cancel, 4.0),
        f,
        0,
    );
    // Review: decision chips, a queue row, a group header and an identity candidate
    stage.shell.navigate(Page::Review);
    let chip = one(ui, "C");
    press_shows_at_once(&stage, "C", &chip, |fr| fr.inset(&chip, 4.0), quiet, 0);
    let suggested = one(ui, "B, suggested");
    // the gold underline's middle pixel
    let underline = |fr: &Frame| {
        settle();
        let (p, s) = (suggested.absolute_position(), suggested.size());
        fr.at(p.x + s.width / 2.0, p.y + s.height - 2.5)
    };
    assert_eq!(underline(&stage.frame()), rgb(t.get_accent()), "at rest");
    let ink = rgb(t.get_accent_ink());
    press_shows_at_once(
        &stage,
        "the suggested chip's underline",
        &suggested,
        underline,
        (ink, ink),
        0,
    );
    click(ui, &one(ui, "D"));
    let chosen = one(ui, "D");
    assert_eq!(chosen.accessible_checked(), Some(true), "D chosen");
    let f = pair(t.get_primary(), t.get_primary_pressed());
    press_shows_at_once(
        &stage,
        "D, chosen",
        &chosen,
        |fr| fr.inset(&chosen, 4.0),
        f,
        0,
    );
    let label = "Q26 Version B, booklet 0603, MRK-001";
    let row = one(ui, label);
    press_shows_at_once(&stage, label, &row, |fr| fr.inset(&row, 4.0), selects, 0);
    let label = "MRK-001 Low-confidence mark, 8 items";
    let header = one(ui, label);
    let f = pair(t.get_surface_sunken(), t.get_surface_pressed());
    press_shows_at_once(&stage, label, &header, |fr| fr.inset(&header, 4.0), f, 0);
    click(ui, &one(ui, "Identity, 5"));
    let candidates = with_prefix(ui, "Candidate 2, ");
    assert_eq!(candidates.len(), 1, "one second candidate");
    let (label, candidate) = &candidates[0];
    press_shows_at_once(
        &stage,
        label,
        candidate,
        |fr| fr.inset(candidate, 4.0),
        selects,
        0,
    );
    // Setup: a key cell and a step of the stepper
    stage.shell.navigate(Page::Setup);
    let cell = one(ui, "Q02 version A key");
    press_shows_at_once(
        &stage,
        "Q02 version A key",
        &cell,
        |fr| fr.inset(&cell, 4.0),
        quiet,
        0,
    );
    let steps = with_prefix(ui, "4 Roster");
    assert_eq!(steps.len(), 1, "one roster step");
    let (label, step) = &steps[0];
    press_shows_at_once(&stage, label, step, |fr| fr.inset(step, 2.0), quiet, 0);
    // Settings: a segment, a switch that is on (its track, left of the knob) and one that is off
    // (its knob)
    stage.shell.navigate(Page::Settings);
    let segment = one(ui, "Dark theme setting");
    press_shows_at_once(
        &stage,
        "Dark theme setting",
        &segment,
        |fr| fr.inset(&segment, 4.0),
        quiet,
        0,
    );
    let on = one(ui, "Single-key shortcuts");
    assert_eq!(
        on.accessible_checked(),
        Some(true),
        "Single-key shortcuts on"
    );
    let track = on.size().width - 28.0;
    let f = pair(t.get_primary_hover(), t.get_primary_pressed());
    press_shows_at_once(
        &stage,
        "Single-key shortcuts",
        &on,
        |fr| fr.inset(&on, track),
        f,
        0,
    );
    let off = one(ui, "Show blank-bubble overlays");
    assert_eq!(
        off.accessible_checked(),
        Some(false),
        "blank-bubble overlays off"
    );
    let knob = off.size().width - 26.0;
    let f = pair(t.get_ink(), t.get_ink());
    press_shows_at_once(
        &stage,
        "Show blank-bubble overlays",
        &off,
        |fr| fr.inset(&off, knob),
        f,
        0,
    );
}

/// An empty key cell's mark, a dot in `ink-3`, turns `ink-2` while the cell is pressed, `ink-3`
/// being too faint on the pressed fill (demo, light, motion off): Q02's version A key, emptied
/// with Delete, shows its dot no darker than `ink-3` at rest, and pressed, darker than a dot in
/// `ink-3` can be.
#[test]
fn an_empty_key_cells_mark_darkens_while_it_is_pressed() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    // the sum of a colour's channels: a dot in one ink, its edges blended with a lighter fill, is
    // nowhere darker than that ink, give or take a rounding step on each channel
    let lightness = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
    let rounding = 3;
    stage.shell.navigate(Page::Setup);
    let cell = one(ui, "Q02 version A key");
    click(ui, &cell);
    special(ui, Key::Delete);
    assert_eq!(cell.accessible_value().as_deref(), Some(""), "emptied");
    // the darkest pixel within 6 px of the cell's centre, clear of its edge: the dot's
    let dot = |frame: &Frame| {
        settle();
        let (p, s) = (cell.absolute_position(), cell.size());
        let (x, y) = (p.x + s.width / 2.0, p.y + s.height / 2.0);
        (-6..6)
            .flat_map(|dx| (-6..6).map(move |dy| (dx, dy)))
            .map(|(dx, dy)| frame.at(x + dx as f32, y + dy as f32))
            .min_by_key(|&c| lightness(c))
            .expect("the cell's pixels")
    };
    let ink_3 = rgb(t.get_ink_3());
    let rest = dot(&stage.frame());
    assert!(
        lightness(rest) + rounding >= lightness(ink_3),
        "at rest the dot is {rest:?}, darker than ink-3 {ink_3:?}"
    );
    press_on(ui, &cell);
    let pressed = dot(&stage.frame());
    assert!(
        lightness(pressed) + rounding < lightness(ink_3),
        "pressed, the dot is {pressed:?}, as ink-3 {ink_3:?} draws it"
    );
    release_at(ui, 1.0, 1.0);
    leave(ui);
}

/// A disabled control looks disabled to its edge and key hint (demo, light, motion off): Add and
/// regrade, a primary button with no scans to add, shows nothing lighter than its
/// `surface-sunken` fill (its key hint, white on a primary fill, is dimmed with it); Import from
/// Remark export…, a disabled secondary button, has a `border` edge, not `border-strong`; and
/// Cancel mode, a text field the sheet locks, with a question open on its value, has a 1 px
/// `border` edge, no `error` edge, and its value in `ink-2`, nothing darker.
#[test]
fn a_disabled_control_looks_disabled_to_its_edge_and_key_hint() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    // the sum of a colour's channels; the edges that blend two colours may round one step past
    // either
    let lightness = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
    let rounding = 3;
    let fill = rgb(t.get_surface_sunken());
    // the pixels of `e` from `inset` in on the left and right and from `edge` in on the top and
    // bottom
    let pixels = |frame: &Frame, e: &ElementHandle, inset: f32, edge: f32| {
        settle();
        let (p, s) = (e.absolute_position(), e.size());
        let (left, right) = ((p.x + inset) as u32, (p.x + s.width - inset) as u32);
        let (top, bottom) = ((p.y + edge) as u32, (p.y + s.height - edge) as u32);
        (left..right)
            .flat_map(|x| (top..bottom).map(move |y| (x, y)))
            .map(|(x, y)| ((x, y), frame.at(x as f32, y as f32)))
            .collect::<Vec<_>>()
    };
    // Scan's add-scans bar, no scans named
    stage.shell.navigate(Page::Scan);
    ui.global::<ScanVM>().set_add_open(true);
    let add = one(ui, "Add and regrade");
    assert_eq!(add.accessible_enabled(), Some(false));
    // clear of its rounded corners
    let (at, lightest) = pixels(&stage.frame(), &add, 6.0, 1.0)
        .into_iter()
        .max_by_key(|&(_, c)| lightness(c))
        .expect("the button's pixels");
    assert!(
        lightness(lightest) <= lightness(fill) + rounding,
        "Add and regrade at {at:?} is {lightest:?}, lighter than its fill {fill:?}"
    );
    // Setup's top bar
    stage.shell.navigate(Page::Setup);
    let import = one(ui, "Import from Remark export…");
    assert_eq!(import.accessible_enabled(), Some(false));
    let frame = stage.frame();
    assert_eq!(frame.inset(&import, 0.0), rgb(t.get_border()), "its edge");
    assert_eq!(frame.inset(&import, 4.0), fill, "its fill");
    // the New-exam card's Cancel mode, under Advanced options
    stage.shell.navigate(Page::Exams);
    let exams = ui.global::<ExamsVM>();
    exams.set_new_open(true);
    exams.set_new_advanced(true);
    exams.set_cancel_locked(true);
    exams.set_new_cancel_mode("erase".into());
    exams.set_h_cancel_mode(FieldHint {
        proposed: "".into(),
        error: "Type how a mark is cancelled".into(),
    });
    let field = one(ui, "Cancel mode");
    assert_eq!(field.accessible_enabled(), Some(false));
    let frame = stage.frame();
    assert_eq!(frame.inset(&field, 0.0), rgb(t.get_border()), "its edge");
    assert_eq!(frame.inset(&field, 1.0), fill, "1 px inside its edge");
    let ink_2 = rgb(t.get_ink_2());
    let (at, darkest) = pixels(&frame, &field, 2.0, 2.0)
        .into_iter()
        .min_by_key(|&(_, c)| lightness(c))
        .expect("the field's pixels");
    assert!(
        lightness(darkest) + rounding >= lightness(ink_2),
        "Cancel mode's value at {at:?} is {darkest:?}, darker than ink-2 {ink_2:?}"
    );
}

/// A table cell being edited shows its edge inside it, where the matrix leaves it no room
/// outside, and the framed field beside the matrix shows a text field's edge and focus ring
/// (demo, light, then the cell in dark): Q02 CLO1 clicked has a 2 px `focus` edge inside; its
/// weight field clicked next has a 1 px `primary` edge and the focus ring 3 px outside it, while
/// the cell, still selected, keeps a 1 px `primary` edge over its fill.
#[test]
fn a_cell_being_edited_shows_its_edge_inside_and_a_framed_field_its_ring() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    stage.shell.navigate(Page::Setup);
    let cell = one(ui, "Q02 CLO1 weight");
    click(ui, &cell);
    let frame = stage.frame();
    let focus = rgb(t.get_focus());
    assert_eq!(
        frame.inset(&cell, 0.0),
        focus,
        "Q02 CLO1 being edited: its edge"
    );
    assert_eq!(frame.inset(&cell, 1.0), focus, "1 px inside its edge");
    let weight = one(ui, "Weight of Q02 × CLO1");
    click(ui, &weight);
    let frame = stage.frame();
    assert_eq!(
        frame.inset(&weight, 0.0),
        rgb(t.get_primary()),
        "the weight field's edge"
    );
    assert_eq!(
        frame.inset(&weight, -3.0),
        focus,
        "its focus ring, 3 px outside it"
    );
    assert_eq!(
        frame.inset(&cell, 0.0),
        rgb(t.get_primary()),
        "Q02 CLO1 selected: its edge"
    );
    assert_eq!(
        frame.inset(&cell, 1.0),
        rgb(t.get_primary_soft()),
        "its fill"
    );
    t.set_dark(true);
    click(ui, &cell);
    assert_eq!(
        stage.frame().inset(&cell, 1.0),
        rgb(t.get_focus()),
        "Q02 CLO1 being edited, dark: 1 px inside its edge"
    );
}

/// With motion on, a button under the pointer takes the theme's fast duration to its hover fill:
/// still at rest as the pointer arrives, part way there at half the duration, there at its end.
#[test]
fn a_hovered_button_takes_the_fast_duration_to_its_hover_fill() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let (rest, hovered) = (rgb(t.get_surface()), rgb(t.get_surface_hover()));
    let fast = u64::try_from(t.get_duration_fast()).expect("a duration");
    assert!(fast > 0, "motion is on");
    let button = one(ui, "Open results");
    // drawn once at rest: the first value a fill takes never animates
    assert_eq!(stage.frame().inset(&button, 4.0), rest);
    hover(ui, &button);
    assert_eq!(stage.frame().inset(&button, 4.0), rest, "+0 ms");
    stage.advance(fast / 2);
    let half = stage.frame().inset(&button, 4.0);
    assert!(
        between(half, rest, hovered),
        "+{} ms: {half:?}, not between {rest:?} and {hovered:?}",
        fast / 2
    );
    stage.advance(fast - fast / 2);
    assert_eq!(stage.frame().inset(&button, 4.0), hovered, "+{fast} ms");
}

/// A theme duration in milliseconds.
fn ms(d: i64) -> u64 {
    u64::try_from(d).expect("a duration")
}

/// The elements of `type_name`, or of a type that inherits it, that the window shows, each once
/// (`find_all` reports an element once per level of its inheritance chain), left to right.
fn of_type(ui: &AppWindow, type_name: &str) -> Vec<ElementHandle> {
    settle();
    let mut seen = BTreeMap::new();
    for e in ElementQuery::from_root(ui)
        .match_descendants()
        .match_inherits(type_name)
        .find_all()
    {
        let (p, s) = (e.absolute_position(), e.size());
        let key = (
            (p.x * 4.0) as i64,
            (p.y * 4.0) as i64,
            (s.width * 4.0) as i64,
            (s.height * 4.0) as i64,
        );
        seen.entry(key).or_insert(e);
    }
    seen.into_values().collect()
}

/// The pixels across a bar `e`, 2 px above its middle: a row through its fill, clear of the
/// 1 px whisker a meter bar draws on its middle row.
fn bar_row(frame: &Frame, e: &ElementHandle) -> Vec<Rgb> {
    settle();
    let (p, s) = (e.absolute_position(), e.size());
    let y = p.y + s.height / 2.0 - 2.0;
    (0..s.width as u32)
        .map(|dx| frame.at(p.x + dx as f32, y))
        .collect()
}

/// The first pixel where two rows differ: its column and its colour in each.
fn first_difference(a: &[Rgb], b: &[Rgb]) -> Option<(usize, Rgb, Rgb)> {
    assert_eq!(a.len(), b.len(), "rows of one length");
    a.iter()
        .zip(b)
        .enumerate()
        .find(|(_, (x, y))| x != y)
        .map(|(i, (x, y))| (i, *x, *y))
}

/// With motion on, a key stops the buttons' hover fades until a pointer click on a button starts
/// them again, so nothing a key does fades, even under a resting pointer (demo, light): Open
/// results takes the fast duration to its hover fill and is at rest again at once when the
/// pointer leaves; after a key that does nothing on Exams it shows its hover fill at once; after
/// a click on it, Results' What-if preview fades to its hover fill again.
#[test]
fn a_key_stops_the_hover_fades_until_a_click_on_a_button() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let (rest, hovered) = (rgb(t.get_surface()), rgb(t.get_surface_hover()));
    let fast = ms(t.get_duration_fast());
    let fill = |e: &ElementHandle| stage.frame().inset(e, 4.0);
    let button = one(ui, "Open results");
    assert_eq!(fill(&button), rest, "Open results at rest");
    hover(ui, &button);
    assert_eq!(fill(&button), rest, "under the pointer, +0 ms");
    stage.advance(fast);
    assert_eq!(fill(&button), hovered, "under the pointer, +{fast} ms");
    leave(ui);
    assert_eq!(fill(&button), rest, "the pointer gone, +0 ms");
    // a key that does nothing on Exams
    key(ui, "x");
    assert_eq!(ui.global::<App>().get_page(), Page::Exams);
    hover(ui, &button);
    assert_eq!(
        fill(&button),
        hovered,
        "under the pointer after a key, +0 ms"
    );
    // a click on a button: Open results opens Results
    click(ui, &button);
    assert_eq!(ui.global::<App>().get_page(), Page::Results);
    let what_if = one(ui, "What-if preview");
    assert_eq!(what_if.accessible_enabled(), Some(true));
    assert_eq!(fill(&what_if), rest, "What-if preview at rest");
    hover(ui, &what_if);
    assert_eq!(
        fill(&what_if),
        rest,
        "What-if preview under the pointer after the click, +0 ms"
    );
    stage.advance(fast);
    assert_eq!(fill(&what_if), hovered, "+{fast} ms");
}

/// With motion on, the action a screen reader takes on a button or an icon button stops the fades
/// as a key does, after a click on a button too (demo, light): with no key pressed yet, a run's
/// notice dismissed by that action on its ×, Open results shows its hover fill at +0 ms under the
/// pointer; after a click on it, that action on Results' Export… draws the Exports bar whole at
/// +0 ms, its `surface-raised` fill and `border-strong` edge, read as a click's bar is read.
#[test]
fn a_buttons_accessible_action_stops_the_fades_as_a_key_does() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let (rest, hovered) = (rgb(t.get_surface()), rgb(t.get_surface_hover()));
    let shown = (rgb(t.get_surface_raised()), rgb(t.get_border_strong()));
    assert!(ms(t.get_duration_fast()) > 0, "motion is on");
    let fill = |e: &ElementHandle| stage.frame().inset(e, 4.0);
    let app = ui.global::<App>();
    app.set_notice_title("Graded 24 sheets".into());
    app.set_notice_text("Every sheet was read; 3 answers wait for review.".into());
    app.set_notice_open(true);
    one(ui, "Dismiss the notice").invoke_accessible_default_action();
    assert!(
        !app.get_notice_open(),
        "the action on × dismisses the notice"
    );
    let button = one(ui, "Open results");
    assert_eq!(fill(&button), rest, "Open results at rest");
    hover(ui, &button);
    assert_eq!(
        fill(&button),
        hovered,
        "under the pointer after the action, +0 ms"
    );
    // a click on a button: Open results opens Results
    click(ui, &button);
    assert_eq!(app.get_page(), Page::Results);
    let closed = stage.frame();
    one(ui, "Export…").invoke_accessible_default_action();
    assert!(
        ui.global::<ResultsVM>().get_export_open(),
        "the action on Export… opens the Exports bar"
    );
    let bar = floating(ui, "ExportBar");
    let (p, s) = (bar.absolute_position(), bar.size());
    let y = p.y + s.height / 2.0;
    let drawn = |frame: &Frame| (frame.at(p.x + 4.0, y), frame.at(p.x, y));
    let under = drawn(&closed);
    assert!(
        under.0 != shown.0 && under.1 != shown.1,
        "what lies under the bar: {under:?}"
    );
    assert_eq!(
        drawn(&stage.frame()),
        shown,
        "opened by the action after a click, +0 ms"
    );
}

/// With motion on, a switch moved by a click takes the base duration, and one moved by a key
/// lands at once, under a resting pointer too; an off switch's knob takes the fast duration to its
/// hover colour (demo, Settings, light): Single-key shortcuts clicked off has its knob where it
/// was at +0 ms and at the off end after the base duration; Space moves it on at once with the
/// pointer still on it, and off again at once after the pointer has left; after a click on another
/// switch, the pointer coming onto it darkens its knob from `ink-2` to `ink` over the fast
/// duration.
#[test]
fn a_switch_moves_at_once_by_a_key_and_over_the_base_duration_by_a_click() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let (fast, base) = (ms(t.get_duration_fast()), ms(t.get_duration_base()));
    stage.shell.navigate(Page::Settings);
    let switch = one(ui, "Single-key shortcuts");
    assert_eq!(switch.accessible_checked(), Some(true), "on");
    let track = switch
        .query_descendants()
        .match_id("Switch::track")
        .find_first()
        .expect("its track");
    let knob = track
        .query_descendants()
        .match_type_name("Rectangle")
        .find_first()
        .expect("its knob");
    // the knob's place in its track, read at the clock's time
    let place = || {
        settle();
        knob.absolute_position().x - track.absolute_position().x
    };
    let on = place();
    click(ui, &switch);
    assert_eq!(switch.accessible_checked(), Some(false), "clicked: off");
    assert_eq!(place(), on, "clicked, +0 ms: the knob where it was");
    stage.advance(base);
    let off = place();
    assert!(
        off < on,
        "clicked, +{base} ms: the knob at {off}, on at {on}"
    );
    stage.advance(base);
    assert_eq!(place(), off, "the knob at the off end");
    // Space, the pointer still on the switch
    key(ui, " ");
    assert_eq!(switch.accessible_checked(), Some(true), "Space: on");
    assert_eq!(place(), on, "Space under the pointer, +0 ms");
    // Space, the pointer gone
    leave(ui);
    key(ui, " ");
    assert_eq!(switch.accessible_checked(), Some(false), "Space: off");
    assert_eq!(place(), off, "Space, +0 ms");
    // the pointer coming onto it after a click on another switch: its knob, off, darkens
    click(ui, &one(ui, "Show blank-bubble overlays"));
    let knob_centre = switch.size().width - 26.0;
    let colour = || stage.frame().inset(&switch, knob_centre);
    assert_eq!(colour(), rgb(t.get_ink_2()), "the off knob at rest");
    hover(ui, &switch);
    let start = colour();
    assert_ne!(start, rgb(t.get_ink()), "under the pointer, +0 ms");
    stage.advance(fast);
    assert_eq!(colour(), rgb(t.get_ink()), "under the pointer, +{fast} ms");
}

/// With motion on, a switch moved by its accessible action lands at once, under a resting
/// pointer too (demo, Settings, light): Single-key shortcuts clicked off, the pointer still on
/// it, has its knob at the on end at +0 ms once the action a screen reader takes moves it on.
#[test]
fn a_switch_moved_by_its_accessible_action_lands_at_once() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let base = ms(ui.global::<Theme>().get_duration_base());
    stage.shell.navigate(Page::Settings);
    let switch = one(ui, "Single-key shortcuts");
    let track = switch
        .query_descendants()
        .match_id("Switch::track")
        .find_first()
        .expect("its track");
    let knob = track
        .query_descendants()
        .match_type_name("Rectangle")
        .find_first()
        .expect("its knob");
    // the knob's place in its track, read at the clock's time
    let place = || {
        settle();
        knob.absolute_position().x - track.absolute_position().x
    };
    let on = place();
    click(ui, &switch);
    assert_eq!(switch.accessible_checked(), Some(false), "clicked: off");
    stage.advance(base);
    let off = place();
    assert!(off < on, "clicked: the knob at {off}, on at {on}");
    // the pointer still on the switch
    switch.invoke_accessible_default_action();
    assert_eq!(switch.accessible_checked(), Some(true), "the action: on");
    assert_eq!(place(), on, "the action under the pointer, +0 ms");
}

/// With motion on, a theme switch lands at once (demo, Exams): the theme toggle, clicked, shows
/// the dark theme's hover fill at +0 ms under the pointer, and Open results the dark theme's
/// `surface`.
#[test]
fn a_theme_switch_lands_at_once() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let fast = ms(t.get_duration_fast());
    let toggle = one(ui, "Dark theme");
    let open = one(ui, "Open results");
    assert_eq!(stage.frame().inset(&open, 4.0), rgb(t.get_surface()));
    hover(ui, &toggle);
    stage.advance(fast);
    assert_eq!(
        stage.frame().inset(&toggle, 4.0),
        rgb(t.get_surface_hover()),
        "the toggle under the pointer, light"
    );
    click(ui, &toggle);
    assert!(t.get_dark(), "dark");
    let frame = stage.frame();
    assert_eq!(
        frame.inset(&toggle, 4.0),
        rgb(t.get_surface_hover()),
        "the toggle under the pointer, dark, +0 ms"
    );
    assert_eq!(
        frame.inset(&open, 4.0),
        rgb(t.get_surface()),
        "Open results, dark, +0 ms"
    );
}

/// With motion on, a progress bar moves to a new value at an even pace (demo): the New-exam card's,
/// from 20 % to 80 %, is at 20 % at +0 ms, half way (within a pixel) at half of `duration-slow`,
/// and at 80 % at its end.
#[test]
fn a_progress_bar_moves_to_a_new_value_at_an_even_pace() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let slow = ms(ui.global::<Theme>().get_duration_slow());
    // the New-exam card checking its scans
    let exams = ui.global::<ExamsVM>();
    exams.set_new_open(true);
    exams.set_survey_state(1);
    exams.set_survey_share(0.2);
    let bar = one(ui, "Checking the scans");
    let fill = bar
        .query_descendants()
        .match_type_name("Rectangle")
        .find_first()
        .expect("its fill");
    let width = || {
        settle();
        fill.size().width
    };
    stage.frame();
    let whole = bar.size().width;
    let from = width();
    assert!((from - whole * 0.2).abs() < 0.01, "{from} of {whole}");
    exams.set_survey_share(0.8);
    let to = whole * 0.8;
    assert_eq!(width(), from, "+0 ms");
    stage.advance(slow / 2);
    let half = width();
    assert!(
        (half - (from + to) / 2.0).abs() <= 1.0,
        "+{} ms: {half}, half way from {from} to {to} is {}",
        slow / 2,
        (from + to) / 2.0
    );
    stage.advance(slow - slow / 2);
    assert!((width() - to).abs() < 0.01, "+{slow} ms: {}", width());
}

/// With motion on, a bar keeps up with a window resize (demo): Outcomes' meter bars, drawn at
/// +0 ms after the window shrinks to 1280 × 800, are drawn as they are at +300 ms.
#[test]
fn a_meter_bar_keeps_up_with_a_window_resize() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    stage.shell.navigate(Page::Outcomes);
    let bars = of_type(ui, "MeterBar");
    assert!(bars.len() >= 2, "{} meter bars", bars.len());
    stage.frame();
    let wide: Vec<f32> = bars.iter().map(|b| b.size().width).collect();
    stage.resize(MIN_WIDTH, MIN_HEIGHT);
    for (b, w) in bars.iter().zip(&wide) {
        assert!(
            b.size().width < *w,
            "a meter bar {} wide, before {w}",
            b.size().width
        );
    }
    let rows = |f: &Frame| bars.iter().map(|b| bar_row(f, b)).collect::<Vec<_>>();
    let at_once = rows(&stage.frame());
    stage.advance(300);
    for (n, (now, later)) in at_once.iter().zip(rows(&stage.frame())).enumerate() {
        assert_eq!(
            first_difference(now, &later),
            None,
            "meter bar {n} of Outcomes at +0 ms and at +300 ms (column, then, later)"
        );
    }
}

/// With motion on, Review's progress, which moves with every decision, lands at once (demo): after
/// Enter accepts a suggestion it is drawn at +0 ms as it is at +300 ms, and not as before.
#[test]
fn reviews_progress_lands_at_once_after_a_decision() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    stage.shell.navigate(Page::Review);
    let bars = of_type(ui, "ProgressBar");
    assert_eq!(bars.len(), 1, "Review's progress bar");
    let bar = &bars[0];
    let before = bar_row(&stage.frame(), bar);
    let review = ui.global::<ReviewVM>();
    let resolved = review.get_resolved();
    special(ui, Key::Return);
    assert_eq!(review.get_resolved(), resolved + 1, "a suggestion accepted");
    let at_once = bar_row(&stage.frame(), bar);
    stage.advance(300);
    let after = bar_row(&stage.frame(), bar);
    assert!(
        first_difference(&before, &after).is_some(),
        "Review's progress did not move"
    );
    assert_eq!(
        first_difference(&at_once, &after),
        None,
        "Review's progress at +0 ms and at +300 ms (column, then, later)"
    );
}

/// With motion on, Setup's share of a CLO, which moves with every weight typed, lands at once
/// (demo): after 1 typed into the empty Q02 × CLO2, CLO2's share is drawn at +0 ms as it is at
/// +300 ms, and not as before.
#[test]
fn a_clos_share_lands_at_once_after_a_typed_weight() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    stage.shell.navigate(Page::Setup);
    let share = one(ui, "CLO2 share of the evidence");
    let before = bar_row(&stage.frame(), &share);
    click(ui, &one(ui, "Q02 CLO2 weight"));
    type_text(ui, "1");
    special(ui, Key::Return);
    assert_eq!(
        ui.global::<App>().get_message(),
        "Weight Q02 × CLO2: 1",
        "the weight saved"
    );
    let at_once = bar_row(&stage.frame(), &share);
    stage.advance(300);
    let after = bar_row(&stage.frame(), &share);
    assert!(
        first_difference(&before, &after).is_some(),
        "CLO2's share did not move"
    );
    assert_eq!(
        first_difference(&at_once, &after),
        None,
        "CLO2's share at +0 ms and at +300 ms (column, then, later)"
    );
}

/// A press and a release at a button's centre are a click: Open results opens Results, while the
/// press alone opened nothing.
#[test]
fn a_press_and_a_release_on_a_button_click_it() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let button = one(ui, "Open results");
    press_on(ui, &button);
    assert_eq!(ui.global::<App>().get_page(), Page::Exams, "pressed");
    release_on(ui, &button);
    assert_eq!(ui.global::<App>().get_page(), Page::Results, "released");
}

/// The stage lays the window out again at a new size: the frame takes it, and the top bar's New
/// exam button moves left with the window's right edge, its fill drawn where it is now.
#[test]
fn the_stage_lays_the_window_out_again_at_a_new_size() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let button = one(ui, "New exam");
    let (wide, _) = centre(ui, &button);
    stage.resize(MIN_WIDTH, MIN_HEIGHT);
    let frame = stage.frame();
    assert_eq!((frame.width, frame.height), (MIN_WIDTH, MIN_HEIGHT));
    let (narrow, _) = centre(ui, &button);
    assert!(
        narrow < wide,
        "New exam's centre at x {narrow} in the narrow window, {wide} in the wide one"
    );
    assert_eq!(
        frame.inset(&button, 4.0),
        rgb(ui.global::<Theme>().get_primary())
    );
}

/// A turn of the wheel over a list scrolls it by the turn's pixels: a negative turn moves the
/// rows up, as scrolling down does.
#[test]
fn the_wheel_scrolls_the_list_under_the_pointer() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    stage.shell.navigate(Page::Results);
    let items = ui.global::<ResultsVM>().get_items();
    assert!(items.row_count() > 20, "{} items", items.row_count());
    let label = items.row_data(2).expect("a third item").label.to_string();
    let row = one(ui, &label);
    let (_, before) = centre(ui, &row);
    wheel(ui, &row, -40.0);
    let (_, after) = centre(ui, &one(ui, &label));
    assert!(
        (after - (before - 40.0)).abs() < 0.5,
        "{label}: at y {before}, then {after}"
    );
}

/// The top and bottom edges of the one element labelled `label`, on the settled window.
fn edges_of(ui: &AppWindow, label: &str) -> (f32, f32) {
    let e = one(ui, label);
    let y = e.absolute_position().y;
    (y, y + e.size().height)
}

/// The top and bottom edges of the element labelled `label` where the window shows some of it,
/// and `None` where it shows none of it: the finder passes over an element clipped away whole.
fn edges_if_shown(ui: &AppWindow, label: &str) -> Option<(f32, f32)> {
    let shown = by_label(ui, label);
    assert!(
        shown.len() <= 1,
        "{} elements labelled {label:?}",
        shown.len()
    );
    shown.first().map(|e| {
        let y = e.absolute_position().y;
        (y, y + e.size().height)
    })
}

/// How many pixels of `frame`, on `e` or within 4 px of it, are drawn in the focus ring's colour:
/// hundreds where `e`, or the part of it that takes the keys, has the keyboard; none where not.
fn ring_pixels_at(ui: &AppWindow, frame: &Frame, e: &ElementHandle) -> usize {
    settle();
    let focus = rgb(ui.global::<Theme>().get_focus());
    let (p, s) = (e.absolute_position(), e.size());
    let (left, top) = ((p.x - 4.0).max(0.0) as u32, (p.y - 4.0).max(0.0) as u32);
    let right = ((p.x + s.width + 4.0).ceil() as u32).min(frame.width);
    let bottom = ((p.y + s.height + 4.0).ceil() as u32).min(frame.height);
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|&(x, y)| frame.at(x as f32, y as f32) == focus)
        .count()
}

/// Opens a run's notice of three lines (at 1280 × 800); once two frames are drawn, the screen
/// above it has that much less room.
fn open_a_long_notice(ui: &AppWindow) {
    let app = ui.global::<App>();
    app.set_notice_title("Graded 58 sheets of MATH 101 Midterm 2 in 41 seconds".into());
    app.set_notice_text(
        "Every sheet was read. 3 answers wait for review, 2 sheets name a student the roster \
         does not list, and 1 sheet bubbles version C, which this exam does not declare: it is \
         held for review, never scored. Nothing is released until each of them is decided."
            .into(),
    );
    app.set_notice_open(true);
}

/// With motion on, a control of the New exam card that the keyboard reaches out of view comes
/// into view at once, where the toolkit's own reveal glides there whatever the motion setting
/// (demo, 1280 × 800, its card with Advanced options open): the High-stakes exam switch starts
/// below the end of the card's body, in part or whole; Tab from "On high-stakes exams" gives it
/// the keyboard, and it stands at +16 ms where it stands 600 ms later, inside the body.
#[test]
fn a_new_exam_control_the_keyboard_reaches_comes_into_view_at_once() {
    let stage = stage(MIN_WIDTH, MIN_HEIGHT, true);
    let ui = &stage.ui;
    let exams = ui.global::<ExamsVM>();
    // the demo's own card, as its screenshot shows it
    stage.shell.set_bars(false, false, true);
    click(ui, &one(ui, "Advanced options"));
    stage.advance(600);
    settle();
    let body = ElementHandle::find_by_element_id(ui, "NewExamBar::body-view")
        .next()
        .expect("the card's body");
    let end = body.absolute_position().y + body.size().height;
    let switch = "High-stakes exam";
    assert!(
        edges_if_shown(ui, switch).is_none_or(|(_, bottom)| bottom > end + 0.5),
        "the switch ends inside the card's body, which ends at y {end}: it does not start out \
         of view"
    );
    click(ui, &one(ui, "On high-stakes exams"));
    stage.advance(600);
    special(ui, Key::Tab);
    stage.advance(16);
    let (at_16, _) = edges_if_shown(ui, switch)
        .expect("at +16 ms the switch is not shown yet: the body is still on its way to it");
    stage.advance(600);
    let (top, bottom) = edges_of(ui, switch);
    assert_eq!(at_16, top, "the switch's top at +16 ms and at +616 ms");
    assert!(
        bottom <= end + 0.5,
        "the switch ends at y {bottom}, below the card's body, which ends at {end}"
    );
    let high = exams.get_new_high_stakes();
    key(ui, " ");
    assert_eq!(
        exams.get_new_high_stakes(),
        !high,
        "Space moves the switch: it has the keyboard"
    );
}

/// With motion on, a button of the Exams drawer's call-out that the keyboard reaches out of view
/// comes into view at once (demo, 1280 × 800, a run's notice and an exam title of three lines
/// each, so the drawer's details scroll): the table has the keyboard, and with the details at
/// their end the call-out's first button starts above them, in part or whole; Tab on to Close
/// details and then to the button gives it the keyboard, and it stands at +16 ms where it stands
/// 600 ms later, inside the details.
#[test]
fn a_drawer_button_the_keyboard_reaches_comes_into_view_at_once() {
    use i_slint_backend_testing::AccessibleRole;
    let stage = stage(MIN_WIDTH, MIN_HEIGHT, true);
    let ui = &stage.ui;
    let (app, exams) = (ui.global::<App>(), ui.global::<ExamsVM>());
    open_a_long_notice(ui);
    // the table takes the keyboard (a click on its first row, which fills the drawer anew)
    let first = exams
        .get_rows()
        .row_data(0)
        .expect("a first exam")
        .label
        .to_string();
    click(ui, &one(ui, &first));
    settle();
    assert!(exams.get_drawer_open(), "the drawer of the first exam");
    let mut d = exams.get_drawer();
    d.title = "Introduction to Programming for Engineering and Applied Sciences, Section 3, \
               Midterm Examination of the First Term, sat again by the students excused from \
               the first sitting"
        .into();
    d.title_ar = "مقدمة في البرمجة لطلاب كليات الهندسة والعلوم التطبيقية، الشعبة الثالثة، اختبار \
                  منتصف الفصل الدراسي الأول، أعيد للطلاب المعذورين عن الجلسة الأولى"
        .into();
    exams.set_drawer(d);
    // the notice, made in one frame, gives the screen its room in the next
    stage.frame();
    stage.frame();
    assert!(app.get_notice_room() > 0.0, "the notice takes its room");
    settle();
    let drawer = of_type(ui, "Drawer");
    assert_eq!(drawer.len(), 1, "one drawer");
    let details = drawer[0]
        .query_descendants()
        .match_type_name("ScrollView")
        .find_first()
        .expect("the drawer's details");
    let label = details
        .query_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .find_first()
        .expect("a button in the call-out")
        .accessible_label()
        .unwrap_or_default()
        .to_string();
    for _ in 0..20 {
        wheel(ui, &details, -40.0);
    }
    settle();
    let (view, size) = (details.absolute_position().y, details.size().height);
    assert!(
        edges_if_shown(ui, &label).is_none_or(|(top, _)| top < view),
        "{label:?} starts inside the details, from y {view}: the details at their end do not \
         hide its top"
    );
    // on from the table to Close details, then into the call-out
    special(ui, Key::Tab);
    settle();
    special(ui, Key::Tab);
    stage.advance(16);
    let (at_16, _) = edges_if_shown(ui, &label)
        .expect("at +16 ms the button is not shown yet: the details are still on their way to it");
    stage.advance(600);
    let (top, bottom) = edges_of(ui, &label);
    assert_eq!(at_16, top, "{label:?}'s top at +16 ms and at +616 ms");
    assert!(
        top >= view - 0.5 && bottom <= view + size + 0.5,
        "{label:?} lies from {top} to {bottom}, not inside the details from {view} to {}",
        view + size
    );
    let rings = ring_pixels_at(ui, &stage.frame(), &one(ui, &label));
    assert!(
        rings >= 40,
        "{label:?} has the keyboard: {rings} pixels of its ring"
    );
}

/// With motion on, a control of Settings' cards that the keyboard reaches comes into view at
/// once, its focus ring whole and clear of the fade over the cards' last 16 px (demo, 1280 × 800,
/// a run's notice of three lines open and the exams folder's buttons shown, as in a real session,
/// so the cards scroll): "Change the exams folder…" ends under the fade or below it; from the
/// name field, Tab through Save and the Review card's two switches gives it the keyboard, and it
/// stands at +16 ms where it stands 600 ms later, at least 16 px above the cards' bottom; with
/// the cards then wheeled to their end, "Write exports after grading" starts above their top, in
/// part or whole, and Tab on past the file manager's button gives it the keyboard: it comes down
/// at once, its ring inside the cards.
#[test]
fn a_settings_control_the_keyboard_reaches_comes_into_view_at_once_clear_of_the_fade() {
    let stage = stage(MIN_WIDTH, MIN_HEIGHT, true);
    let ui = &stage.ui;
    let app = ui.global::<App>();
    open_a_long_notice(ui);
    stage.shell.navigate(Page::Settings);
    // the exams folder's Change… and its file manager's button, as a real session shows them
    app.set_has_workspace(true);
    app.set_can_browse(true);
    app.set_can_reveal(true);
    stage.frame();
    stage.frame();
    assert!(app.get_notice_room() > 0.0, "the notice takes its room");
    settle();
    let body = ElementHandle::find_by_element_id(ui, "SettingsScreen::body")
        .next()
        .expect("the scrolling cards");
    let (start, end) = (
        body.absolute_position().y,
        body.absolute_position().y + body.size().height,
    );
    let change = "Change the exams folder…";
    assert!(
        edges_if_shown(ui, change).is_none_or(|(_, bottom)| bottom > end - 16.0),
        "Change… ends clear of the fade above the cards' bottom at y {end}: the test needs it \
         under the fade or below it"
    );
    click(ui, &one(ui, "Your name in the audit trail"));
    // Save, the Review card's two switches, then Change…, the window settled between two keys
    for _ in 0..3 {
        settle();
        special(ui, Key::Tab);
    }
    settle();
    special(ui, Key::Tab);
    stage.advance(16);
    let (at_16, _) = edges_if_shown(ui, change)
        .expect("at +16 ms Change… is not shown yet: the cards are still on their way to it");
    stage.advance(600);
    let (top, bottom) = edges_of(ui, change);
    assert_eq!(at_16, top, "Change…'s top at +16 ms and at +616 ms");
    assert!(
        bottom <= end - 16.0 + 0.5,
        "Change… ends at y {bottom}, in the fade over the cards' last 16 px above {end}"
    );
    let rings = ring_pixels_at(ui, &stage.frame(), &one(ui, change));
    assert!(
        rings >= 40,
        "Change… has the keyboard: {rings} pixels of its ring"
    );
    // the cards at their end, then on past the file manager's button to the Grading card's switch
    for _ in 0..20 {
        wheel(ui, &body, -40.0);
    }
    let exports = "Write exports after grading";
    assert!(
        edges_if_shown(ui, exports).is_none_or(|(top, _)| top < start),
        "{exports:?} starts inside the cards, from y {start}: the cards at their end do not \
         hide its top"
    );
    special(ui, Key::Tab);
    settle();
    special(ui, Key::Tab);
    stage.advance(16);
    let (at_16, _) = edges_if_shown(ui, exports).expect(
        "at +16 ms \"Write exports after grading\" is not shown yet: the cards are still on \
         their way to it",
    );
    stage.advance(600);
    let (top, _) = edges_of(ui, exports);
    assert_eq!(at_16, top, "{exports:?}'s top at +16 ms and at +616 ms");
    let ring = ui.global::<Theme>().get_focus_width() + ui.global::<Theme>().get_focus_offset();
    assert!(
        top - ring >= start - 0.5,
        "{exports:?} starts at y {top}: its ring, {ring} px around it, is not whole in the cards \
         from {start}"
    );
    let rings = ring_pixels_at(ui, &stage.frame(), &one(ui, exports));
    assert!(
        rings >= 40,
        "{exports:?} has the keyboard: {rings} pixels of its ring"
    );
}

// ---------------------------------------------------------------- tooltips

/// The tooltip of the icon button labelled `label`, once the pointer has rested on the button's
/// centre: nothing new is drawn at +499 ms; at +500 ms, the toolkit's fixed delay, a box from
/// 8 px under the pointer and across its column, filled with the theme's `ink` (read 4 px in
/// from the box's left edge at mid-height, in its padding), while the button stays the one
/// element with its label. The pointer then leaves the window, and the window is drawn as it was
/// before the pointer came. Returns the box as (left, top, right, bottom), the right and bottom
/// edges outside it.
fn tooltip(stage: &Stage, label: &str) -> (u32, u32, u32, u32) {
    let ui = &stage.ui;
    let ink = rgb(ui.global::<Theme>().get_ink());
    let button = one(ui, label);
    let at_rest = stage.frame();
    let (x, y) = centre(ui, &button);
    hover(ui, &button);
    let hovered = stage.frame();
    stage.advance(499);
    assert_eq!(
        stage.frame().changed(&hovered),
        None,
        "{label}: nothing new at +499 ms"
    );
    stage.advance(1);
    let shown = stage.frame();
    let tip = shown
        .changed(&hovered)
        .unwrap_or_else(|| panic!("{label}: no tooltip at +500 ms"));
    let (left, top, right, bottom) = tip;
    assert_eq!(
        top,
        (y + 8.0) as u32,
        "{label}: the tooltip's top, the pointer at y {y}"
    );
    assert!(
        left <= x as u32 && (x as u32) < right,
        "{label}: the tooltip from x {left} to {right}, the pointer at x {x}"
    );
    assert_eq!(
        shown.at(left as f32 + 4.0, (top + bottom) as f32 / 2.0),
        ink,
        "{label}: the tooltip's fill"
    );
    one(ui, label);
    leave(ui);
    assert_eq!(
        stage.frame().changed(&at_rest),
        None,
        "{label}: the pointer gone, and the tooltip with it"
    );
    tip
}

/// An icon-only button shows its label in a tooltip once the pointer has rested on it for half a
/// second, the toolkit's fixed delay (demo, light, motion off): Exams' theme toggle and Review's
/// undo button each draw nothing new at +499 ms and at +500 ms a box in the theme's `ink` from
/// 8 px under the pointer, gone once the pointer leaves, and while it shows the button is still
/// the one element with its label; the undo button's box is the wider, as its label is longer.
#[test]
fn an_icon_button_shows_its_label_once_the_pointer_rests_on_it() {
    let stage = stage(WIDTH, HEIGHT, false);
    let toggle = tooltip(&stage, "Dark theme");
    stage.shell.navigate(Page::Review);
    let undo = tooltip(&stage, &undo_label());
    assert!(
        undo.2 - undo.0 > toggle.2 - toggle.0,
        "the undo button's tooltip {} px wide, the theme toggle's {} px",
        undo.2 - undo.0,
        toggle.2 - toggle.0
    );
}

// ---------------------------------------------------------------- decision chips

/// Review's decision chips whose label starts with one of `words` (a suggested chip's label adds
/// ", suggested"), each once, left to right.
fn decision_chips(ui: &AppWindow, words: &[&str]) -> Vec<(String, ElementHandle)> {
    of_type(ui, "OptionChip")
        .into_iter()
        .filter_map(|chip| {
            let label = chip.accessible_label()?.to_string();
            words
                .iter()
                .any(|w| label.starts_with(w))
                .then_some((label, chip))
        })
        .collect()
}

/// The mark glyph a decision chip draws beside its word, if it draws one.
fn mark_glyph(chip: &ElementHandle) -> Option<ElementHandle> {
    settle();
    chip.query_descendants()
        .match_inherits("MarkGlyph")
        .find_first()
}

/// How far in from a decision chip's left and right borders its glyph and word are drawn, in
/// pixels: across the rows of the word, from 2 px in from each border (clear of the border), the
/// first and the last column holding a pixel at least half way from the chip's `fill` to `ink`.
/// A column counts once the drawing covers about half of it, so an edge reads within half a
/// pixel of where it lies.
fn drawn_inside(frame: &Frame, chip: &ElementHandle, fill: Rgb, ink: Rgb) -> (f32, f32) {
    settle();
    let (p, s) = (chip.absolute_position(), chip.size());
    // the word: the upper of the chip's two texts, its key hint lying under it
    let word = chip
        .query_descendants()
        .match_type_name("Text")
        .find_all()
        .into_iter()
        .min_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .expect("the chip's word");
    let (top, height) = (word.absolute_position().y, word.size().height);
    let sum = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
    let half = (sum(fill) + sum(ink)) / 2;
    let drawn: Vec<u32> = ((p.x + 2.0) as u32..(p.x + s.width - 2.0) as u32)
        .filter(|&x| {
            (top as u32..(top + height) as u32).any(|y| sum(frame.at(x as f32, y as f32)) <= half)
        })
        .collect();
    let (Some(&first), Some(&last)) = (drawn.first(), drawn.last()) else {
        panic!("nothing drawn on the chip at ({}, {})", p.x, p.y);
    };
    (first as f32 - p.x, p.x + s.width - (last + 1) as f32)
}

/// A special decision chip is never narrower than its glyph and word (demo, light, motion off, at
/// 1440 × 900 and at 1280 × 800): Blank, Multi and Unreadable on a marks item, and Not on roster
/// and Duplicate on an identity item, each draw them at least 8 px in from both borders, the
/// chip's padding.
#[test]
fn a_special_decision_chip_is_never_narrower_than_its_glyph_and_word() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let (fill, ink) = (rgb(t.get_surface_raised()), rgb(t.get_ink()));
    let sizes = [(WIDTH, HEIGHT), (MIN_WIDTH, MIN_HEIGHT)];
    let fit = |words: &[&str]| {
        for (width, height) in sizes {
            stage.resize(width, height);
            let chips = decision_chips(ui, words);
            assert_eq!(chips.len(), words.len(), "{words:?} at {width}x{height}");
            let frame = stage.frame();
            for (label, chip) in &chips {
                let (left, right) = drawn_inside(&frame, chip, fill, ink);
                assert!(
                    left >= 8.0 && right >= 8.0,
                    "{label} at {width}x{height}: drawn {left} px in from its left border and \
                     {right} px from its right, {} px wide",
                    chip.size().width
                );
            }
        }
    };
    stage.shell.navigate(Page::Review);
    fit(&["Blank", "Multi", "Unreadable"]);
    click(ui, &one(ui, "Identity, 5"));
    fit(&["Not on roster", "Duplicate"]);
}

/// A decision chip draws a mark glyph only beside a mark (demo, light): Blank, Multi and
/// Unreadable each draw theirs; an identity item's Not on roster and Duplicate draw their word
/// alone, as no mark names what they decide.
#[test]
fn only_a_marks_decision_chip_draws_a_mark_glyph() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    stage.shell.navigate(Page::Review);
    let marks = decision_chips(ui, &["Blank", "Multi", "Unreadable"]);
    assert_eq!(marks.len(), 3, "the marks item's special chips");
    for (label, chip) in &marks {
        assert!(mark_glyph(chip).is_some(), "{label} draws no glyph");
    }
    click(ui, &one(ui, "Identity, 5"));
    let identity = decision_chips(ui, &["Not on roster", "Duplicate"]);
    assert_eq!(identity.len(), 2, "the identity item's special chips");
    for (label, chip) in &identity {
        assert!(mark_glyph(chip).is_none(), "{label} draws a mark glyph");
    }
}

/// The contrast of two colours as WCAG 2 reckons it, from 1 (alike) to 21 (black on white).
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.0) + 0.7152 * linear(c.1) + 0.0722 * linear(c.2)
    };
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The Blank glyph can be seen on a light chip (demo, motion off): at least 24 pixels of its
/// 14 px box reach 3:1 against the chip's fill, as a graphic must; each of its eight dots gives
/// three or more, wherever the chip puts them.
#[test]
fn the_blank_glyph_can_be_seen_on_a_light_chip() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let fill = rgb(ui.global::<Theme>().get_surface_raised());
    stage.shell.navigate(Page::Review);
    let blank = one(ui, "Blank");
    let glyph = mark_glyph(&blank).expect("Blank's glyph");
    let frame = stage.frame();
    let (p, s) = (glyph.absolute_position(), glyph.size());
    let seen = (p.x as u32..(p.x + s.width).ceil() as u32)
        .flat_map(|x| (p.y as u32..(p.y + s.height).ceil() as u32).map(move |y| (x, y)))
        .filter(|&(x, y)| contrast(frame.at(x as f32, y as f32), fill) >= 3.0)
        .count();
    assert!(
        seen >= 24,
        "{seen} pixels of the Blank glyph reach 3:1 against the chip's {fill:?}"
    );
}

// ---------------------------------------------------------------- floating surfaces

/// The one floating bar or card of `type_name` the window shows.
fn floating(ui: &AppWindow, type_name: &str) -> ElementHandle {
    let shown = of_type(ui, type_name);
    assert_eq!(
        shown.len(),
        1,
        "one {type_name} shown, found {}",
        shown.len()
    );
    shown.into_iter().next().expect("one")
}

/// With motion on, a floating bar that a click opens fades in over the base duration, and one
/// that a key opens shows at once (demo, Results, light): the Exports bar clicked open shows at
/// +0 ms what was drawn there before, at half the base duration an edge part way to
/// `border-strong`, and at its end its `surface-raised` fill and `border-strong` edge; Escape
/// closes it at once, and Return on Export…, which has the keyboard back, opens it again at once.
#[test]
fn a_floating_bar_fades_in_when_a_click_opens_it_and_shows_at_once_when_a_key_does() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let shown = (rgb(t.get_surface_raised()), rgb(t.get_border_strong()));
    let base = ms(t.get_duration_base());
    assert!(base > 0, "motion is on");
    let results = ui.global::<ResultsVM>();
    stage.shell.navigate(Page::Results);
    let closed = stage.frame();
    click(ui, &one(ui, "Export…"));
    assert!(results.get_export_open(), "Export… opens the Exports bar");
    // at the bar's mid-height, its fill 4 px in from its left edge and that edge: half way, the
    // edge is still far from what lies under it, where the fill may be near white already
    let bar = floating(ui, "ExportBar");
    let (p, s) = (bar.absolute_position(), bar.size());
    let y = p.y + s.height / 2.0;
    let drawn = |frame: &Frame| (frame.at(p.x + 4.0, y), frame.at(p.x, y));
    let under = drawn(&closed);
    assert!(
        under.0 != shown.0 && under.1 != shown.1,
        "what lies under the bar: {under:?}"
    );
    assert_eq!(drawn(&stage.frame()), under, "clicked open, +0 ms");
    stage.advance(base / 2);
    let (_, edge) = drawn(&stage.frame());
    assert!(
        between(edge, under.1, shown.1),
        "+{} ms: the edge {edge:?}, not between {:?} and {:?}",
        base / 2,
        under.1,
        shown.1
    );
    stage.advance(base - base / 2);
    assert_eq!(drawn(&stage.frame()), shown, "+{base} ms");
    special(ui, Key::Escape);
    assert!(!results.get_export_open(), "Escape closes the bar");
    assert_eq!(drawn(&stage.frame()), under, "closed, +0 ms");
    // the keyboard is back on Export… once the window has settled
    settle();
    special(ui, Key::Return);
    assert!(results.get_export_open(), "Return on Export… opens the bar");
    assert_eq!(drawn(&stage.frame()), shown, "opened by a key, +0 ms");
}

/// Under Reduce motion a floating bar that a click opens shows at once (demo, Results, light):
/// the Exports bar is `surface-raised` at +0 ms.
#[test]
fn a_floating_bar_shows_at_once_under_reduce_motion() {
    let stage = stage(WIDTH, HEIGHT, false);
    let ui = &stage.ui;
    let raised = rgb(ui.global::<Theme>().get_surface_raised());
    stage.shell.navigate(Page::Results);
    click(ui, &one(ui, "Export…"));
    let bar = floating(ui, "ExportBar");
    assert_eq!(stage.frame().inset(&bar, 4.0), raised, "+0 ms");
}

/// With motion on, every floating bar and card fades in as it opens and ends at its fill (demo,
/// light): New exam, the Remark import, Add scans, Cancel run, Exports, Release, Compare, a run's
/// notice and About Mizan, each opened with no key pressed, are not drawn yet at +0 ms and are
/// `surface-raised` after the base duration, those that take the keyboard as they open too.
#[test]
fn every_floating_bar_and_card_fades_in_over_the_base_duration() {
    use shell_slint::ui::RemarkVM;
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let raised = rgb(t.get_surface_raised());
    let base = ms(t.get_duration_base());
    let (app, ex, rs, rm, sc) = (
        ui.global::<App>(),
        ui.global::<ExamsVM>(),
        ui.global::<ResultsVM>(),
        ui.global::<RemarkVM>(),
        ui.global::<ScanVM>(),
    );
    type Surface<'a> = (&'a str, Page, Box<dyn Fn(bool) + 'a>);
    let surfaces: Vec<Surface> = vec![
        ("NewExamBar", Page::Exams, Box::new(|v| ex.set_new_open(v))),
        (
            "RemarkNewPanel",
            Page::Exams,
            Box::new(|v| {
                ex.set_new_open(v);
                rm.set_new_panel(v);
            }),
        ),
        (
            "AddScansBar",
            Page::Scan,
            Box::new(|v| {
                // the demo adds no scans
                sc.set_can_add(true);
                sc.set_add_open(v);
            }),
        ),
        (
            "CancelBar",
            Page::Scan,
            Box::new(|v| {
                // as if a run were going
                sc.set_can_cancel(true);
                sc.set_cancel_confirm(v);
            }),
        ),
        (
            "ExportBar",
            Page::Results,
            Box::new(|v| rs.set_export_open(v)),
        ),
        (
            "ReleaseBar",
            Page::Results,
            Box::new(|v| rs.set_release_open(v)),
        ),
        ("CompareBar", Page::Results, Box::new(|v| rm.set_cmp_bar(v))),
        (
            "Notice",
            Page::Exams,
            Box::new(|v| {
                app.set_notice_title("Graded 24 sheets".into());
                app.set_notice_text("Every sheet was read; 3 answers wait for review.".into());
                app.set_notice_open(v);
            }),
        ),
        (
            "AboutCard",
            Page::Settings,
            Box::new(|v| {
                // Settings' own: About Mizan… opens it and its close button closes it, both
                // clicked
                let button = if v {
                    "About Mizan…"
                } else {
                    "Close About Mizan (Esc)"
                };
                click(ui, &one(ui, button));
            }),
        ),
    ];
    for (type_name, page, open) in &surfaces {
        stage.shell.navigate(*page);
        open(true);
        let surface = floating(ui, type_name);
        assert_ne!(
            stage.frame().inset(&surface, 4.0),
            raised,
            "{type_name}, +0 ms"
        );
        stage.advance(base);
        assert_eq!(
            stage.frame().inset(&surface, 4.0),
            raised,
            "{type_name}, +{base} ms"
        );
        open(false);
    }
}

/// The close dialog shows at once, its card and the scrim around it, with motion on and no key
/// pressed (demo, light): the card is `surface-raised` at +0 ms, and the scrim beside it is drawn
/// at +0 ms as it is after the base duration.
#[test]
fn the_close_dialog_and_its_scrim_show_at_once() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let t = ui.global::<Theme>();
    let raised = rgb(t.get_surface_raised());
    let base = ms(t.get_duration_base());
    let app = ui.global::<App>();
    let closed = stage.frame();
    app.set_close_text("An exam is being graded. Closing cancels it.".into());
    app.set_close_open(true);
    let card = one(ui, "Close Mizan?");
    let shown = stage.frame();
    assert_eq!(shown.inset(&card, 4.0), raised, "the card, +0 ms");
    // half way from the window's left edge to the card: the scrim, clear of the card's shadow
    let (p, s) = (card.absolute_position(), card.size());
    let (x, y) = (p.x / 2.0, p.y + s.height / 2.0);
    assert_ne!(shown.at(x, y), closed.at(x, y), "the scrim, +0 ms");
    stage.advance(base);
    let later = stage.frame();
    assert_eq!(later.at(x, y), shown.at(x, y), "the scrim, +{base} ms");
    assert_eq!(later.inset(&card, 4.0), raised, "the card, +{base} ms");
}

// ---------------------------------------------------------------- text sizes

/// The smallest size DESIGN.md allows text, in pixels.
const SMALLEST_TEXT: f64 = 11.0;

/// The lengths in pixels written out in `value` (`10px`, `10.5px`).
fn pixels(value: &[char]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < value.len() {
        let starts = value[i].is_ascii_digit()
            && i.checked_sub(1)
                .is_none_or(|p| !is_name(value[p]) && value[p] != '.');
        if !starts {
            i += 1;
            continue;
        }
        let end = (i..value.len())
            .find(|&j| !(value[j].is_ascii_digit() || value[j] == '.'))
            .unwrap_or(value.len());
        let px = value.get(end) == Some(&'p')
            && value.get(end + 1) == Some(&'x')
            && !value.get(end + 2).is_some_and(|&c| is_name(c));
        if px && let Ok(n) = value[i..end].iter().collect::<String>().parse() {
            out.push(n);
        }
        i = end;
    }
    out
}

/// What sets text below 11 px in `files` (each by its name below `ui/` and its text), one line
/// each: a `font-size` or `default-font-size`, or one of the theme's text sizes, whose value
/// writes out a smaller length. A size worked out from another, as the paper overlay's badge is
/// from the bubble, passes on a floor of 11 px or more.
fn small_text(files: &[(String, String)]) -> Vec<String> {
    let mut faults = Vec::new();
    for (name, text) in files {
        let code = code_only(text);
        let line = |at: usize| code[..at].iter().filter(|&&c| c == '\n').count() + 1;
        for (at, word) in words(&code) {
            let sized = word == "font-size"
                || word == "default-font-size"
                || (name == "theme.slint" && word.starts_with("text-"));
            // a binding: the name at the start of a statement, a colon, and the value up to
            // the semicolon
            let before = code[..at].iter().rev().find(|c| !c.is_whitespace());
            let after = (at + word.len()..code.len()).find(|&i| !code[i].is_whitespace());
            if !sized
                || !matches!(before, None | Some(';' | '{' | '}' | '>'))
                || after.is_none_or(|i| code[i] != ':')
            {
                continue;
            }
            let colon = after.expect("a colon");
            let end = (colon..code.len())
                .find(|&i| code[i] == ';')
                .unwrap_or(code.len());
            let value = &code[colon + 1..end];
            for px in pixels(value).into_iter().filter(|&px| px < SMALLEST_TEXT) {
                faults.push(format!(
                    "{name}:{}: {word}: {} sets text at {px} px, below {SMALLEST_TEXT} px",
                    line(at),
                    value.iter().collect::<String>().trim()
                ));
            }
        }
    }
    faults
}

/// No text is set below 11 px, the smallest size DESIGN.md allows: no font size in the markup,
/// and none of the theme's text sizes, writes out a smaller length, while a size worked out from
/// another may rest on a floor of 11 px. Samples show what the guard refuses and what it lets
/// through.
#[test]
fn no_text_is_set_below_11_px() {
    let faults = small_text(&markup());
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    let sample = |body: &str| {
        small_text(&[(
            "sample.slint".to_string(),
            format!("component Sample inherits Text {{\n    {body}\n}}\n"),
        )])
    };
    for refused in [
        "font-size: 10px;",
        "font-size: max(10px, root.width * 0.24);",
        "font-size: root.small ? 10.5px : Theme.text-sm;",
        "default-font-size: 9px;",
    ] {
        assert!(!sample(refused).is_empty(), "{refused}");
    }
    for allowed in [
        "font-size: Theme.text-2xs;",
        "font-size: max(11px, root.width * 0.24);",
        "width: 10px; font-size: 12px;",
        "in property <length> font-size: 14px;",
        "width: root.small ? self.font-size : 4px;",
        "// font-size: 10px;\n    text: \"font-size: 10px;\";",
    ] {
        assert_eq!(sample(allowed), Vec::<String>::new(), "{allowed}");
    }
    let theme = "export global Theme {\n    out property <length> text-2xs: 10px;\n}\n";
    let faults = small_text(&[("theme.slint".to_string(), theme.to_string())]);
    assert!(faults.iter().any(|f| f.contains("text-2xs")), "{faults:?}");
}

// ---------------------------------------------------------------- scan crops

/// The block that opens at the first `{` in `code` from `from`: where its braces are.
fn braces(code: &[char], from: usize) -> Option<(usize, usize)> {
    let open = (from..code.len()).find(|&i| code[i] == '{')?;
    let mut depth = 0;
    let close = (open..code.len()).find(|&i| {
        match code[i] {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        depth == 0
    })?;
    Some((open, close))
}

/// What `property` is bound to on the first `element { … }` of `component` in `text`, spaces
/// dropped (comments and texts are not read), if it is bound there.
fn bound(text: &str, component: &str, element: &str, property: &str) -> Option<String> {
    let code = code_only(text);
    let words = words(&code);
    let next = |at: usize| (at..code.len()).find(|&i| !code[i].is_whitespace());
    let named = words
        .windows(2)
        .find(|w| w[0].1 == "component" && w[1].1 == component)?[1]
        .0;
    let (open, close) = braces(&code, named)?;
    let (at, _) = words.iter().find(|(at, w)| {
        (open..close).contains(at)
            && w == element
            && next(at + w.len()).is_some_and(|i| code[i] == '{')
    })?;
    let (open, close) = braces(&code, *at)?;
    let (at, _) = words
        .iter()
        .find(|(at, w)| (open..close).contains(at) && w == property)?;
    let colon = next(at + property.len()).filter(|&i| code[i] == ':')?;
    let end = (colon..close).find(|&i| code[i] == ';')?;
    Some(
        code[colon + 1..end]
            .iter()
            .filter(|c| !c.is_whitespace())
            .collect(),
    )
}

/// A magnified scan crop shows the scan's own pixels in the window, as the screenshots and the
/// stage draw it, and a crop shrunk below the screen's pixels is smoothed: ScanPaper's image asks
/// to be drawn pixel by pixel while a scan pixel covers a device pixel or more (`scale` logical
/// pixels to a scan pixel, `1px / 1phx` device pixels to a logical pixel). The headless renderers
/// draw every image pixel by pixel whatever it asks, so its binding is what a test can read.
#[test]
fn a_magnified_scan_crop_shows_the_scans_own_pixels() {
    let (_, widgets) = markup()
        .into_iter()
        .find(|(n, _)| n == "widgets.slint")
        .expect("widgets.slint");
    assert_eq!(
        bound(&widgets, "ScanPaper", "Image", "image-rendering").as_deref(),
        Some("root.scale*(1px/1phx)>=1?ImageRendering.pixelated:ImageRendering.smooth")
    );
}

// ---------------------------------------------------------------- the exams table

/// With motion on, a bar of the Exams table lands at once when its row shows another exam
/// (demo): after a search, the search cleared, a status chip clicked, one pressed with Space and
/// one with Return, and Show all exams, every row's bar is drawn at +0 ms as it is at the end of
/// `duration-slow` (the first row's bar moved with the search). A new share of the same exam, as
/// a running scan sends, still moves: drawn as before at +0 ms, at its new share by the end.
#[test]
fn an_exams_rows_bar_lands_at_once_when_the_row_shows_another_exam() {
    let stage = stage(WIDTH, HEIGHT, true);
    let ui = &stage.ui;
    let slow = ms(ui.global::<Theme>().get_duration_slow());
    let exams = ui.global::<ExamsVM>();
    let codes = || -> Vec<String> {
        exams
            .get_rows()
            .iter()
            .map(|r| r.code.to_string())
            .collect()
    };
    // the rows' bars, top to bottom, as `frame` draws them
    let bars = |frame: &Frame| -> Vec<Vec<Rgb>> {
        of_type(ui, "ProgressBar")
            .iter()
            .map(|b| bar_row(frame, b))
            .collect()
    };
    // after `what`: each bar drawn at +0 ms as at the end of duration-slow (the bars at the end)
    let at_once = |what: &str| -> Vec<Vec<Rgb>> {
        let now = bars(&stage.frame());
        stage.advance(slow);
        let end = bars(&stage.frame());
        assert_eq!(now.len(), end.len(), "{what}: the bars");
        for (n, (a, b)) in now.iter().zip(&end).enumerate() {
            assert_eq!(
                first_difference(a, b),
                None,
                "{what}: row {n}'s bar at +0 ms and at +{slow} ms (column, then, later)"
            );
        }
        end
    };
    let search = one(ui, "Search exams and courses");
    let before = bars(&stage.frame());
    assert_eq!(codes()[0], "CS 211");
    // a search: MATH 101 in CS 211's row
    click(ui, &search);
    type_text(ui, "MATH");
    special(ui, Key::Return);
    assert_eq!(codes(), ["MATH 101"]);
    let found = at_once("a search");
    assert_ne!(
        found[0], before[0],
        "the first row's bar shows MATH 101's share"
    );
    // the search cleared: CS 211 in the first row again
    for _ in 0..4 {
        special(ui, Key::Backspace);
    }
    special(ui, Key::Return);
    assert_eq!(codes()[..2], ["CS 211", "MATH 101"]);
    at_once("the search cleared");
    // a status chip clicked, the next pressed with Space and the one after with Return
    click(ui, &one(ui, "Scanning, 2"));
    assert_eq!(codes(), ["MATH 101", "STAT 201"]);
    at_once("Scanning clicked");
    special(ui, Key::Tab);
    key(ui, " ");
    assert_eq!(codes(), ["CS 211", "CHEM 101"]);
    at_once("In review pressed with Space");
    special(ui, Key::Tab);
    special(ui, Key::Return);
    assert_eq!(codes(), ["PHYS 110"]);
    at_once("Ready to release pressed with Return");
    // nothing found, then Show all exams
    click(ui, &search);
    type_text(ui, "zzz");
    special(ui, Key::Return);
    assert!(codes().is_empty(), "{:?}", codes());
    click(ui, &one(ui, "Show all exams"));
    assert_eq!(codes().len(), 8);
    let shown = at_once("Show all exams");
    // a new share of MATH 101 in its own row moves over duration-slow
    let rows = exams.get_rows();
    let mut math = rows.row_data(1).expect("a second row");
    assert_eq!(math.code, "MATH 101");
    math.progress = 0.9;
    rows.set_row_data(1, math);
    assert_eq!(
        bars(&stage.frame())[1],
        shown[1],
        "MATH 101's new share at +0 ms"
    );
    stage.advance(slow);
    assert_ne!(
        bars(&stage.frame())[1],
        shown[1],
        "MATH 101's new share at +{slow} ms"
    );
}
