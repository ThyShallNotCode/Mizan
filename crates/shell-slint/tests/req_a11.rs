//! A11 acceptance tests (IMPLEMENTATION.md §1, ADR-001 S7): the review flow is driven headless
//! through accessible labels and the keyboard, every screen renders in both themes, and every
//! interactive control carries a unique accessible label (DESIGN §8, §10).
//!
//! Each test runs on its own thread with its own Slint platform (the testing backend, or a
//! software-renderer platform for the tests that look at pixels: the render, clock, shadow and
//! fade tests).

mod support;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use shell_slint::backend::{Backend, Decision, ExamId, Lane, ReviewAction};
use shell_slint::bind::Shell;
use shell_slint::demo::{CS211, DemoBackend, MATH101};
use shell_slint::screenshot;
use shell_slint::ui::{
    App, AppWindow, ExamsVM, MarkState, OutcomesVM, Page, ResultsVM, ReviewVM, ScanVM, SetupVM,
    Theme,
};
use shell_slint::words::technical;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use support::a11::{
    all_texts, by_label, chord, chord_with, click, click_at, key, one, press_at, release_at,
    said_in_bar, selected_queue_row, settle, special, tab, type_text, undo_label, with_prefix,
};

struct Harness {
    ui: AppWindow,
    demo: Rc<RefCell<DemoBackend>>,
    shell: Rc<Shell>,
}

fn harness() -> Harness {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    Harness { ui, demo, shell }
}

fn cs211() -> ExamId {
    ExamId(CS211.into())
}

fn last_action(h: &Harness) -> (ReviewAction, String, bool) {
    let hist = h.demo.borrow().review_history(&cs211());
    let r = hist.last().expect("a recorded decision").clone();
    (r.action, r.serial, r.undone)
}

// ------------------------------------------------------------------------------------ flow

#[test]
fn req_a11_review_flow_through_accessible_labels() {
    let h = harness();
    let ui = &h.ui;
    assert_eq!(ui.global::<App>().get_page(), Page::Exams);

    // navigate to Review by its accessible label (a tab with the open count)
    let review = tab(ui, "Review, 30 open");
    assert_eq!(review.accessible_item_selected(), Some(false));
    review.invoke_accessible_default_action();
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    assert_eq!(
        tab(ui, "Review, 30 open").accessible_item_selected(),
        Some(true)
    );

    // read the first item: the selected queue row, the AccessKit text summary and the suggestion;
    // no-break spaces join each letter to its word and fill
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    let summary = with_prefix(ui, "Item summary: ");
    assert_eq!(summary.len(), 1);
    assert_eq!(
        summary[0].0,
        "Item summary: Question 17, version B. B\u{a0}filled\u{a0}0.82, D\u{a0}light\u{a0}0.31. \
         Suggestion B, engine."
    );
    let b = one(ui, "B, suggested");
    assert_eq!(b.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(b.accessible_description().as_deref(), Some("B"));
    assert_eq!(b.accessible_checked(), Some(false));
    one(ui, "D: ambiguous"); // the overlay of the light second mark
    one(ui, "B: filled");

    // choose an option by its label: the chip becomes checked, Accept names the choice
    let d = one(ui, "D");
    d.invoke_accessible_default_action();
    assert_eq!(one(ui, "D").accessible_checked(), Some(true));
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));

    // press Accept
    let accept = one(ui, "Accept D");
    assert_eq!(accept.accessible_description().as_deref(), Some("Enter"));
    accept.invoke_accessible_default_action();

    // the backend recorded the decision ...
    let (action, serial, undone) = last_action(&h);
    assert_eq!(
        action,
        ReviewAction::Resolve {
            decision: Decision::Option(3),
            accepted_suggestion: false,
            note: String::new(),
        }
    );
    assert_eq!((serial.as_str(), undone), ("0412", false));
    // ... and the queue advanced to the next item of the group
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );
    assert!(
        by_label(ui, "Q17 Version B, booklet 0412, MRK-001").is_empty(),
        "resolved item left the queue"
    );
    assert_eq!(
        tab(ui, "Review, 29 open").accessible_item_selected(),
        Some(true)
    );
    assert_eq!(ui.global::<ReviewVM>().get_resolved(), 129);

    // accept the suggestion as is (no choice): recorded as an accepted suggestion
    one(ui, "Accept B").invoke_accessible_default_action();
    let (action, serial, _) = last_action(&h);
    assert_eq!(serial, "0377");
    assert!(matches!(
        action,
        ReviewAction::Resolve {
            decision: Decision::Option(1),
            accepted_suggestion: true,
            ..
        }
    ));

    // undo through its button re-opens the item (a compensating event)
    one(ui, &undo_label()).invoke_accessible_default_action();
    assert!(last_action(&h).2, "the last event is marked undone");
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );

    // defer and escalate are recorded and advance
    one(ui, "Defer").invoke_accessible_default_action();
    assert_eq!(last_action(&h).0, ReviewAction::Defer);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0450, MRK-001"
    );
    one(ui, "Escalate to instructor").invoke_accessible_default_action();
    assert_eq!(last_action(&h).0, ReviewAction::Escalate);

    // the special marks are chips too
    one(ui, "Blank").invoke_accessible_default_action();
    assert_eq!(h.shell.pending(), Some(Decision::Blank));
    assert_eq!(one(ui, "Blank").accessible_checked(), Some(true));

    // a disabled control exposes its state and ignores its default action: blind verify
    // items have no suggestion, so Accept stays disabled until something is chosen
    let blind = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id)
        .unwrap();
    h.shell.select_item(Some(blind));
    let accept = one(ui, "Choose what is marked");
    assert_eq!(accept.accessible_enabled(), Some(false));
    let n = h.demo.borrow().review_history(&cs211()).len();
    accept.invoke_accessible_default_action();
    assert_eq!(h.demo.borrow().review_history(&cs211()).len(), n);
    assert!(
        by_label(ui, "B, suggested").is_empty(),
        "blind items show no suggestion"
    );
    assert!(
        with_prefix(ui, "B: ").is_empty(),
        "blind items show no overlays"
    );
    // ... and the engine's per-bubble reading never reaches the frame (§13.4)
    let bubbles = ui.global::<ReviewVM>().get_bubbles();
    assert!(bubbles.row_count() > 0);
    for b in bubbles.iter() {
        assert_eq!(b.fill, 0.0, "blind bubble {} carries a fill", b.label);
        assert!(b.fill_text.is_empty());
        assert_eq!(b.mark, MarkState::Blank);
        assert!(!b.overlay);
    }
    assert_eq!(ui.global::<ReviewVM>().get_other_fills().row_count(), 0);
}

#[test]
fn req_a11_one_mouse_click_activates_each_tab_and_button() {
    // Mouse users, not just the accessibility actions above: a keyboard FocusScope declared
    // over a TouchArea took the first press to gain focus, so every tab and button needed two
    // clicks. One press-and-release must switch the page.
    let h = harness();
    let ui = &h.ui;
    let tabs = [
        ("Setup", Page::Setup),
        ("Scan", Page::Scan),
        ("Review", Page::Review),
        ("Results", Page::Results),
        ("Outcomes", Page::Outcomes),
        ("Settings", Page::Settings),
        ("Exams", Page::Exams),
    ];
    for (label, page) in tabs {
        let e = with_prefix(ui, label)
            .into_iter()
            .map(|(_, e)| e)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
            .unwrap_or_else(|| panic!("a tab labelled {label:?}"));
        click(ui, &e);
        assert_eq!(
            ui.global::<App>().get_page(),
            page,
            "one click on {label:?}"
        );
    }
    // a Button (the exam drawer's), not only the rail
    click(ui, &one(ui, "Open results"));
    assert_eq!(ui.global::<App>().get_page(), Page::Results);
}

/// The exam rows on screen: (row index, top, height, right edge).
fn exam_rows(ui: &AppWindow) -> Vec<(usize, f32, f32, f32)> {
    let rows = ui.global::<ExamsVM>().get_rows();
    (0..rows.row_count())
        .filter_map(|i| {
            let e = by_label(ui, &rows.row_data(i)?.label).into_iter().next()?;
            let (p, s) = (e.absolute_position(), e.size());
            Some((i, p.y, s.height, p.x + s.width))
        })
        .collect()
}

/// The minimum window, where the exam drawer lies over the table.
fn minimum_window(h: &Harness) {
    h.ui.window()
        .set_size(slint::LogicalSize::new(1280.0, 800.0));
    slint::platform::update_timers_and_animations();
}

#[test]
fn req_a11_a_click_on_the_narrow_drawer_stays_in_the_drawer() {
    // Under 1420 px the drawer covers the right of the table, and a press on its background
    // went through to the row underneath and changed the exam.
    let h = harness();
    let ui = &h.ui;
    minimum_window(&h);
    let ex = ui.global::<ExamsVM>();
    assert!(
        ex.get_drawer_open(),
        "the drawer of the current exam is open"
    );
    let selected = ex.get_selected();
    let (_, top, height, right) = exam_rows(ui)
        .into_iter()
        .find(|r| r.0 as i32 != selected)
        .expect("a row other than the selected one");
    // the drawer's right margin, beside no control, over the right end of that row
    let x = right - 16.0;
    assert!(
        x > one(ui, "Open results").absolute_position().x,
        "the spot is on the drawer"
    );
    click_at(ui, x, top + height / 2.0);
    assert_eq!(
        ex.get_selected(),
        selected,
        "the exam behind stays unselected"
    );
    assert!(ex.get_drawer_open());
}

#[test]
fn req_a11_a_click_between_the_new_exam_buttons_reaches_nothing_behind() {
    // The New-exam form floats over the table: a press between its buttons took focus from
    // the field being typed in, and the next one selected the exam behind the form.
    let h = harness();
    let ui = &h.ui;
    minimum_window(&h);
    let ex = ui.global::<ExamsVM>();
    ex.set_new_open(true);
    slint::platform::update_timers_and_animations();
    let left = one(ui, "Import from Remark export…");
    let right = one(ui, "Cancel");
    let (lp, ls, rp) = (
        left.absolute_position(),
        left.size(),
        right.absolute_position(),
    );
    let (gx, gy) = ((lp.x + ls.width + rp.x) / 2.0, lp.y + ls.height / 2.0);
    let rows = exam_rows(ui);
    let behind = rows
        .iter()
        .find(|r| gy >= r.1 && gy < r.1 + r.2)
        .map(|r| r.0)
        .expect("an exam row behind the gap");
    // make another exam current, so a press that falls through would show
    let other = rows
        .iter()
        .find(|r| r.0 != behind)
        .expect("a second exam")
        .0;
    ex.invoke_select(ex.get_rows().row_data(other).expect("row").id);
    ex.set_new_open(true);
    slint::platform::update_timers_and_animations();
    assert_eq!(ex.get_selected(), other as i32);
    // the form opens with the focus in its first field
    type_text(ui, "a");
    click_at(ui, gx, gy);
    type_text(ui, "b");
    click_at(ui, gx, gy);
    assert_eq!(
        ex.get_selected(),
        other as i32,
        "the exam behind the form stays unselected"
    );
    assert!(ex.get_new_open(), "the form stays open");
    assert_eq!(ex.get_new_scans(), "ab", "the field kept the focus");
}

#[test]
fn req_a11_review_keyboard_path_with_physical_keys() {
    let h = harness();
    let ui = &h.ui;

    // Ctrl+4 jumps to Review (global keys reach the window's focus scope)
    chord(ui, Key::Control, "4");
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );

    // a letter chooses, Enter commits
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));
    special(ui, Key::Return);
    let (action, serial, _) = last_action(&h);
    assert_eq!(serial, "0412");
    assert!(matches!(
        action,
        ReviewAction::Resolve {
            decision: Decision::Option(3),
            ..
        }
    ));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );

    // a digit chooses by position: 2 = B
    key(ui, "2");
    assert_eq!(h.shell.pending(), Some(Decision::Option(1)));
    // typed Arabic option letter (abjad): ج = C
    key(ui, "ج");
    assert_eq!(h.shell.pending(), Some(Decision::Option(2)));
    // the A position under the Arabic (101) layout produces ش: still A
    key(ui, "ش");
    assert_eq!(h.shell.pending(), Some(Decision::Option(0)));
    // Arabic-Indic digit ٥ = E
    key(ui, "٥");
    assert_eq!(h.shell.pending(), Some(Decision::Option(4)));
    special(ui, Key::Return);
    let (action, serial, _) = last_action(&h);
    assert_eq!(serial, "0377");
    assert!(matches!(
        action,
        ReviewAction::Resolve {
            decision: Decision::Option(4),
            accepted_suggestion: false,
            ..
        }
    ));

    // Ctrl+Z undoes; Ctrl+Z under the Arabic layout (ئ on the Z position) as well
    chord(ui, Key::Control, "z");
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );
    assert!(last_action(&h).2);

    // special marks: Backspace = blank, Ctrl+M = multi, Ctrl+U = unreadable (ة on M, Arabic)
    special(ui, Key::Backspace);
    assert_eq!(h.shell.pending(), Some(Decision::Blank));
    chord(ui, Key::Control, "m");
    assert_eq!(h.shell.pending(), Some(Decision::Multi));
    chord(ui, Key::Control, "u");
    assert_eq!(h.shell.pending(), Some(Decision::Unreadable));
    chord(ui, Key::Control, "ة");
    assert_eq!(h.shell.pending(), Some(Decision::Multi));

    // arrows move through the queue without deciding
    let before = h.demo.borrow().review_history(&cs211()).len();
    special(ui, Key::DownArrow);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0450, MRK-001"
    );
    special(ui, Key::UpArrow);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );
    assert_eq!(h.demo.borrow().review_history(&cs211()).len(), before);

    // Shift+Enter applies the suggestion to the whole group (3 → all closed)
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: char::from(Key::Shift).to_string().into(),
    });
    special(ui, Key::Return);
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: char::from(Key::Shift).to_string().into(),
    });
    assert!(matches!(
        last_action(&h).0,
        ReviewAction::ApplyToGroup { .. }
    ));
    assert_eq!(
        selected_queue_row(ui),
        "Q26 Version B, booklet 0603, MRK-001"
    );

    // Ctrl+D defers (ي is D under the Arabic layout)
    chord(ui, Key::Control, "ي");
    assert_eq!(last_action(&h).0, ReviewAction::Defer);

    // single-key shortcuts can be switched off (WCAG 2.1.4): letters stop working, Enter does not
    ui.global::<App>().invoke_set_single_key(false);
    let pending = h.shell.pending();
    key(ui, "c");
    assert_eq!(h.shell.pending(), pending);
}

#[test]
fn req_a11_identity_lane_and_candidates_by_label() {
    let h = harness();
    let ui = &h.ui;
    tab(ui, "Review, 30 open").invoke_accessible_default_action();
    one(ui, "Identity, 5").invoke_accessible_default_action();
    assert_eq!(h.shell.lane(), Lane::Identity);
    assert_eq!(
        selected_queue_row(ui),
        "Booklet 0277, writer error, IDN-004"
    );
    let top = one(
        ui,
        "Candidate 1, Sara Al-Qahtani, سارة القحطاني, 0.91, suggested",
    );
    assert_eq!(top.accessible_checked(), Some(false));
    // key 2 chooses the second candidate; Enter commits it
    key(ui, "2");
    assert_eq!(h.shell.pending(), Some(Decision::Candidate(1)));
    assert_eq!(
        one(ui, "Candidate 2, Lama Al-Shehri, لمى الشهري, 0.05").accessible_checked(),
        Some(true)
    );
    one(ui, "Accept candidate 2").invoke_accessible_default_action();
    assert!(matches!(
        last_action(&h).0,
        ReviewAction::Resolve {
            decision: Decision::Candidate(1),
            ..
        }
    ));
    // N = not on roster on the next item
    key(ui, "n");
    assert_eq!(h.shell.pending(), Some(Decision::NotOnRoster));
}

/// The demo records a duplicate: its identity items offer Duplicate beside Not on roster, the
/// chip names its key, D, and D chooses it.
#[test]
fn req_a11_the_demo_offers_duplicate_on_identity_items() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Identity, 5"));
    assert_eq!(h.shell.lane(), Lane::Identity);
    one(ui, "Not on roster");
    let chip = one(ui, "Duplicate");
    assert_eq!(chip.accessible_description().as_deref(), Some("D"));
    assert_eq!(chip.accessible_checked(), Some(false));
    settle();
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Duplicate));
    assert_eq!(one(ui, "Duplicate").accessible_checked(), Some(true));
}

/// At 1280 × 800 Setup's Checks card holds fewer findings than the demo has: its list scrolls
/// to the last one. The scroll view measured a wrapped message as one line, so its range fell
/// short (with a shorter page identity above it, it showed no scroll bar at all) and the last
/// finding stayed cut off.
#[test]
fn req_a11_setup_checks_scroll_to_the_last_finding() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    click(ui, &tab(ui, "Setup"));
    let list = one(ui, "Findings");
    let (top, bottom) = {
        let (p, s) = (list.absolute_position(), list.size());
        (p.y, p.y + s.height)
    };
    // the last finding's message (SCO-032, the mapping rows not approved), where it is drawn:
    // none while it lies wholly outside the list
    let last = || {
        support::a11::settle();
        ElementQuery::from_root(ui)
            .match_descendants()
            .find_all()
            .into_iter()
            .find(|e| {
                e.accessible_label()
                    .is_some_and(|l| l.contains("mapping rows not approved"))
            })
            .map(|e| {
                let (p, s) = (e.absolute_position(), e.size());
                (p.y, p.y + s.height)
            })
    };
    assert!(
        last().is_none_or(|(_, y1)| y1 > bottom),
        "the last finding starts out of view"
    );
    let x = list.absolute_position().x + 20.0;
    for _ in 0..20 {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(x, (top + bottom) / 2.0),
            delta_x: 0.0,
            delta_y: -40.0,
        });
    }
    let (y0, y1) = last().expect("the last finding is drawn");
    assert!(
        y0 >= top && y1 <= bottom,
        "the last finding scrolls into view: {y0}..{y1} in {top}..{bottom}"
    );
}

#[test]
fn req_a11_a_clicked_weight_cell_keeps_what_is_typed() {
    // Focusing a cell selected it by rebuilding every matrix row, which destroyed the text
    // input that had just taken the focus: what was typed next went nowhere. Then the click
    // left the caret where it landed, so typing 0.5 into a cell holding 1 saved 0.51.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    assert_eq!(ui.global::<App>().get_page(), Page::Setup);
    assert_eq!(
        one(ui, "Q02 CLO1 weight").accessible_value().as_deref(),
        Some("1")
    );
    click(ui, &one(ui, "Q02 CLO1 weight"));
    type_text(ui, "0.5");
    special(ui, Key::Return);
    let weight =
        |h: &Harness| h.demo.borrow().exam_setup(&cs211()).unwrap().mapping[1].cells[0].weight;
    assert_eq!(weight(&h), Some(0.5));
    assert_eq!(ui.global::<App>().get_message(), "Weight Q02 × CLO1: 0.5");
    assert_eq!(ui.global::<SetupVM>().get_sel_title(), "Q02 × CLO1");
    // the save refreshed the matrix, and the cell still has the focus
    chord(ui, Key::Control, "a");
    type_text(ui, "1");
    special(ui, Key::Return);
    assert_eq!(weight(&h), Some(1.0));
}

fn setup_cell(h: &Harness, row: usize, clo: usize) -> shell_slint::backend::MappingCell {
    h.demo.borrow().exam_setup(&cs211()).unwrap().mapping[row].cells[clo].clone()
}

#[test]
fn req_a11_the_cell_editor_saves_to_the_cell_it_edits() {
    // The editor beside the matrix committed, when it lost the focus, to the selected cell; a
    // click on another matrix cell had selected that one first, so the value landed there.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q02 CLO1 weight"));
    let q03 = setup_cell(&h, 2, 1);
    assert_ne!(q03.weight, Some(0.25));
    click(ui, &one(ui, "Weight of Q02 × CLO1"));
    type_text(ui, "0.25");
    click(ui, &one(ui, "Q03 CLO2 weight"));
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.25));
    assert_eq!(
        setup_cell(&h, 2, 1).weight,
        q03.weight,
        "the cell clicked next"
    );
    // the editor shows the cell clicked
    let su = ui.global::<SetupVM>();
    assert_eq!(su.get_sel_title(), "Q03 × CLO2");
    assert_eq!(
        one(ui, "Weight of Q03 × CLO2").accessible_value(),
        one(ui, "Q03 CLO2 weight").accessible_value()
    );
    // the note editor alike
    click(ui, &one(ui, "Note of Q03 × CLO2"));
    type_text(ui, "big-O");
    click(ui, &one(ui, "Q02 CLO1 weight"));
    assert_eq!(setup_cell(&h, 2, 1).note, "big-O");
    assert_ne!(setup_cell(&h, 1, 0).note, "big-O");
    assert_eq!(su.get_sel_title(), "Q02 × CLO1");
    // a value equal to the next cell's is saved too (it differs from the cell edited)
    click(ui, &one(ui, "Q03 CLO2 weight"));
    click(ui, &one(ui, "Weight of Q03 × CLO2"));
    type_text(ui, "0.25");
    click(ui, &one(ui, "Q02 CLO1 weight"));
    assert_eq!(setup_cell(&h, 2, 1).weight, Some(0.25));
}

#[test]
fn req_a11_the_selection_follows_the_focus_past_an_edit() {
    // Saving a weight moved the selection back to the cell saved after Tab had moved the focus
    // on: the selection mark and the cell editor stayed one cell behind the focus.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q02 CLO1 weight"));
    type_text(ui, "0.5");
    special(ui, Key::Tab);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
    let su = ui.global::<SetupVM>();
    assert_eq!(su.get_sel_title(), "Q02 × CLO2");
    let cells = su.get_rows().row_data(1).expect("row Q02").cells;
    let selected: Vec<bool> = (0..2)
        .map(|c| cells.row_data(c).expect("cell").selected)
        .collect();
    assert_eq!(selected, [false, true]);
    // what is typed now goes to the cell with the focus
    type_text(ui, "0.5");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 1).weight, Some(0.5));
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
}

/// The window loses and regains the focus (an alt-tab), with an event-loop turn after each: the
/// change handlers see the cell lose the focus and take it again.
fn switch_window_away_and_back(ui: &AppWindow) {
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    slint::platform::update_timers_and_animations();
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    slint::platform::update_timers_and_animations();
}

#[test]
fn req_a11_a_window_switch_keeps_what_was_typed_in_a_cell() {
    // A cell selected all of its text whenever it took the focus, the window becoming active
    // again too: what was typed after an alt-tab replaced what was typed before it. And a click
    // inside a note to add to it selected the whole note.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q03 CLO2 weight"));
    click(ui, &one(ui, "Note of Q03 × CLO2"));
    type_text(ui, "abc");
    switch_window_away_and_back(ui);
    type_text(ui, "def");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 2, 1).note, "abcdef");
    // a click at the end of a saved note puts the caret there: typing adds to the note
    click(ui, &one(ui, "Q03 CLO2 weight"));
    let note = one(ui, "Note of Q03 × CLO2");
    let (p, s) = (note.absolute_position(), note.size());
    click_at(ui, p.x + s.width - 10.0, p.y + s.height / 2.0);
    type_text(ui, "!");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 2, 1).note, "abcdef!");
    // a weight cell alike
    click(ui, &one(ui, "Q02 CLO1 weight"));
    type_text(ui, "0.2");
    switch_window_away_and_back(ui);
    type_text(ui, "5");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.25));
}

#[test]
fn req_a11_a_pointer_that_moves_during_a_click_still_replaces_the_weight() {
    // A click selected the cell's value only when the cell took the focus, after the press: a
    // pointer that moved a pixel before the release dragged the caret back and undid the
    // selection, so 0.5 typed into a cell holding 1 saved 0.51.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    let cell = one(ui, "Q02 CLO1 weight");
    assert_eq!(cell.accessible_value().as_deref(), Some("1"));
    let (p, s) = (cell.absolute_position(), cell.size());
    let (x, y) = (p.x + s.width / 2.0, p.y + s.height / 2.0);
    press_at(ui, x, y);
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(x + 1.0, y),
    });
    release_at(ui, x + 1.0, y);
    type_text(ui, "0.5");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
    assert_eq!(ui.global::<App>().get_message(), "Weight Q02 × CLO1: 0.5");
}

/// Shift+Tab as a keyboard sends it: Tab pressed while Shift is held.
fn shift_tab(ui: &AppWindow) {
    chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
}

#[test]
fn req_a11_typing_replaces_a_weight_tabbed_into() {
    // Slint's text input selects its text when Tab or Shift+Tab gives it the keyboard, but on
    // Windows and Linux only. On a Mac the caret stayed where it was: 0.5 typed into a cell
    // that holds 1, tabbed into, saved 0.51, a weight like any other.
    let h = harness();
    let ui = &h.ui;
    let su = ui.global::<SetupVM>();
    click(ui, &tab(ui, "Setup"));
    assert_eq!(
        one(ui, "Q02 CLO1 weight").accessible_value().as_deref(),
        Some("1")
    );
    // Shift+Tab from the empty cell after it
    click(ui, &one(ui, "Q02 CLO2 weight"));
    assert_eq!(su.get_sel_title(), "Q02 × CLO2");
    shift_tab(ui);
    assert_eq!(su.get_sel_title(), "Q02 × CLO1", "Shift+Tab left the cell");
    type_text(ui, "0.5");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
    assert_eq!(
        one(ui, "Q02 CLO1 weight").accessible_value().as_deref(),
        Some("0.5")
    );
    // Tab leaves the cell too
    special(ui, Key::Tab);
    assert_eq!(su.get_sel_title(), "Q02 × CLO2", "Tab left the cell");
    // Tab from the empty cell before one that holds 1
    assert_eq!(
        one(ui, "Q07 CLO2 weight").accessible_value().as_deref(),
        Some("1")
    );
    click(ui, &one(ui, "Q07 CLO1 weight"));
    special(ui, Key::Tab);
    assert_eq!(su.get_sel_title(), "Q07 × CLO2");
    type_text(ui, "0.5");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 6, 1).weight, Some(0.5));
    assert_eq!(ui.global::<App>().get_message(), "Weight Q07 × CLO2: 0.5");
}

#[test]
fn req_a11_typing_replaces_the_text_of_a_field_tabbed_into() {
    // As the weight cells: on a Mac a text field or the search field that Tab or Shift+Tab
    // gave the keyboard kept the caret where it was, and what was typed went into the old text.
    let h = harness();
    let ui = &h.ui;
    // a text field: the name in the audit trail, between Reduce motion and its Save button
    click(ui, &tab(ui, "Settings"));
    let app = ui.global::<App>();
    let name = || app.get_operator_name().to_string();
    // Save saves the name as it is, and has the keyboard
    click(ui, &one(ui, "Save your name"));
    shift_tab(ui);
    type_text(ui, "first");
    assert_eq!(name(), "first");
    // out of the field and back in, the other way
    shift_tab(ui);
    special(ui, Key::Tab);
    type_text(ui, "second");
    assert_eq!(name(), "second");
    // Tab leaves the field: Space presses Save, never replaces the name
    special(ui, Key::Tab);
    key(ui, " ");
    assert_eq!(name(), "second");
    // the search field, both ways
    click(ui, &tab(ui, "Exams"));
    let ex = ui.global::<ExamsVM>();
    let search = || ex.get_search_text().to_string();
    click(ui, &one(ui, "Search exams and courses"));
    type_text(ui, "cs");
    assert_eq!(search(), "cs");
    special(ui, Key::Tab);
    shift_tab(ui);
    type_text(ui, "ma");
    assert_eq!(search(), "ma");
    shift_tab(ui);
    special(ui, Key::Tab);
    type_text(ui, "x");
    assert_eq!(search(), "x");
    // Tab leaves it: Space presses the button after it, never replaces the search
    special(ui, Key::Tab);
    key(ui, " ");
    assert_eq!(search(), "x");
}

#[test]
fn req_a11_a_click_anywhere_in_the_search_field_gives_it_the_keyboard() {
    // The search field took a click only on its text: a click on its magnifier, inside its
    // frame, gave it nothing, and what was typed next went nowhere.
    let h = harness();
    let ui = &h.ui;
    let search = one(ui, "Search exams and courses");
    let (p, s) = (search.absolute_position(), search.size());
    click_at(ui, p.x + 12.0, p.y + s.height / 2.0);
    type_text(ui, "ab");
    assert_eq!(ui.global::<ExamsVM>().get_search_text(), "ab");
}

#[test]
fn req_a11_the_cell_editor_shows_a_weight_saved_as_it_took_the_focus() {
    // The matrix cell left behind saves its weight after the editor beside the matrix has the
    // focus; the editor, focused, kept showing the old value, and Enter saved it back.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q03 CLO2 weight"));
    click(ui, &one(ui, "Q02 CLO1 weight"));
    type_text(ui, "0.5");
    click(ui, &one(ui, "Weight of Q02 × CLO1"));
    slint::platform::update_timers_and_animations();
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
    assert_eq!(
        one(ui, "Weight of Q02 × CLO1")
            .accessible_value()
            .as_deref(),
        Some("0.5")
    );
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.5));
    // the value shown is selected: typing replaces it
    type_text(ui, "0.25");
    special(ui, Key::Return);
    assert_eq!(setup_cell(&h, 1, 0).weight, Some(0.25));
}

/// The answers of question `row` (0-based) in each key version.
fn key_answers(h: &Harness, row: usize) -> Vec<String> {
    let setup = h.demo.borrow().exam_setup(&cs211()).unwrap();
    setup.keys.iter().map(|k| k.answers[row].clone()).collect()
}

#[test]
fn req_a11_a_weight_typed_into_a_key_cell_never_changes_the_key() {
    // Tab from a row's last weight cell reaches the next row's key cells, and a key cell took
    // any character: a weight typed there set the key by position (1 = A), a published key
    // change.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    let before = key_answers(&h, 2);
    click(ui, &one(ui, "Q02 CLO5 weight"));
    type_text(ui, "0.5");
    special(ui, Key::Tab);
    assert_eq!(setup_cell(&h, 1, 4).weight, Some(0.5));
    type_text(ui, "1");
    special(ui, Key::Tab);
    type_text(ui, "0.5");
    assert_eq!(key_answers(&h, 2), before, "Q03's key is unchanged");
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("type a key letter"), "{msg}");
    // a letter still sets the key in the cell with the focus
    type_text(ui, "c");
    assert_eq!(key_answers(&h, 2)[1], "C");
}

#[test]
fn req_a11_shift_and_the_arrows_in_a_key_cell_are_no_key_entries() {
    // A key cell sent Shift, the arrows and Escape to the backend as key entries: an error
    // showed while typing a capital and stayed after Shift+Tab.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q02 CLO5 weight"));
    special(ui, Key::Tab);
    type_text(ui, "c");
    assert_eq!(key_answers(&h, 2)[0], "C");
    let su = ui.global::<SetupVM>();
    assert_eq!(su.get_error(), "");
    for k in [Key::Shift, Key::RightArrow, Key::CapsLock, Key::Escape] {
        special(ui, k);
        assert_eq!(su.get_error(), "", "{k:?} is no key entry");
    }
    chord(ui, Key::Shift, "d");
    assert_eq!(key_answers(&h, 2)[0], "D");
    assert_eq!(su.get_error(), "");
    assert_eq!(ui.global::<App>().get_message(), "Key Q03 version A: D");
}

// ------------------------------------------------------------------------------------ review

#[test]
fn req_a11_a_reviewer_note_stays_with_its_booklet() {
    // The note field kept its text when another item was opened (only a typed student number
    // was cleared), and Accept saved it with that item's decision: one student's personal note
    // in another student's record. Another exam showed it too.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    let rv = ui.global::<ReviewVM>();
    click(ui, &one(ui, "Reviewer note (personal data, PDPL)"));
    type_text(ui, "seen ill");
    assert_eq!(rv.get_note(), "seen ill");
    click(ui, &one(ui, "Q17 Version B, booklet 0377, MRK-001"));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );
    assert_eq!(rv.get_note(), "");
    click(ui, &one(ui, "Accept B"));
    let (action, serial, _) = last_action(&h);
    assert_eq!(serial, "0377");
    assert!(
        matches!(&action, ReviewAction::Resolve { note, .. } if note.is_empty()),
        "{action:?}"
    );
    // a note being typed survives a refresh of the item it is typed for
    click(ui, &one(ui, "Reviewer note (personal data, PDPL)"));
    type_text(ui, "x");
    h.shell.navigate(Page::Review);
    assert_eq!(rv.get_note(), "x");
    // another exam never shows it
    h.shell.select_exam(&ExamId(MATH101.into()));
    assert_eq!(rv.get_note(), "");
}

#[test]
fn req_a11_accept_names_the_answer_it_records() {
    // With nothing chosen Accept read "Accept suggestion", though it records an answer as
    // surely as with one chosen, and an identity's suggestion that is no candidate read
    // "Accept: not on roster". It names the answer it records, never after a colon.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    let accept = one(ui, "Accept B");
    assert_eq!(accept.accessible_description().as_deref(), Some("Enter"));
    assert!(by_label(ui, "Accept suggestion").is_empty());
    // another answer chosen, then the suggestion again
    one(ui, "D").invoke_accessible_default_action();
    one(ui, "Accept D");
    one(ui, "B, suggested").invoke_accessible_default_action();
    one(ui, "Accept B");
    // an identity's suggestion that is no candidate
    let rv = ui.global::<ReviewVM>();
    let booklet_0590 = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.serial == "0590")
        .map(|i| i.id);
    assert!(
        booklet_0590.is_some(),
        "the demo's identity item of booklet 0590"
    );
    h.shell.set_lane(Lane::Identity);
    h.shell.select_item(booklet_0590);
    assert_eq!(rv.get_accept_label(), "Accept not on roster");
    one(ui, "Accept not on roster");
    // no item of any lane says its answer after a colon
    for lane in Lane::ALL {
        h.shell.set_lane(lane);
        let queue = h.demo.borrow().review_queue(&cs211(), lane);
        for it in queue.groups.iter().flat_map(|g| &g.items) {
            h.shell.select_item(Some(it.id));
            let label = rv.get_accept_label();
            assert!(
                !label.contains(':') && label != "Accept suggestion",
                "{lane:?}, booklet {}: {label:?}",
                it.serial
            );
        }
    }
}

#[test]
fn req_a11_a_review_key_typed_in_a_field_leaves_the_rest_to_the_field() {
    // Ctrl+M, F1 and F2 pass through the note and the student-number field to the review
    // canvas. The canvas acted on them, then took the keyboard: the rest of the note or of the
    // number went to the canvas, where a letter chose an answer or moved through the queue and
    // a digit chose a candidate.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let rv = ui.global::<ReviewVM>();
    click(ui, &one(ui, "Reviewer note (personal data, PDPL)"));
    type_text(ui, "two ");
    chord(ui, Key::Control, "m");
    assert_eq!(h.shell.pending(), Some(Decision::Multi));
    type_text(ui, "marks");
    assert_eq!(rv.get_note(), "two marks", "typed after Ctrl+M");
    special(ui, Key::F2);
    assert!(!rv.get_registered());
    type_text(ui, ", one faint");
    assert_eq!(rv.get_note(), "two marks, one faint", "typed after F2");
    assert_eq!(h.shell.pending(), Some(Decision::Multi));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    // the student number of an identity item
    click(ui, &one(ui, "Identity, 5"));
    let pending = h.shell.pending();
    click(ui, &one(ui, "Student number"));
    type_text(ui, "12");
    special(ui, Key::F1);
    assert!(rv.get_help_open());
    type_text(ui, "2");
    assert_eq!(rv.get_student_entry(), "122", "typed after F1");
    assert_eq!(h.shell.pending(), pending);
}

/// The number of decisions recorded on the demo exam.
fn decisions(h: &Harness) -> usize {
    h.demo.borrow().review_history(&cs211()).len()
}

#[test]
fn req_a11_a_click_on_a_view_control_leaves_enter_to_the_decision() {
    // The view chips, the group headers and the contact tiles kept the keyboard after a
    // click: Enter then zoomed, toggled or collapsed instead of committing the decision.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let rv = ui.global::<ReviewVM>();
    let first = |prefix: &str, role: AccessibleRole| {
        with_prefix(ui, prefix)
            .into_iter()
            .map(|(_, e)| e)
            .find(|e| e.accessible_role() == Some(role))
            .unwrap_or_else(|| panic!("a control labelled {prefix:?}…"))
    };
    let controls = [
        "Open booklet ",
        "MRK-001 ",
        "Zoom ",
        "Overlay, Space",
        "Registered, F2",
    ];
    for prefix in controls {
        let n = decisions(&h);
        let control = first(prefix, AccessibleRole::Button);
        click(ui, &control);
        if prefix == "MRK-001 " {
            // collapsed, then expanded again
            click(ui, &first(prefix, AccessibleRole::Button));
        }
        let (zoom, overlay) = (rv.get_zoom(), rv.get_overlay());
        key(ui, "d");
        assert_eq!(h.shell.pending(), Some(Decision::Option(3)), "{prefix}");
        special(ui, Key::Return);
        assert_eq!(
            decisions(&h),
            n + 1,
            "Enter decides after a click on {prefix}…"
        );
        assert_eq!(
            (rv.get_zoom(), rv.get_overlay()),
            (zoom, overlay),
            "{prefix}"
        );
    }
}

#[test]
fn req_a11_after_a_click_on_the_top_bar_or_a_row_the_review_keys_work() {
    // The top bar sits outside the review canvas: after a click on Help or the theme switch,
    // the review keys went to the window and did nothing. A click on a queue row moved no
    // focus, so a key typed after a note went into the note.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Help for MRK-001 (F1)"));
    assert!(ui.global::<ReviewVM>().get_help_open());
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));
    special(ui, Key::F1);
    assert!(
        !ui.global::<ReviewVM>().get_help_open(),
        "F1 closes the help"
    );
    click(ui, &one(ui, "Dark theme"));
    key(ui, "b");
    assert_eq!(h.shell.pending(), Some(Decision::Option(1)));
    click(ui, &one(ui, "Light theme"));
    // the note, then another row: the next key decides, never types
    click(ui, &one(ui, "Reviewer note (personal data, PDPL)"));
    type_text(ui, "x");
    click(ui, &one(ui, "Q17 Version B, booklet 0377, MRK-001"));
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));
    assert_eq!(ui.global::<ReviewVM>().get_note(), "");
}

#[test]
fn req_a11_a_held_review_key_decides_once() {
    // The system repeats a key that is held down, and the canvas took every repeat as a new
    // press: Enter held a moment too long accepted the suggestions of the next items as well,
    // which the reviewer had not seen, each one a recorded decision. Held, a key that decides or
    // undoes acts once.
    use support::a11::{hold, hold_chord};
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let enter = char::from(Key::Return).to_string();
    let n = decisions(&h);
    // Enter accepts the suggestion of the item on screen, and of no other
    click(ui, &one(ui, "Q26 Version B, booklet 0603, MRK-001"));
    hold(ui, &enter, 3);
    assert_eq!(decisions(&h), n + 1, "Enter held");
    assert_eq!(last_action(&h).1, "0603");
    assert_eq!(
        selected_queue_row(ui),
        "Q09 Version A, booklet 0233, MRK-001"
    );
    assert_eq!(
        tab(ui, "Review, 29 open").accessible_item_selected(),
        Some(true)
    );
    // Ctrl+E escalates one item, Ctrl+R adds one to the rescan list
    hold_chord(ui, Key::Control, "e", 3);
    assert_eq!(decisions(&h), n + 2, "Ctrl+E held");
    assert_eq!(last_action(&h).0, ReviewAction::Escalate);
    assert_eq!(
        selected_queue_row(ui),
        "Q06 Version B, booklet 0518, MRK-001"
    );
    hold_chord(ui, Key::Control, "r", 3);
    assert_eq!(decisions(&h), n + 3, "Ctrl+R held");
    assert_eq!(last_action(&h).0, ReviewAction::AddToRescan);
    assert_eq!(
        selected_queue_row(ui),
        "Q13 Version A, booklet 0129, MRK-001"
    );
    // pressed three times, Enter decides three times
    for _ in 0..3 {
        special(ui, Key::Return);
    }
    assert_eq!(decisions(&h), n + 6);
    assert_eq!(
        selected_queue_row(ui),
        "Q19 Version A, booklet 0174, MRK-002"
    );
    // Shift+Enter applies to the group of the item on screen, not to the next group as well
    // (the two booklets of Q19, which now follow it)
    click(ui, &one(ui, "Q17 Version B, booklet 0412, MRK-001"));
    hold_chord(ui, Key::Shift, &enter, 3);
    assert_eq!(decisions(&h), n + 7, "Shift+Enter held");
    let (action, serial, _) = last_action(&h);
    assert!(
        matches!(action, ReviewAction::ApplyToGroup { .. }),
        "{action:?}"
    );
    assert_eq!(serial, "0412");
    assert_eq!(
        selected_queue_row(ui),
        "Q19 Version A, booklet 0174, MRK-002"
    );
    // Ctrl+D defers one item
    hold_chord(ui, Key::Control, "d", 3);
    assert_eq!(decisions(&h), n + 8, "Ctrl+D held");
    assert_eq!(
        last_action(&h),
        (ReviewAction::Defer, "0174".to_string(), false)
    );
    assert_eq!(
        selected_queue_row(ui),
        "Q19 Version A, booklet 0219, MRK-002"
    );
    // Ctrl+Z undoes the last decision, and leaves the ones before it
    hold_chord(ui, Key::Control, "z", 3);
    let history = h.demo.borrow().review_history(&cs211());
    assert_eq!(
        history.iter().filter(|r| r.undone).count(),
        1,
        "Ctrl+Z held"
    );
    assert!(history.last().is_some_and(|r| r.undone));
    assert_eq!(
        selected_queue_row(ui),
        "Q19 Version A, booklet 0174, MRK-002"
    );
}

#[test]
fn req_a11_a_held_answer_key_chooses_once_and_a_held_arrow_keeps_moving() {
    // A second press of an answer key takes the answer back, and the repeats of a held key
    // were taken as presses: D held a moment too long left D chosen or not, by the number of
    // repeats, and Enter then accepted the suggestion instead. Held, a key chooses, marks or
    // switches the view once; only moving through the queue and zooming follow the repeats.
    use support::a11::{hold, hold_chord};
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    let n = decisions(&h);
    // an answer letter, a digit, an Arabic letter, then the special marks
    hold(ui, "d", 1);
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)), "D held");
    hold(ui, "2", 3);
    assert_eq!(h.shell.pending(), Some(Decision::Option(1)), "2 held");
    hold(ui, "ج", 1);
    assert_eq!(h.shell.pending(), Some(Decision::Option(2)), "ج held");
    hold(ui, &char::from(Key::Backspace).to_string(), 1);
    assert_eq!(h.shell.pending(), Some(Decision::Blank), "Backspace held");
    hold_chord(ui, Key::Control, "m", 3);
    assert_eq!(h.shell.pending(), Some(Decision::Multi), "Ctrl+M held");
    hold_chord(ui, Key::Control, "u", 1);
    assert_eq!(h.shell.pending(), Some(Decision::Unreadable), "Ctrl+U held");
    // held again, the key takes its mark back, once
    hold_chord(ui, Key::Control, "u", 1);
    assert_eq!(h.shell.pending(), None, "Ctrl+U held again");
    // the view keys: the overlay, the original scan and the help
    let rv = ui.global::<ReviewVM>();
    assert!(rv.get_overlay() && rv.get_registered() && !rv.get_help_open());
    hold(ui, " ", 1);
    assert!(!rv.get_overlay(), "Space held");
    hold(ui, &char::from(Key::F2).to_string(), 1);
    assert!(!rv.get_registered(), "F2 held");
    hold(ui, &char::from(Key::F1).to_string(), 1);
    assert!(rv.get_help_open(), "F1 held");
    // the arrows, J and K move on while they are held
    hold(ui, &char::from(Key::DownArrow).to_string(), 2);
    assert_eq!(
        selected_queue_row(ui),
        "Q26 Version B, booklet 0603, MRK-001"
    );
    hold(ui, &char::from(Key::UpArrow).to_string(), 1);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0377, MRK-001"
    );
    hold(ui, "j", 1);
    assert_eq!(
        selected_queue_row(ui),
        "Q26 Version B, booklet 0603, MRK-001"
    );
    hold(ui, "k", 2);
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    // the zoom keys zoom on, between 2× and 4×
    key(ui, "+");
    assert_eq!(rv.get_zoom(), 4);
    hold(ui, "-", 1);
    assert_eq!(rv.get_zoom(), 2, "− held");
    hold(ui, "+", 1);
    assert_eq!(rv.get_zoom(), 4, "+ held");
    // identity items: a candidate's digit, N (not on roster) and D (duplicate)
    click(ui, &one(ui, "Identity, 5"));
    assert_eq!(h.shell.lane(), Lane::Identity);
    hold(ui, "2", 1);
    assert_eq!(h.shell.pending(), Some(Decision::Candidate(1)), "2 held");
    hold(ui, "n", 1);
    assert_eq!(h.shell.pending(), Some(Decision::NotOnRoster), "N held");
    hold(ui, "d", 3);
    assert_eq!(h.shell.pending(), Some(Decision::Duplicate), "D held");
    assert_eq!(decisions(&h), n, "nothing is recorded");
}

#[test]
fn req_a11_enter_held_on_the_way_into_review_decides_nothing() {
    // Review's canvas takes the keyboard as the screen opens. Opened with Enter on its tab, it
    // received the repeats of that same press, and each accepted the suggestion of an item the
    // reviewer had not seen yet.
    use support::a11::hold;
    let h = harness();
    let ui = &h.ui;
    // the keyboard on the Scan tab (a click on the tab of the page shown leaves it there), then
    // Tab to the Review tab
    click(ui, &tab(ui, "Scan"));
    click(ui, &tab(ui, "Scan"));
    special(ui, Key::Tab);
    let n = decisions(&h);
    hold(ui, &char::from(Key::Return).to_string(), 3);
    assert_eq!(
        ui.global::<App>().get_page(),
        Page::Review,
        "Enter on the Review tab opens Review"
    );
    assert_eq!(decisions(&h), n, "the repeats of that Enter decided");
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    // pressed again, Enter accepts the item on screen
    special(ui, Key::Return);
    assert_eq!(decisions(&h), n + 1);
    assert_eq!(last_action(&h).1, "0412");
}

#[test]
fn req_a11_enter_held_in_the_roster_search_decides_nothing() {
    // Enter in the roster search hands the keyboard back to the canvas, which then received the
    // repeats of that same press: a word searched with Enter held a moment too long accepted the
    // suggestion of the item on screen, and of the ones after it.
    use support::a11::hold;
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let n = decisions(&h);
    // "/" puts the keyboard in the field
    key(ui, "/");
    settle();
    type_text(ui, "name");
    hold(ui, &char::from(Key::Return).to_string(), 3);
    assert_eq!(decisions(&h), n, "the repeats of that Enter decided");
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("searched by student number"), "{msg}");
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    // the canvas has the keyboard again: pressed, Enter accepts the item on screen
    special(ui, Key::Return);
    assert_eq!(decisions(&h), n + 1);
    assert_eq!(last_action(&h).1, "0412");
}

#[test]
fn req_a11_the_queue_stays_where_the_reviewer_scrolled_it() {
    // The queue brought the item on show back into view whenever its rows changed: a click on
    // a group header threw the list to the item (to the lane's top when the header folded the
    // item's own group), so the header left the pointer, and the wheel was undone as soon as
    // the rows it brought in changed the list's estimated height.
    let h = harness();
    let ui = &h.ui;
    h.shell.select_exam(&ExamId(MATH101.into()));
    h.shell.navigate(Page::Review);
    let at = |label: &str| by_label(ui, label).first().map(|e| e.absolute_position().y);
    let rows_of = |code: &str| -> Vec<String> {
        ui.global::<ReviewVM>()
            .get_queue()
            .iter()
            .filter(|e| !e.header && e.code == code)
            .map(|e| e.a11y.to_string())
            .collect()
    };
    let marks = "MRK-001 Low-confidence mark, 23 items";
    let multi = "MRK-002 Multiple marks, 9 items";
    let first = one(ui, marks);
    let list = ElementHandle::find_by_element_type_name(ui, "ListView")
        .find(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            let q = first.absolute_position();
            (p.x..p.x + s.width).contains(&(q.x + 1.0))
                && (p.y..p.y + s.height).contains(&(q.y + 1.0))
        })
        .expect("the queue");
    let (p, s) = (list.absolute_position(), list.size());
    // the first group folded and an item of the next one chosen; the first group opened again
    // pushes that item out of view, and its header stays under the pointer
    click(ui, &one(ui, marks));
    assert!(rows_of("MRK-001").is_empty(), "the group is folded");
    click(ui, &one(ui, &rows_of("MRK-002")[0]));
    let head = at(marks);
    click(ui, &one(ui, marks));
    assert_eq!(rows_of("MRK-001").len(), 23);
    assert_eq!(at(marks), head, "opened, the header left the pointer");
    // its first item chosen, then the wheel, a screen down: the next group's header comes into
    // view and stays there, its first item 16 px clear of the list's bottom (one chosen nearer
    // the bottom moves the list until it is)
    click(ui, &one(ui, &rows_of("MRK-001")[0]));
    for _ in 0..21 {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0),
            delta_x: 0.0,
            delta_y: -40.0,
        });
    }
    let y = at(multi).expect("the wheel brings the next group's header into view");
    // folded and opened again, the header stays under the pointer
    click(ui, &one(ui, multi));
    assert!(rows_of("MRK-002").is_empty(), "the group is folded");
    assert_eq!(at(multi), Some(y), "folded, the header left the pointer");
    click(ui, &one(ui, multi));
    let rows = rows_of("MRK-002");
    assert_eq!(rows.len(), 9);
    assert_eq!(at(multi), Some(y), "opened, the header left the pointer");
    // the group's first item chosen, then its own group folded: the header stays too
    click(ui, &one(ui, &rows[0]));
    assert_eq!(selected_queue_row(ui), rows[0]);
    assert_eq!(at(multi), Some(y));
    click(ui, &one(ui, multi));
    assert_eq!(
        at(multi),
        Some(y),
        "folding the item's group left the pointer"
    );
    // the next item chosen, the queue shows it whole
    special(ui, Key::DownArrow);
    assert_eq!(selected_queue_row(ui), rows[1]);
    let r = one(ui, &rows[1]);
    let (top, bottom) = (
        r.absolute_position().y,
        r.absolute_position().y + r.size().height,
    );
    assert!(
        top >= p.y && bottom <= p.y + s.height,
        "the next item is shown: {top}..{bottom} in {}..{}",
        p.y,
        p.y + s.height
    );
    // its group folded again, then drawn anew (Review left and shown again): the queue shows
    // the item's folded group, not the lane's top
    click(ui, &one(ui, multi));
    click(ui, &tab(ui, "Results"));
    h.shell.navigate(Page::Review);
    assert!(
        at(multi).is_some(),
        "the folded group of the item on show is out of view"
    );
}

/// Review's queue: the list that holds the rows of the lane on show.
fn queue_list(ui: &AppWindow) -> ElementHandle {
    settle();
    ElementQuery::from_root(ui)
        .match_descendants()
        .match_id("QueuePane::lv")
        .find_first()
        .expect("the review queue")
}

/// The labels of the queue's rows in the order of the lane, a group header's ("MRK-001
/// Low-confidence mark, 23 items") or an item's; with `items_only`, the items' alone.
fn queue_labels(ui: &AppWindow, items_only: bool) -> Vec<String> {
    ui.global::<ReviewVM>()
        .get_queue()
        .iter()
        .filter(|e| !(items_only && e.header))
        .map(|e| {
            if e.header {
                let items = if e.count == 1 { "item" } else { "items" };
                format!("{} {}, {} {items}", e.code, e.title, e.count)
            } else {
                e.a11y.to_string()
            }
        })
        .collect()
}

/// The label of the item on show in Review's queue, drawn or scrolled away ("" for none).
fn queue_on_show(ui: &AppWindow) -> String {
    ui.global::<ReviewVM>()
        .get_queue()
        .iter()
        .find(|e| !e.header && e.selected)
        .map(|e| e.a11y.to_string())
        .unwrap_or_default()
}

/// The top and end of the queue row labelled `label` as drawn, if it is.
fn queue_row_drawn(ui: &AppWindow, label: &str) -> Option<(f32, f32)> {
    by_label(ui, label).first().map(|e| {
        let y = e.absolute_position().y;
        (y, y + e.size().height)
    })
}

/// Review's queue brought an item its keys chose into view two rows below the list's top, or
/// off by as much as the list's estimate: the list draws its 32 px group headers and 62 px rows
/// from their average height, not where the lane puts them. And its last row ended at the list's
/// bottom. It scrolls the least: at 1280 × 800 and 1440 × 900, in a lane of four groups, ↓ from
/// the first item to the last leaves an item that lies whole in the list, 16 px clear of its
/// bottom, where it is, and ends any other 16 px above the list's bottom (the last one too, the
/// list at its end); ↑ back to the first brings an item above the list's top to its top. With the
/// list at its top, a click on the first item not 16 px clear of the list's bottom ends that item
/// 16 px above it.
#[test]
fn req_a11_the_queue_scrolls_the_least_to_show_the_item_chosen() {
    let h = harness();
    let ui = &h.ui;
    h.shell.select_exam(&ExamId(MATH101.into()));
    let mut wrong = Vec::new();
    // the list's top and bottom
    let list = || {
        let l = queue_list(ui);
        (
            l.absolute_position().y,
            l.absolute_position().y + l.size().height,
        )
    };
    // whole in the list, 16 px clear of its bottom
    let whole = |r: Option<(f32, f32)>| {
        let (top, bottom) = list();
        r.is_some_and(|(y0, y1)| y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5)
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Review);
        let items = queue_labels(ui, true);
        assert!(
            queue_labels(ui, false).len() - items.len() >= 3,
            "{size}: the lane has several groups"
        );
        // the list at its top, the first item clicked
        for _ in 0..80 {
            support::a11::wheel(ui, &queue_list(ui), 40.0);
        }
        click(ui, &one(ui, &items[0]));
        assert_eq!(queue_on_show(ui), items[0], "{size}: the item clicked");
        let mut scrolled = 0;
        for item in &items[1..] {
            let before = queue_row_drawn(ui, item);
            special(ui, Key::DownArrow);
            assert_eq!(queue_on_show(ui), *item, "{size}: ↓");
            let (top, bottom) = list();
            let after = queue_row_drawn(ui, item);
            let least = match (before, after) {
                (Some((b, _)), Some((a, _))) if whole(before) => (a - b).abs() <= 0.5,
                (_, Some((_, y1))) => {
                    scrolled += 1;
                    (y1 - (bottom - 16.0)).abs() <= 0.5
                }
                _ => false,
            };
            if !least {
                wrong.push(format!(
                    "{size}, ↓ to {item:?}: at {after:?}, before the key at {before:?}, the list \
                     {top}..{bottom}"
                ));
            }
        }
        assert!(scrolled > 0, "{size}: ↓ scrolled the list");
        let mut scrolled = 0;
        for item in items[..items.len() - 1].iter().rev() {
            let before = queue_row_drawn(ui, item);
            special(ui, Key::UpArrow);
            assert_eq!(queue_on_show(ui), *item, "{size}: ↑");
            let (top, bottom) = list();
            let after = queue_row_drawn(ui, item);
            let least = match (before, after) {
                (Some((b, _)), Some((a, _))) if whole(before) => (a - b).abs() <= 0.5,
                (_, Some((y0, _))) => {
                    scrolled += 1;
                    (y0 - top).abs() <= 0.5
                }
                _ => false,
            };
            if !least {
                wrong.push(format!(
                    "{size}, ↑ to {item:?}: at {after:?}, before the key at {before:?}, the list \
                     {top}..{bottom}"
                ));
            }
        }
        assert!(scrolled > 0, "{size}: ↑ scrolled the list");
        // the list wheeled to its top: a click on the first item not 16 px clear of its bottom
        for _ in 0..80 {
            support::a11::wheel(ui, &queue_list(ui), 40.0);
        }
        let (_, bottom) = list();
        let cut = items
            .iter()
            .find(|l| queue_row_drawn(ui, l).is_some_and(|(_, y1)| y1 > bottom - 16.0 + 0.5))
            .expect("an item not 16 px clear of the list's bottom")
            .clone();
        let (y0, y1) = queue_row_drawn(ui, &cut).expect("the item drawn");
        let x = {
            let l = queue_list(ui);
            l.absolute_position().x + l.size().width / 3.0
        };
        click_at(ui, x, (y0 + y1.min(bottom)) / 2.0);
        assert_eq!(queue_on_show(ui), cut, "{size}: the item clicked");
        let (_, bottom) = list();
        match queue_row_drawn(ui, &cut) {
            Some((_, y1)) if (y1 - (bottom - 16.0)).abs() <= 0.5 => {}
            other => wrong.push(format!(
                "{size}, a click on {cut:?}, not 16 px clear of the list's bottom: at {other:?}, \
                 the list's bottom {bottom}"
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review's queue brought the item on show back each time the list's estimated height changed,
/// unless the wheel over the rows or a drag had moved the list: the wheel over the scroll bar's
/// lane and the scroll bar's arrows move it without telling the queue, and the rows they bring in
/// change that height. At 1280 × 800 and 1440 × 900, in a lane of four groups: with the first
/// item on show the wheel over the scroll bar's lane takes the list to its end (the last row
/// whole, 16 px above the list's bottom), as does the scroll bar's down arrow with the second
/// item on show; with the last item on show the wheel over the lane takes it to its top, as does
/// the up arrow with the item before it on show. ↓ or ↑ then shows the item chosen, 16 px clear
/// of the list's bottom.
#[test]
fn req_a11_the_queue_stays_where_its_scroll_bar_leaves_it() {
    let h = harness();
    let ui = &h.ui;
    h.shell.select_exam(&ExamId(MATH101.into()));
    let wrong = RefCell::new(Vec::new());
    // the list's right edge, top and bottom
    let list = || {
        let l = queue_list(ui);
        let (p, s) = (l.absolute_position(), l.size());
        (p.x + s.width, p.y, p.y + s.height)
    };
    // `item` is the item on show
    let on_show = |size: &str, what: &str, item: &str| {
        let selected = queue_on_show(ui);
        if selected != item {
            wrong.borrow_mut().push(format!(
                "{size}, {what}: {selected:?} on show, not {item:?}"
            ));
        }
    };
    // `item` is on show and lies whole inside the list, 16 px clear of its bottom
    let shown = |size: &str, what: &str, item: &str| {
        on_show(size, what, item);
        let (_, top, bottom) = list();
        match queue_row_drawn(ui, item) {
            Some((y0, y1)) if y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: {item:?} at {other:?}, not whole inside the list's \
                 {top}..{bottom} and 16 px above its bottom"
            )),
        }
    };
    // `item` is still on show, and the list is at its end: its last row whole, its end 16 px
    // above the list's bottom (the end space under it)
    let at_end = |size: &str, what: &str, item: &str| {
        on_show(size, what, item);
        let (_, top, bottom) = list();
        let last = queue_labels(ui, false).pop().expect("a row");
        match queue_row_drawn(ui, &last) {
            Some((y0, y1)) if y0 >= top - 0.5 && (y1 - (bottom - 16.0)).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the last row at {other:?}, not at the list's end ({top}..{bottom})"
            )),
        }
    };
    // `item` is still on show, and the list is at its top: the first group's header there
    let at_top = |size: &str, what: &str, item: &str| {
        on_show(size, what, item);
        let (_, top, _) = list();
        let first = queue_labels(ui, false).remove(0);
        match queue_row_drawn(ui, &first) {
            Some((y0, _)) if (y0 - top).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the first row at {other:?}, not at the list's top {top}"
            )),
        }
    };
    // the scroll bar's lane, the list's last 14 px: a wheel turn over its middle, a click on its
    // arrows at its ends
    let lane = || {
        let (right, top, bottom) = list();
        (right - 7.0, top, bottom)
    };
    let wheel_lane = |dy: f32| {
        let (x, top, bottom) = lane();
        support::a11::wheel_at(ui, x, (top + bottom) / 2.0, dy);
    };
    let up_arrow = || {
        let (x, top, _) = lane();
        click_at(ui, x, top + 7.0);
    };
    let down_arrow = || {
        let (x, _, bottom) = lane();
        click_at(ui, x, bottom - 7.0);
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Review);
        let items = queue_labels(ui, true);
        let n = items.len();
        assert!(
            queue_labels(ui, false).len() - n >= 3,
            "{size}: the lane has several groups"
        );
        // the list at its top, the first item clicked
        for _ in 0..80 {
            support::a11::wheel(ui, &queue_list(ui), 40.0);
        }
        click(ui, &one(ui, &items[0]));
        shown(&size, "the first item clicked", &items[0]);
        // the wheel over the scroll bar's lane to the end, then ↓
        for _ in 0..80 {
            wheel_lane(-40.0);
        }
        at_end(
            &size,
            "the first item on show, the wheel over the scroll bar",
            &items[0],
        );
        special(ui, Key::DownArrow);
        shown(&size, "then ↓", &items[1]);
        // the scroll bar's down arrow to the end (10 px a click)
        for _ in 0..300 {
            down_arrow();
        }
        at_end(
            &size,
            "the second item on show, the scroll bar's down arrow",
            &items[1],
        );
        // the last item on show, the wheel over the scroll bar's lane to the top, then ↑
        for _ in 2..n {
            special(ui, Key::DownArrow);
        }
        shown(&size, "↓ to the last item", &items[n - 1]);
        for _ in 0..80 {
            wheel_lane(40.0);
        }
        at_top(
            &size,
            "the last item on show, the wheel over the scroll bar",
            &items[n - 1],
        );
        special(ui, Key::UpArrow);
        shown(&size, "then ↑", &items[n - 2]);
        // the scroll bar's up arrow to the top
        for _ in 0..300 {
            up_arrow();
        }
        at_top(
            &size,
            "the item before the last on show, the scroll bar's up arrow",
            &items[n - 2],
        );
    }
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn req_a11_groups_folded_in_one_exam_are_open_in_the_next() {
    // The groups a reviewer folded stayed folded in every exam opened after: another exam's
    // lane showed the header of a code whose items it hid.
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    let folded = || {
        ui.global::<ReviewVM>()
            .get_queue()
            .iter()
            .find(|e| e.header && e.code == "REG-003")
            .map(|e| !e.expanded)
    };
    let reg = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "REG-003")
        .map(|g| g.items[0].id);
    h.shell.select_item(reg);
    click(ui, &one(ui, "REG-003 High residual (fold, curl), 1 item"));
    assert_eq!(folded(), Some(true));
    // MATH 101 has REG-003 items too
    h.shell.select_exam(&ExamId(MATH101.into()));
    h.shell.navigate(Page::Review);
    assert_eq!(folded(), Some(false), "the last exam's fold stayed");
}

#[test]
fn req_a11_a_warning_goes_once_it_is_answered() {
    // A warning stayed on the status line after the reviewer did what it asked: "Choose what is
    // marked first" still showed beside the answer chosen, and beside the next item. Only the
    // warning goes: what the status line says after it stays.
    use shell_slint::ui::Tone;
    let h = harness();
    let ui = &h.ui;
    let app = ui.global::<App>();
    click(ui, &tab(ui, "Review, 30 open"));
    let blind = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id);
    h.shell.select_item(blind);
    let ask = "Choose what is marked first (blind verify shows no suggestion)";
    // Enter with nothing chosen: a blind item asks for what is marked
    special(ui, Key::Return);
    assert_eq!(app.get_message(), ask);
    assert_eq!(app.get_message_tone(), Tone::Warning);
    key(ui, "b");
    assert_eq!(h.shell.pending(), Some(Decision::Option(1)));
    assert_eq!(app.get_message(), "", "the answer is chosen");
    // asked again, then another item opened: the warning was the last item's
    key(ui, "b");
    special(ui, Key::Return);
    assert_eq!(app.get_message(), ask);
    special(ui, Key::UpArrow);
    assert_ne!(h.shell.current_item(), blind);
    assert_eq!(app.get_message(), "", "another item is open");
    // asked again, then deferred: the status line says it was
    special(ui, Key::DownArrow);
    assert_eq!(h.shell.current_item(), blind);
    special(ui, Key::Return);
    assert_eq!(app.get_message(), ask);
    chord(ui, Key::Control, "d");
    assert!(
        app.get_message().starts_with("Deferred "),
        "{}",
        app.get_message()
    );
    // a number with no digits asks for digits; the number used, the warning goes
    click(ui, &one(ui, "Identity, 5"));
    one(ui, "Student number").set_accessible_value("abc");
    one(ui, "Use number").invoke_accessible_default_action();
    assert_eq!(
        app.get_message(),
        "Type the student number as digits (the number written on the sheet)"
    );
    one(ui, "Student number").set_accessible_value("2021001234");
    one(ui, "Use number").invoke_accessible_default_action();
    assert_eq!(app.get_message(), "", "the number is used");
}

#[test]
fn req_a11_a_student_number_typed_in_arabic_digits_is_used_whole() {
    // A typed student number kept its ASCII digits only. Typed on an Arabic keyboard (٠–٩) or
    // in Persian digits (۰–۹), it was refused for having no digits, in the number field and in
    // the roster search; one such digit among ASCII ones was dropped, and so was a letter O
    // typed for a zero, so the number was used a digit short. Every digit counts, in any of
    // these scripts, and a number with anything else in it is asked for again.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Identity, 5"));
    let item = h.shell.current_item();
    let rv = ui.global::<ReviewVM>();
    let app = ui.global::<App>();
    let ask = "Type the student number as digits (the number written on the sheet)";
    // typed into the number field or the roster search, then Enter
    let enter = |search: bool, text: &str| {
        // the item afresh: no number used yet
        h.shell.select_item(item);
        let field = if search {
            by_label(ui, "Roster search")
                .into_iter()
                .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
                .expect("the roster search")
        } else {
            one(ui, "Student number")
        };
        field.set_accessible_value("");
        click(ui, &field);
        type_text(ui, text);
        special(ui, Key::Return);
    };
    // the invented number 9260041262, in each script
    for search in [false, true] {
        let place = if search {
            "the roster search"
        } else {
            "the number field"
        };
        for (how, text) in [
            ("in Arabic digits", "٩٢٦٠٠٤١٢٦٢"),
            ("in Persian digits", "۹۲۶۰۰۴۱۲۶۲"),
            ("with one Arabic zero", "926٠041262"),
        ] {
            enter(search, text);
            assert!(
                rv.get_typed_student() == "9260041262",
                "a number typed {how} into {place} is not used whole"
            );
            assert_ne!(app.get_message(), ask, "typed {how} into {place}");
        }
    }
    // a letter O for a zero is no digit: nothing is used, and the number is asked for again
    enter(false, "92600412O2");
    assert!(
        rv.get_typed_student().is_empty(),
        "a number with a letter in it is used"
    );
    assert_eq!(app.get_message(), ask);
}

#[test]
fn req_a11_a_cleared_lane_offers_the_lanes_with_open_items() {
    // A lane with nothing left showed three empty panes, and only its words said where the
    // items were ("choose the lane above"). Its canvas offers each lane with open items, by
    // its count; the decision pane stays empty.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Capture, 2"));
    special(ui, Key::Return);
    special(ui, Key::Return);
    one(ui, "Capture, 0");
    let offered: Vec<(Lane, String)> = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Capture)
        .lanes
        .iter()
        .filter(|l| l.lane != Lane::Capture && l.open > 0)
        .map(|l| (l.lane, format!("{} · {}", l.lane.label(), l.open)))
        .collect();
    assert!(offered.len() > 1, "{offered:?}");
    for (_, label) in &offered {
        assert_eq!(
            one(ui, label).accessible_role(),
            Some(AccessibleRole::Button),
            "{label}"
        );
    }
    assert_eq!(
        ui.global::<ReviewVM>().get_empty_text(),
        "No open items in the Capture lane"
    );
    assert!(by_label(ui, "Nothing to decide").is_empty());
    let pointed: Vec<String> = all_texts(ui)
        .into_iter()
        .filter(|t| t.contains("choose the lane above"))
        .collect();
    assert!(pointed.is_empty(), "{pointed:?}");
    // a click opens that lane on its first item
    let (lane, label) = &offered[1];
    click(ui, &one(ui, label));
    assert_eq!(h.shell.lane(), *lane);
    assert!(h.shell.current_item().is_some());
    assert!(by_label(ui, label).is_empty());
}

#[test]
fn req_a11_without_an_original_scan_f2_offers_nothing() {
    // A real exam keeps no original beside an item's crop (the crop is the scan itself), yet
    // the Original chip, F2 and REG-003's help offered one, and F2 then took the overlays away
    // from every item after it. On a blind item the Overlay chip and Space toggled overlays the
    // item never shows.
    let (ui, b, shell) = hooked(Hooked {
        no_originals: true,
        ..Hooked::default()
    });
    shell.navigate(Page::Review);
    let rv = ui.global::<ReviewVM>();
    let first_of = |code: &str| {
        b.borrow()
            .review_queue(&cs211(), Lane::Marks)
            .groups
            .iter()
            .find(|g| g.code == code)
            .map(|g| g.items[0].id)
    };
    shell.select_item(first_of("REG-003"));
    for chip in ["Registered, F2", "Original, F2"] {
        assert!(by_label(&ui, chip).is_empty(), "{chip} is offered");
    }
    special(&ui, Key::F2);
    assert!(rv.get_registered(), "F2 took the overlays away");
    one(&ui, "Overlay, Space");
    let settings = shell_slint::platform::shortcut(
        shell_slint::platform::Platform::current(),
        &[shell_slint::platform::Modifier::Ctrl],
        shell_slint::platform::ShortcutKey::Comma,
    );
    assert_eq!(
        rv.get_help_text().as_str(),
        format!(
            "REG-003 High residual (fold, curl): the row may be displaced. Check the overlays \
             sit on the printed bubbles before deciding. Every key is listed in Settings \
             ({settings})."
        )
    );
    // a blind item shows no overlays: no Overlay chip, and Space changes nothing
    shell.select_item(first_of("VERIFY"));
    assert!(by_label(&ui, "Overlay, Space").is_empty());
    key(&ui, " ");
    assert!(
        rv.get_overlay(),
        "Space toggled the overlays of a blind item"
    );
    // the Settings keymap names F2 only where it switches to an original (the demo's)
    shell.navigate(Page::Settings);
    one(&ui, "Overlay");
    let f2: Vec<String> = all_texts(&ui)
        .into_iter()
        .filter(|t| t.contains("F2") || t.contains("Original"))
        .collect();
    assert!(f2.is_empty(), "{f2:?}");
}

#[test]
fn req_a11_space_on_a_notice_leaves_the_overlays_of_the_items_after_it() {
    // A notice shows its page with no overlays, and offers no Overlay chip, yet Space on it
    // still turned the overlays off: unseen there, they were gone from every mark item after it.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Capture, 2"));
    let rv = ui.global::<ReviewVM>();
    assert_eq!(rv.get_kind(), 3, "a notice is open");
    assert!(rv.get_has_scan(), "the notice shows its page");
    assert!(by_label(ui, "Overlay, Space").is_empty());
    key(ui, " ");
    click(ui, &one(ui, "Marks, 21"));
    assert!(
        rv.get_overlay(),
        "Space on a notice turned the overlays off"
    );
    assert!(rv.get_registered());
}

#[test]
fn req_a11_the_contact_sheet_counts_the_whole_group() {
    // The contact sheet shows at most six crops, and its title counted those: a group of eight
    // read "Contact sheet · 6" beside "Apply to group · 8", which confirms all eight. Its caption
    // listed the fields the items are grouped by ("code, question, suggestion, fill bucket").
    let (ui, _b, shell) = hooked(Hooked {
        group_of: 8,
        ..Hooked::default()
    });
    shell.navigate(Page::Review);
    settle();
    let rv = ui.global::<ReviewVM>();
    assert_eq!(rv.get_kind(), 0, "a mark item is open");
    assert_eq!(rv.get_contact().row_count(), 6, "six crops are shown");
    one(&ui, "Apply to group · 8");
    let texts = all_texts(&ui);
    let mut sheet: Vec<&String> = texts
        .iter()
        .filter(|t| t.contains("Contact sheet"))
        .collect();
    sheet.sort();
    sheet.dedup();
    assert_eq!(sheet, ["Contact sheet · 8"], "the title counts the group");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("8 open items") && t.contains("first 6")),
        "the caption says how many are shown: {:?}",
        rv.get_contact_caption()
    );
    let key: Vec<&String> = texts.iter().filter(|t| t.contains("fill bucket")).collect();
    assert!(key.is_empty(), "{key:?}");
}

/// The first identity item of the demo exam.
fn first_identity(b: &Rc<RefCell<Hooked>>) -> Option<shell_slint::backend::ItemId> {
    b.borrow()
        .review_queue(&cs211(), Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .map(|i| i.id)
        .next()
}

#[test]
fn req_a11_arabic_names_show_whole_on_a_line_of_their_own() {
    // A candidate's Arabic name shared the first line of its row, at most 96 px of it, and was
    // elided there. Slint keeps the start of a right-to-left line, so the end went, the family
    // name with it: two names that begin alike, as chains of given names do, both showed
    // "طالب تجريبي ثان" and the ellipsis. The Arabic name has a line of its own under the Latin
    // one and shows whole, in both windows, and every text of the row, the posterior too,
    // stays inside the row.
    let (ui, b, shell) = hooked(Hooked {
        names: vec![
            ("Test Student Second Northern", "طالب تجريبي ثان الشمالي"),
            ("Test Student Second Southern", "طالب تجريبي ثان الجنوبي"),
        ],
        ..Hooked::default()
    });
    shell.set_lane(Lane::Identity);
    shell.navigate(Page::Review);
    shell.select_item(first_identity(&b));
    // the Arabic names' widths in IBM Plex Sans Arabic at 13 px, measured in the app's fonts
    let needs = [("Northern", 122.0_f32), ("Southern", 119.0)];
    for (width, height) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        let rows = with_prefix(&ui, "Candidate ");
        let arabic: Vec<ElementHandle> =
            ElementHandle::find_by_element_id(&ui, "CandidateRow::name-ar").collect();
        for (latin, need) in needs {
            let (label, row) = rows
                .iter()
                .find(|(l, _)| l.contains(latin))
                .expect("the candidate's row");
            let (p, s) = (row.absolute_position(), row.size());
            let inside = |t: &ElementHandle| {
                let (q, z) = (t.absolute_position(), t.size());
                q.x >= p.x - 0.5
                    && q.y >= p.y - 0.5
                    && q.x + z.width <= p.x + s.width + 0.5
                    && q.y + z.height <= p.y + s.height + 0.5
            };
            let name = arabic
                .iter()
                .find(|t| inside(t))
                .unwrap_or_else(|| panic!("{width}x{height}, {label}: no Arabic name"));
            assert!(
                name.size().width >= need,
                "{width}x{height}, {label}: the Arabic name has {:.1} px of the {need} it needs",
                name.size().width
            );
            let texts = row.query_descendants().match_inherits("Text").find_all();
            let top = texts
                .iter()
                .map(|t| t.absolute_position().y)
                .fold(f32::MAX, f32::min);
            assert!(
                name.absolute_position().y >= top + 8.0,
                "{width}x{height}, {label}: the Arabic name shares the first line"
            );
            for t in texts {
                assert!(
                    inside(&t),
                    "{width}x{height}, {label}: a text at ({:.0}, {:.0}) {:.0}x{:.0} leaves the \
                     row at ({:.0}, {:.0}) {:.0}x{:.0}",
                    t.absolute_position().x,
                    t.absolute_position().y,
                    t.size().width,
                    t.size().height,
                    p.x,
                    p.y,
                    s.width,
                    s.height
                );
            }
        }
    }
}

#[test]
fn req_a11_a_name_with_arabic_letters_is_drawn_in_the_arabic_face() {
    // A name that mixes Latin and Arabic letters stays on a candidate row's first line, the
    // Latin name's, which was set in the Latin face: its Arabic letters were drawn in whichever
    // face the system had. The line is set in the Arabic face, which has Latin letters too,
    // when the name has an Arabic letter, as the suggestion's line is; a Latin name keeps the
    // Latin face.
    let (mixed, latin) = ("Test طالب", "Test Student Second Northern");
    let (ui, b, shell) = hooked(Hooked {
        names: vec![(mixed, ""), (latin, "")],
        ..Hooked::default()
    });
    shell.set_lane(Lane::Identity);
    shell.navigate(Page::Review);
    shell.select_item(first_identity(&b));
    let rows = with_prefix(&ui, "Candidate ");
    let line = |name: &str| {
        let (label, row) = rows
            .iter()
            .find(|(l, _)| l.contains(name))
            .expect("the candidate's row");
        let text = row
            .query_descendants()
            .match_id("CandidateRow::name")
            .find_all();
        assert_eq!(text.len(), 1, "{label}: the name's line");
        text[0].size().height
    };
    // the name's line is 21 px tall at 14 px in IBM Plex Sans Arabic, 18.2 px in IBM Plex Sans
    let (arabic_face, latin_face) = (line(mixed), line(latin));
    assert!(
        arabic_face >= 20.9,
        "the mixed name's line is {arabic_face} px tall"
    );
    assert!(
        latin_face < 20.0,
        "the Latin name's line is {latin_face} px tall"
    );
}

#[test]
fn req_a11_candidates_are_named_by_whichever_name_the_roster_gives() {
    // A roster may give a student one name only. Its Arabic names alone, headed الاسم, arrive
    // as the name: drawn in the Latin face on the first line, unelided, they pushed the
    // posterior out, and the Arabic line stayed empty. With only an Arabic-name column, the
    // name was empty: the row read "Candidate 1, , 0.91" to a screen reader and the suggestion
    // "Candidate 1 ·  · 0.91". Each candidate is named by whichever name it has, an Arabic
    // name on the Arabic line, and the suggestion keeps the name a run of its own, so an
    // Arabic name leaves the line's order as it is.
    let (ui, b, shell) = hooked(Hooked {
        names: vec![
            ("", "طالب تجريبي"),
            ("طالب تجريبي ثان الشمالي", ""),
            ("", ""),
        ],
        ..Hooked::default()
    });
    shell.set_lane(Lane::Identity);
    shell.navigate(Page::Review);
    let item = first_identity(&b);
    shell.select_item(item);
    let rv = ui.global::<ReviewVM>();
    let second = rv.get_candidates().row_data(1).expect("a second candidate");
    assert_eq!(
        (second.name.as_str(), second.name_ar.as_str()),
        ("", "طالب تجريبي ثان الشمالي"),
        "an Arabic name given as the name is the Arabic name"
    );
    assert_eq!(
        rv.get_suggestion_detail().as_str(),
        "Candidate 1 · 0.91 · \u{2068}طالب تجريبي\u{2069}"
    );
    one(&ui, "Candidate 1, طالب تجريبي, 0.91, suggested");
    one(&ui, "Candidate 2, طالب تجريبي ثان الشمالي, 0.05");
    one(&ui, "Candidate 3, 0.02");
    // a roster without names: the suggestion and the row say the candidate and its posterior
    b.borrow_mut().names = vec![("", "")];
    shell.select_item(item);
    assert_eq!(rv.get_suggestion_detail().as_str(), "Candidate 1 · 0.91");
    one(&ui, "Candidate 1, 0.91, suggested");
}

#[test]
fn req_a11_the_review_legend_says_each_key_with_its_action() {
    // A keycap is hidden from assistive technology: on a control, the control says the key
    // ("Overlay, Space"). Nothing said the keys of Review's keyboard legend, so a screen reader
    // read its actions without their keys. Each line of the legend is one text that says its
    // keys and its action ("Space, Overlay"), and the action is not read again on its own.
    let h = harness();
    let ui = &h.ui;
    // tall enough for the legend
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    click(ui, &tab(ui, "Review, 30 open"));
    let undo = shell_slint::platform::shortcut(
        shell_slint::platform::Platform::current(),
        &[shell_slint::platform::Modifier::Ctrl],
        shell_slint::platform::ShortcutKey::Char('Z'),
    );
    for (keys, action) in [
        ("↓ ↑", "Next / previous"),
        ("F1", "Code help"),
        ("Space", "Overlay"),
        ("F2", "Original"),
        ("/", "Roster search"),
        (undo.as_str(), "Undo"),
    ] {
        let line = one(ui, &format!("{keys}, {action}"));
        assert_eq!(
            line.accessible_role(),
            Some(AccessibleRole::Text),
            "{keys}, {action}"
        );
        let again: Vec<ElementHandle> = by_label(ui, action)
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::Text))
            .collect();
        assert!(again.is_empty(), "{action:?} is read again on its own");
    }
}

#[test]
fn req_a11_the_legend_offers_space_only_where_it_shows_overlays() {
    // Space toggles the overlays of the item on show. A blind item and a notice show none, and
    // there Space does nothing, yet the keyboard legend offered "Space · Overlay" on them too.
    // It offers Space only where the item shows overlays, on the legend's last line.
    let h = harness();
    let ui = &h.ui;
    // tall enough for the legend
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    click(ui, &tab(ui, "Review, 30 open"));
    let rv = ui.global::<ReviewVM>();
    let at = |label: &str| one(ui, label).absolute_position();
    // a mark item: Space and F2 share the last line, under the arrows' and Roster search's
    assert_eq!(rv.get_kind(), 0, "a mark item is open");
    let (arrows, space, f2, search) = (
        at("↓ ↑, Next / previous"),
        at("Space, Overlay"),
        at("F2, Original"),
        at("/, Roster search"),
    );
    assert!(arrows.y < search.y && search.y < space.y && (space.y - f2.y).abs() < 0.5);
    // a blind item keeps its original: F2 opens the line where Space stood
    let blind = h
        .demo
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id);
    h.shell.select_item(blind);
    assert_eq!(rv.get_kind(), 1, "a blind item is open");
    assert!(
        by_label(ui, "Space, Overlay").is_empty(),
        "Space is offered on a blind item"
    );
    assert!(rv.get_has_original());
    let (arrows, f2, search) = (
        at("↓ ↑, Next / previous"),
        at("F2, Original"),
        at("/, Roster search"),
    );
    assert!(
        (f2.x - arrows.x).abs() < 0.5 && arrows.y < search.y && search.y < f2.y,
        "F2's line at ({}, {}), the arrows' at ({}, {}), Roster search's at ({}, {})",
        f2.x,
        f2.y,
        arrows.x,
        arrows.y,
        search.x,
        search.y
    );
    // a notice
    click(ui, &one(ui, "Capture, 2"));
    assert_eq!(rv.get_kind(), 3, "a notice is open");
    assert!(
        by_label(ui, "Space, Overlay").is_empty(),
        "Space is offered on a notice"
    );
    // an identity item shows its overlays; its decision pane is longer, and a window tall enough
    // shows its legend
    ui.window()
        .set_size(slint::LogicalSize::new(1440.0, 2000.0));
    click(ui, &one(ui, "Identity, 5"));
    assert_eq!(rv.get_kind(), 2, "an identity item is open");
    one(ui, "Space, Overlay");
}

/// How many entries each line of Review's keyboard legend holds, top to bottom: its entries,
/// found by their labels in the decision pane, counted by their rounded top edges.
fn legend_lines(ui: &AppWindow) -> Vec<usize> {
    let left = one(ui, NOTE).absolute_position().x;
    let undo = shell_slint::platform::shortcut(
        shell_slint::platform::Platform::current(),
        &[shell_slint::platform::Modifier::Ctrl],
        shell_slint::platform::ShortcutKey::Char('Z'),
    );
    let mut lines: BTreeMap<i64, usize> = BTreeMap::new();
    for label in [
        "↓ ↑, Next / previous".to_string(),
        "F1, Code help".to_string(),
        "/, Roster search".to_string(),
        format!("{undo}, Undo"),
        "Space, Overlay".to_string(),
        "F2, Original".to_string(),
    ] {
        for e in by_label(ui, &label) {
            let p = e.absolute_position();
            if p.x >= left - 0.5 {
                *lines.entry(p.y.round() as i64).or_default() += 1;
            }
        }
    }
    lines.into_values().collect()
}

#[test]
fn req_a11_a_key_an_item_lacks_leaves_no_hole_in_the_legend() {
    // A real exam keeps no original beside an item's crop, so the legend offers no F2, and Space
    // stood alone on the line it shares with F2, between two lines of two: a hole in the middle
    // of the legend. That line comes last, so a key an item lacks leaves a cell empty at the
    // legend's end.
    let (ui, b, shell) = hooked(Hooked {
        no_originals: true,
        ..Hooked::default()
    });
    let ui = &ui;
    // tall enough for the legend
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    shell.navigate(Page::Review);
    let rv = ui.global::<ReviewVM>();
    // a mark item with no original: Space, and no F2
    assert!(rv.get_has_overlays() && !rv.get_has_original());
    assert_eq!(legend_lines(ui), [2, 2, 1], "a mark item with no original");
    // the demo's items keep their original: a mark item offers both keys
    b.borrow_mut().no_originals = false;
    shell.select_item(shell.current_item());
    assert!(rv.get_has_overlays() && rv.get_has_original());
    assert_eq!(legend_lines(ui), [2, 2, 2], "a mark item");
    // a blind item keeps its original and shows no overlays: F2, and no Space
    let blind = b
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id);
    shell.select_item(blind);
    assert!(!rv.get_has_overlays() && rv.get_has_original());
    assert_eq!(legend_lines(ui), [2, 2, 1], "a blind item");
}

#[test]
fn req_a11_the_legend_offers_ctrl_f_while_single_keys_are_off() {
    // With single-key shortcuts switched off in Settings, "/" does nothing on Review, yet the
    // keyboard legend still offered it for the roster search, and Ctrl+F, which still gives the
    // search the keyboard, was offered nowhere on the screen. With the switch off the legend
    // offers Ctrl+F, as the system writes it; switched on again, "/".
    let h = harness();
    let ui = &h.ui;
    // tall enough for the legend
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    let ctrl_f = shell_slint::platform::shortcut(
        shell_slint::platform::Platform::current(),
        &[shell_slint::platform::Modifier::Ctrl],
        shell_slint::platform::ShortcutKey::Char('F'),
    );
    let by_ctrl_f = format!("{ctrl_f}, Roster search");
    let switch = || {
        click(ui, &tab(ui, "Settings"));
        click(ui, &one(ui, "Single-key shortcuts"));
        click(ui, &tab(ui, "Review, 30 open"));
    };
    switch();
    assert!(!ui.global::<App>().get_single_key(), "switched off");
    one(ui, &by_ctrl_f);
    assert!(
        by_label(ui, "/, Roster search").is_empty(),
        "\"/\" is offered with single-key shortcuts off"
    );
    // the key it offers asks for the roster search
    let rv = ui.global::<ReviewVM>();
    let asked = rv.get_search_request();
    chord(ui, Key::Control, "f");
    assert_eq!(rv.get_search_request(), asked + 1, "{ctrl_f} on the canvas");
    switch();
    assert!(ui.global::<App>().get_single_key(), "switched on");
    one(ui, "/, Roster search");
    assert!(by_label(ui, &by_ctrl_f).is_empty(), "{ctrl_f} is offered");
}

#[test]
fn req_a11_a_candidate_row_says_its_rank_once() {
    // A candidate row's label starts with its rank ("Candidate 1, …"), and its description gave
    // the rank again: a screen reader read "1" after the row. The description starts with the
    // student number, so it never gives the rank again.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Identity, 5"));
    let rows = with_prefix(ui, "Candidate ");
    assert!(!rows.is_empty(), "the identity item's candidates");
    for (label, row) in &rows {
        let said = row.accessible_description().unwrap_or_default();
        assert!(said.starts_with("Student number "), "{label}: {said:?}");
    }
}

#[test]
fn req_a11_a_candidate_row_says_its_student_number_and_channels() {
    // A screen reader heard a candidate row's name and posterior only: the lines under them
    // (the student number, the masked national ID, the section, campus and seat, and whether
    // each channel agrees) were hidden from it. An identity decision often turns on a swapped
    // digit or a channel that disagrees, so it could not be made by ear. The row's description
    // says what its lines show.
    use shell_slint::ui::Tone;
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Identity, 5"));
    let rows = with_prefix(ui, "Candidate 1");
    assert_eq!(rows.len(), 1, "the first candidate's row");
    let (label, row) = &rows[0];
    let said = row.accessible_description().unwrap_or_default();
    let first = ui
        .global::<ReviewVM>()
        .get_candidates()
        .row_data(0)
        .expect("a first candidate");
    for shown in [&first.student_id, &first.national_id, &first.meta] {
        assert!(!shown.is_empty(), "{label}: the demo's candidate shows it");
        assert!(
            said.contains(shown.as_str()),
            "{label}: {said:?} lacks {shown:?}"
        );
    }
    assert!(first.channels.row_count() > 1, "{label}: its channels");
    for ch in first.channels.iter() {
        let verdict = if ch.tone == Tone::Success {
            "agrees"
        } else {
            "disagrees"
        };
        let channel = format!("{} {verdict}", ch.label);
        assert!(
            said.contains(&channel),
            "{label}: {said:?} lacks {channel:?}"
        );
    }
}

#[test]
fn req_a11_a_long_name_leaves_the_suggestion_its_posterior() {
    // An identity suggestion's line named the candidate before its posterior, on one line cut at
    // its end: a long name took the posterior off it ("Candidate 1 · <name> ·…"). It was set in
    // the face of codes, which has no Arabic letters, so an Arabic name was drawn in whichever
    // face the system had. The line gives the posterior first and the name after it, in the
    // name's face.
    let long = "Test Student Example Northern Second Name Longer Than A Line";
    assert_eq!(long.chars().count(), 60);
    let (ui, b, shell) = hooked(Hooked {
        names: vec![(long, "")],
        ..Hooked::default()
    });
    shell.set_lane(Lane::Identity);
    shell.navigate(Page::Review);
    let item = first_identity(&b);
    shell.select_item(item);
    let rv = ui.global::<ReviewVM>();
    let suggestion = with_prefix(&ui, "Suggestion ");
    assert_eq!(suggestion.len(), 1, "one suggestion");
    let label = &suggestion[0].0;
    assert!(
        matches!(
            (label.find("0.91"), label.find(long)),
            (Some(posterior), Some(name)) if posterior < name
        ),
        "{label}"
    );
    assert!(
        !rv.get_suggestion_arabic(),
        "a Latin name in the Arabic face"
    );
    // a name in Arabic letters, in the Arabic face: its line is 18 px tall at 12 px, where the
    // face of codes' is 15.6 px
    b.borrow_mut().names = vec![("", "طالب تجريبي ثان الشمالي")];
    shell.select_item(item);
    settle();
    let line: Vec<ElementHandle> =
        ElementHandle::find_by_element_id(&ui, "DecisionPane::detail").collect();
    assert_eq!(line.len(), 1, "the suggestion's line");
    assert!(
        line[0].size().height >= 17.9,
        "the suggestion's line is {} px tall",
        line[0].size().height
    );
    assert!(rv.get_suggestion_arabic());
}

// ------------------------------------------------------------------------------------ exams

#[test]
fn req_a11_another_exam_opens_without_the_last_exams_drafts() {
    // The Blackboard column ID, typed paths, open bars and the status line stayed when another
    // exam was chosen: Write Blackboard CSV then wrote exam B's grades into exam A's column.
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let su = ui.global::<SetupVM>();
    let sc = ui.global::<ScanVM>();
    click(ui, &tab(ui, "Results"));
    click(ui, &one(ui, "Export…"));
    assert!(rs.get_export_open());
    // the column of a written upload (the demo's field is disabled: it writes no upload)
    rs.set_blackboard_column("835932".into());
    su.set_key_open(true);
    su.set_key_path("/exams/a/key-A.csv".into());
    su.set_ks_bar_open(true);
    su.set_ks_path("/exams/a/key-sheets".into());
    su.set_clo_path("/exams/a/clos.csv".into());
    sc.set_add_open(true);
    sc.set_add_path("/scans/a".into());
    // a cell of exam A's mapping that was refused
    su.set_error("Q01 × CLO2: a weight is a number from 0 to 1".into());
    // what exam A's bars said under their buttons
    let rm = ui.global::<shell_slint::ui::RemarkVM>();
    su.set_key_error("key-A.csv: line 3 names version C".into());
    su.set_ks_error("No key could be read from key-sheets".into());
    su.set_clo_error("clos.csv: Q31 is not a question of this exam".into());
    su.set_roster_error("roster-a.csv lists 0412 twice".into());
    sc.set_add_error("/scans/a holds no scans".into());
    rm.set_cmp_error("remark-a.xlsx is not a graded export".into());
    rs.set_action_result("The exports were not written".into());
    // exam A's last action on the status line
    ui.global::<App>()
        .set_message("Results released (key version 1) and exported".into());
    // the same exam chosen again keeps them
    click(ui, &tab(ui, "Exams"));
    let ex = ui.global::<ExamsVM>();
    let rows = ex.get_rows();
    let row = |i: usize| rows.row_data(i).expect("row");
    let current = row(ex.get_selected() as usize);
    let (x, y) = left_of(&one(ui, &current.label));
    click_at(ui, x, y);
    assert_eq!(rs.get_blackboard_column(), "835932");
    assert!(sc.get_add_open());
    // another exam
    let other = (0..rows.row_count())
        .map(row)
        .find(|r| r.id != current.id)
        .expect("a second exam");
    let (x, y) = left_of(&one(ui, &other.label));
    click_at(ui, x, y);
    assert_eq!(row(ex.get_selected() as usize).id, other.id);
    assert!(!rs.get_export_open());
    assert_eq!(rs.get_blackboard_column(), "");
    assert!(!rs.get_release_open());
    assert!(!su.get_key_open());
    assert_eq!(su.get_key_path(), "");
    assert!(!su.get_ks_bar_open());
    assert_eq!(su.get_ks_path(), "");
    assert_eq!(su.get_clo_path(), "");
    assert!(!sc.get_add_open());
    assert_eq!(sc.get_add_path(), "");
    assert_eq!(su.get_error(), "");
    for (bar, said) in [
        ("key", su.get_key_error()),
        ("key sheets", su.get_ks_error()),
        ("CLO file", su.get_clo_error()),
        ("roster", su.get_roster_error()),
        ("add scans", sc.get_add_error()),
        ("compare", rm.get_cmp_error()),
        ("exports", rs.get_action_result()),
    ] {
        assert_eq!(said, "", "the {bar} bar's line is exam A's");
    }
    assert_eq!(ui.global::<App>().get_message(), "");
}

#[test]
fn req_a11_queue_rows_outlive_a_refresh() {
    // A refresh replaced the queue's model, so Slint rebuilt every row: hover, a press in
    // progress and the elements themselves were gone after each click.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let queue = ui.global::<ReviewVM>().get_queue();
    let rows: Vec<String> = (0..queue.row_count())
        .filter_map(|i| queue.row_data(i))
        .filter(|e| !e.header)
        .map(|e| e.a11y.to_string())
        .collect();
    assert!(rows.len() >= 3, "a queue of several items");
    let other = one(ui, &rows[2]);
    // the same data again (looking the row up brings the list up to date)
    h.shell.navigate(Page::Review);
    one(ui, &rows[2]);
    assert!(
        other.is_valid(),
        "a refresh with unchanged data keeps the row"
    );
    // a click selects its row: only the two rows whose selection changed are updated
    let row = one(ui, &rows[1]);
    click(ui, &row);
    assert!(row.is_valid(), "the clicked row stays");
    assert_eq!(row.accessible_item_selected(), Some(true));
    assert!(other.is_valid());
    assert_eq!(selected_queue_row(ui), rows[1]);
}

#[test]
fn req_a11_setup_matrix_edits_through_accessible_values() {
    let h = harness();
    let ui = &h.ui;
    tab(ui, "Setup").invoke_accessible_default_action();
    assert_eq!(ui.global::<App>().get_page(), Page::Setup);
    let cell = one(ui, "Q03 CLO2 weight");
    assert_eq!(cell.accessible_role(), Some(AccessibleRole::TextInput));
    cell.set_accessible_value("0,5");
    let setup = h.demo.borrow().exam_setup(&cs211()).unwrap();
    assert_eq!(setup.mapping[2].cells[1].weight, Some(0.5));
    // split rows must sum to 1: Q03 is now 1.5 and linted
    assert!(setup.lints.iter().any(|l| l.message.contains("Q03")));
    // an invalid weight is refused and explained
    one(ui, "Q03 CLO2 weight").set_accessible_value("2");
    assert_eq!(
        h.demo.borrow().exam_setup(&cs211()).unwrap().mapping[2].cells[1].weight,
        Some(0.5)
    );
    assert!(
        ui.global::<SetupVM>()
            .get_error()
            .contains("Weight must be")
    );
    // key letters by label; Arabic letters map by position
    let k = one(ui, "Q01 version A key");
    k.set_accessible_value("د");
    assert_eq!(
        h.demo.borrow().exam_setup(&cs211()).unwrap().keys[0].answers[0],
        "D"
    );
    // per-cell note (Arabic) through the selected-cell editor
    one(ui, "Q03 CLO2 weight").invoke_accessible_default_action();
    let note = with_prefix(ui, "Note of Q");
    assert_eq!(note.len(), 1);
    note[0].1.set_accessible_value("سؤال عن التعقيد");
    let any_note = h
        .demo
        .borrow()
        .exam_setup(&cs211())
        .unwrap()
        .mapping
        .iter()
        .flat_map(|r| r.cells.iter())
        .any(|c| c.note == "سؤال عن التعقيد");
    assert!(any_note);
}

/// Setup and Outcomes write the CLO weights in words: the mapping table's column of each
/// question's sum is "Weight" and its CLO columns are "CLO MAPPING · WEIGHTS" (they read "Σw"
/// and "CLO MAPPING · WEIGHT w"), and no CLO's note on Outcomes counts its weights as "Σw". The
/// CLO file's field shows the file it takes, "clo.csv", and its description says what the file
/// does (the field's placeholder said both, cut off in the narrow card).
#[test]
fn req_a11_setup_and_outcomes_write_the_weights_in_words() {
    let h = harness();
    let ui = &h.ui;
    tab(ui, "Setup").invoke_accessible_default_action();
    assert_eq!(
        by_label(ui, "Weight").len(),
        1,
        "{}",
        support::a11::near(ui, "Weight")
    );
    assert!(by_label(ui, "Σw").is_empty(), "the column reads Σw");
    one(ui, "CLO MAPPING · WEIGHTS");
    let file = one(ui, "CLO file");
    assert_eq!(
        file.accessible_placeholder_text().as_deref(),
        Some("clo.csv")
    );
    assert_eq!(
        file.accessible_description().as_deref(),
        Some("The CLOs and their item mapping; replaces the CLOs in force")
    );
    h.shell.navigate(Page::Outcomes);
    let notes = ui.global::<OutcomesVM>().get_clos();
    assert!(notes.row_count() > 0, "the demo's CLOs");
    let symbols: Vec<String> = all_texts(ui)
        .into_iter()
        .chain(notes.iter().map(|r| r.note.to_string()))
        .filter(|t| t.contains("Σw"))
        .collect();
    assert!(symbols.is_empty(), "{symbols:?}");
}

// ------------------------------------------------------------------------------------ labels

const INTERACTIVE: &[AccessibleRole] = &[
    AccessibleRole::Button,
    AccessibleRole::Tab,
    AccessibleRole::Checkbox,
    AccessibleRole::Switch,
    AccessibleRole::RadioButton,
    AccessibleRole::TextInput,
    AccessibleRole::Combobox,
    AccessibleRole::Slider,
    AccessibleRole::Spinbox,
];

/// The interactive controls `ui` shows, by label and place. Each is a pointer target at least
/// 24 × 24 px (DESIGN §10, WCAG 2.5.8): `place` names the screen in the list of those that are
/// not.
fn interactive_labels(ui: &AppWindow, place: &str) -> Vec<(String, (i64, i64))> {
    settle();
    let mut seen: BTreeMap<(String, i64, i64, i64, i64), ()> = BTreeMap::new();
    let mut small = std::collections::BTreeSet::new();
    for e in ElementQuery::from_root(ui).match_descendants().find_all() {
        let Some(role) = e.accessible_role() else {
            continue;
        };
        let selectable_row =
            role == AccessibleRole::ListItem && e.accessible_item_selectable() == Some(true);
        if !INTERACTIVE.contains(&role) && !selectable_row {
            continue;
        }
        if e.computed_opacity() <= 0.0 || e.size().width <= 0.0 {
            continue;
        }
        let p = e.absolute_position();
        let s = e.size();
        let label = e
            .accessible_label()
            .map(|l| l.to_string())
            .unwrap_or_default();
        if s.width < 24.0 - 0.01 || s.height < 24.0 - 0.01 {
            small.insert(format!(
                "{label:?} ({role:?}, {}) {} × {} at ({}, {})",
                e.type_name().unwrap_or_default(),
                s.width,
                s.height,
                p.x,
                p.y
            ));
        }
        seen.insert(
            (
                label,
                (p.x * 4.0) as i64,
                (p.y * 4.0) as i64,
                (s.width * 4.0) as i64,
                (s.height * 4.0) as i64,
            ),
            (),
        );
    }
    let small: Vec<_> = small.into_iter().collect();
    assert!(
        small.is_empty(),
        "{place}: controls smaller than 24 × 24 px:\n{}",
        small.join("\n")
    );
    seen.into_keys()
        .map(|(l, x, y, _, _)| (l, (x, y)))
        .collect()
}

#[test]
fn req_a11_every_control_has_a_unique_accessible_label() {
    let h = harness();
    let ui = &h.ui;
    let pages = [
        Page::Exams,
        Page::Setup,
        Page::Scan,
        Page::Review,
        Page::Results,
        Page::Outcomes,
        Page::Settings,
    ];
    let mut total = 0;
    for dark in [false, true] {
        ui.global::<Theme>().set_dark(dark);
        for page in pages {
            h.shell.navigate(page);
            if page == Page::Results && !dark {
                // the grade distribution as a table, from here on
                click(ui, &one(ui, "Grade table view"));
            }
            let labels = interactive_labels(ui, &format!("{page:?}"));
            if page == Page::Results {
                // the grade table's rows list counts: none is offered as a row to select
                settle();
                let table = ElementHandle::find_by_element_type_name(ui, "GradeTable")
                    .next()
                    .expect("the grade table");
                let rows = table
                    .query_descendants()
                    .match_accessible_role(AccessibleRole::ListItem)
                    .find_all();
                assert!(rows.len() > 1, "the grade table's rows: {}", rows.len());
                let selectable = rows
                    .iter()
                    .filter(|r| r.accessible_item_selectable() == Some(true))
                    .count();
                assert_eq!(selectable, 0, "rows of the grade table offered to select");
            }
            assert!(
                labels.len() >= 9,
                "{page:?}: only {} controls found",
                labels.len()
            );
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for (l, _) in &labels {
                assert!(!l.trim().is_empty(), "{page:?}: a control without a label");
                *count.entry(l.as_str()).or_default() += 1;
            }
            let dup: Vec<_> = count.iter().filter(|(_, n)| **n > 1).collect();
            assert!(dup.is_empty(), "{page:?}: duplicate labels {dup:?}");
            total += labels.len();
        }
    }
    // identity and notice frames too
    h.shell.navigate(Page::Review);
    for lane in [Lane::Identity, Lane::Capture, Lane::Scoring] {
        h.shell.set_lane(lane);
        h.shell.navigate(Page::Review);
        let labels = interactive_labels(ui, &format!("Review, {lane:?}"));
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for (l, _) in &labels {
            *count.entry(l.as_str()).or_default() += 1;
        }
        let dup: Vec<_> = count.iter().filter(|(_, n)| **n > 1).collect();
        assert!(dup.is_empty(), "{lane:?}: duplicate labels {dup:?}");
    }
    assert!(total > 200, "controls checked: {total}");
}

// ------------------------------------------------------------------------------------ render

#[test]
fn req_a11_every_screen_renders_in_both_themes() {
    use shell_slint::screenshot::{self, HEIGHT, SHOTS, WIDTH};
    let window = screenshot::install_platform().expect("headless platform");
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let mut digests = BTreeMap::new();
    for dark in [false, true] {
        ui.global::<Theme>().set_dark(dark);
        for shot in SHOTS {
            screenshot::stage(&shell, &demo, shot);
            let pixels = screenshot::capture(&window);
            assert_eq!(pixels.len(), (WIDTH * HEIGHT) as usize);
            // the frame is painted: the nav rail is deep teal, the status bar follows the theme
            let rail = pixels[(600 * WIDTH + 10) as usize];
            assert!(
                rail.g > rail.r && rail.g < 80,
                "{}: rail {rail:?}",
                shot.name
            );
            let canvas = pixels[(880 * WIDTH + 700) as usize];
            let luma = (canvas.r as u32 + canvas.g as u32 + canvas.b as u32) / 3;
            assert!(
                if dark { luma < 90 } else { luma > 180 },
                "{} dark={dark}: {canvas:?}",
                shot.name
            );
            // and it is not one flat colour
            let distinct: std::collections::BTreeSet<(u8, u8, u8)> =
                pixels.iter().step_by(97).map(|p| (p.r, p.g, p.b)).collect();
            assert!(
                distinct.len() > 40,
                "{}: {} colours",
                shot.name,
                distinct.len()
            );
            let digest: u64 = pixels.iter().enumerate().fold(0u64, |h, (i, p)| {
                h.rotate_left(5) ^ (i as u64 * 31 + p.r as u64 * 7 + p.g as u64 * 3 + p.b as u64)
            });
            digests.insert((shot.name, dark), digest);
        }
    }
    let unique: std::collections::BTreeSet<u64> = digests.values().copied().collect();
    assert_eq!(
        unique.len(),
        digests.len(),
        "every screen and theme renders differently"
    );
}

#[test]
fn req_a11_the_toolkits_widgets_take_the_theme_from_the_start() {
    // The toolkit's own widgets (the lists' scrollbars) took the window's theme only once it
    // was changed: a window that started light drew them in the system's scheme, dark on a
    // dark system.
    use shell_slint::ui::Palette;
    use slint::language::ColorScheme;
    let h = harness();
    settle();
    let palette = h.ui.global::<Palette>();
    assert_eq!(palette.get_color_scheme(), ColorScheme::Light);
    h.ui.global::<Theme>().set_dark(true);
    settle();
    assert_eq!(palette.get_color_scheme(), ColorScheme::Dark);
}

/// Some Apple Silicon Macs report a clock that now and then runs backwards. Slint 1.18 asserted
/// that the clock never does, so the next frame panicked and closed the app; Slint 1.19 ignores
/// a tick earlier than the last one. The window keeps drawing: time stands still while the
/// clock is behind, then runs on.
#[test]
fn req_a11_a_clock_that_runs_backwards_never_stops_the_window() {
    use shell_slint::screenshot::{self, HEIGHT, WIDTH};
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};
    use std::cell::Cell;
    use std::time::Duration;

    /// The software-renderer platform, on a clock the test sets.
    struct Clock {
        window: Rc<MinimalSoftwareWindow>,
        now: Rc<Cell<Duration>>,
    }
    impl Platform for Clock {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.window.clone())
        }
        fn duration_since_start(&self) -> Duration {
            self.now.get()
        }
    }

    let now = Rc::new(Cell::new(Duration::from_secs(10)));
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Clock {
        window: window.clone(),
        now: now.clone(),
    }))
    .expect("platform");
    window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
    // motion stays on: animated colours read the clock
    let ui = AppWindow::new().expect("window");
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let before = screenshot::capture(&window);
    // the clock jumps back two seconds: each capture updates the timers and animations first
    now.set(Duration::from_secs(8));
    let behind = screenshot::capture(&window);
    assert!(
        behind == before,
        "the frame stays as it was while the clock is behind"
    );
    // then runs on past its last tick, and the window still answers
    now.set(Duration::from_secs(12));
    shell.navigate(Page::Review);
    let after = screenshot::capture(&window);
    assert!(
        after != before,
        "the review screen is drawn once the clock runs on"
    );
}

/// The value over each bar of "Fill by bubble" was drawn straight over the chart's threshold
/// line and hysteresis band, so the line struck through the number the reviewer decides by (D's
/// 0.31 on the demo's first item). Each value stands on a plate of the card's colour, over its
/// own bar: no pixel of a value's box is the line's or the band's colour, in either theme.
#[test]
fn req_a11_the_fill_values_stand_clear_of_the_threshold_line_and_band() {
    use shell_slint::backend::ReviewKind;
    use shell_slint::screenshot::WIDTH;
    let window = screenshot::install_platform().expect("headless platform");
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.navigate(Page::Review);
    shell.set_lane(Lane::Marks);
    let items: Vec<_> = demo
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .filter(|i| i.kind == ReviewKind::Mark)
        .map(|i| i.id)
        .collect();
    assert!(!items.is_empty(), "the demo has mark items");
    let w = WIDTH as usize;
    let rgb = |c: slint::Color| (c.red(), c.green(), c.blue());
    let mut crossed = Vec::new();
    for dark in [false, true] {
        let theme = ui.global::<Theme>();
        theme.set_dark(dark);
        let (line, band) = (rgb(theme.get_warning()), rgb(theme.get_warning_soft()));
        for &id in &items {
            shell.select_item(Some(id));
            let px = screenshot::capture(&window);
            let values: Vec<_> = ElementHandle::find_by_element_id(&ui, "FillBar::value").collect();
            assert!(!values.is_empty(), "item {} shows its fill values", id.0);
            for v in values {
                // the whole pixels inside the value's box
                let (p, s) = (v.absolute_position(), v.size());
                let rows = p.y.ceil() as usize..(p.y + s.height).floor() as usize;
                let cols = p.x.ceil() as usize..(p.x + s.width).floor() as usize;
                let hit = rows
                    .flat_map(|y| cols.clone().map(move |x| y * w + x))
                    .filter(|&i| {
                        let c = (px[i].r, px[i].g, px[i].b);
                        c == line || c == band
                    })
                    .count();
                if hit > 0 {
                    crossed.push(format!(
                        "dark {dark}, item {}: {hit} px in the value at ({:.1}, {:.1}), {:.1} × \
                         {:.1}",
                        id.0, p.x, p.y, s.width, s.height
                    ));
                }
            }
        }
    }
    assert!(
        crossed.is_empty(),
        "the line or the band shows through a fill value:\n{}",
        crossed.join("\n")
    );
}

/// The answer chip labelled `label`, suggested or not.
fn option_chip(ui: &AppWindow, label: &str) -> ElementHandle {
    let chips: Vec<_> = [label.to_string(), format!("{label}, suggested")]
        .iter()
        .flat_map(|l| by_label(ui, l))
        .filter(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .collect();
    assert_eq!(chips.len(), 1, "one chip labelled {label:?}");
    chips.into_iter().next().unwrap()
}

/// An exam may have up to ten options, and the decision pane's column holds five answer chips a
/// row: with eight, F ran past the pane's edge, G and H lay out of sight, and the fill chart's
/// bars ran out of their card. The options past the fifth take a row of their own, where a click
/// chooses them, and the bars share the chart's width. Eight synthetic options, A to H.
#[test]
fn req_a11_options_past_five_lie_inside_the_pane_and_the_fill_card() {
    i_slint_backend_testing::init_no_event_loop();
    for (width, height) in [(1440, 900), (1280, 800)] {
        let (ui, _, shell) = another_hooked(Hooked {
            option_labels: vec!["A", "B", "C", "D", "E", "F", "G", "H"],
            ..Hooked::default()
        });
        let ui = &ui;
        ui.window()
            .set_size(slint::LogicalSize::new(width as f32, height as f32));
        shell.navigate(Page::Review);
        settle();
        // the note spans the pane's content width
        let note = one(ui, NOTE);
        let end = note.absolute_position().x + note.size().width;
        for label in ["F", "G", "H"] {
            let chip = option_chip(ui, label);
            let right = chip.absolute_position().x + chip.size().width;
            assert!(
                right <= end + 0.5,
                "at {width} × {height} the chip {label:?} ends at {right}, past the pane's \
                 content, which ends at {end}"
            );
        }
        // the card's title spans the card's content width
        let title = one(ui, "Fill by bubble");
        let (from, to) = (
            title.absolute_position().x,
            title.absolute_position().x + title.size().width,
        );
        let letters: Vec<_> = ElementHandle::find_by_element_id(ui, "FillBar::letter").collect();
        assert_eq!(letters.len(), 8, "a letter under each bar");
        for letter in &letters {
            let x = letter.absolute_position().x;
            let right = x + letter.size().width;
            assert!(
                x >= from - 0.5 && right <= to + 0.5,
                "at {width} × {height} a fill letter lies from {x} to {right}, outside the \
                 card's content from {from} to {to}"
            );
        }
        let chip = option_chip(ui, "H");
        click(ui, &chip);
        settle();
        assert_eq!(
            chip.accessible_checked(),
            Some(true),
            "at {width} × {height} a click on H chooses it"
        );
    }
}

/// The answer chips follow the exam's label set, which may be Arabic (أ ب ج د ه): their letters
/// were set in the window's Latin face, and their keys and the fill chart's letters in faces
/// that have no Arabic letters, so the system's fallback face drew them. Arabic labels are set
/// in the Arabic face, whose line is 30 px tall at a chip letter's 20 px (the Latin face's 26)
/// and 18 px at a fill letter's 12 px (the Latin face's 15.6); Latin labels keep the Latin face.
/// The taller line pushed a chip's key down onto the chip's bottom edge: it takes the room
/// between the letter and the key instead, and the key keeps its place.
#[test]
fn req_a11_arabic_option_labels_are_set_in_the_arabic_face() {
    i_slint_backend_testing::init_no_event_loop();
    for (labels, arabic) in [
        (vec!["أ", "ب", "ج", "د", "ه"], true),
        (vec!["A", "B", "C", "D", "E"], false),
    ] {
        let (ui, _, shell) = another_hooked(Hooked {
            option_labels: labels.clone(),
            ..Hooked::default()
        });
        let ui = &ui;
        shell.navigate(Page::Review);
        settle();
        assert_eq!(
            ui.global::<ReviewVM>().get_arabic_labels(),
            arabic,
            "{labels:?}"
        );
        for &label in &labels {
            // the chip's texts are hidden: its letter is the text that is not its keycap's
            let chip = option_chip(ui, label);
            let letter = chip
                .query_descendants()
                .match_type_name("Text")
                .find_all()
                .into_iter()
                .find(|t| t.id().as_deref() != Some("Keycap::cap-label"))
                .expect("the chip's letter");
            let tall = letter.size().height;
            assert_eq!(
                tall >= 29.9,
                arabic,
                "the letter of the chip {label:?} is {tall} px tall"
            );
            // the key ends 4 px above the chip's bottom edge with A to E
            let key = chip
                .query_descendants()
                .match_id("Keycap::cap-label")
                .find_first()
                .expect("the chip's key");
            let clear = chip.absolute_position().y + chip.size().height
                - (key.absolute_position().y + key.size().height);
            assert!(
                clear >= 3.5,
                "the key of the chip {label:?} ends {clear} px above the chip's bottom edge"
            );
        }
        let letters: Vec<_> = ElementHandle::find_by_element_id(ui, "FillBar::letter").collect();
        assert_eq!(letters.len(), labels.len(), "a letter under each bar");
        for letter in &letters {
            let tall = letter.size().height;
            assert_eq!(
                tall >= 17.9,
                arabic,
                "a fill letter of {labels:?} is {tall} px tall"
            );
        }
    }
}

#[test]
fn req_a11_notice_lane_clears_and_escape_closes_the_drawer() {
    let h = harness();
    let ui = &h.ui;
    // the exam drawer is open on start; Escape closes it
    assert!(!by_label(ui, "Close details (Esc)").is_empty());
    special(ui, Key::Escape);
    assert!(by_label(ui, "Close details (Esc)").is_empty());

    // the capture lane holds page- and batch-level notices: acknowledge both with Enter
    tab(ui, "Review, 30 open").invoke_accessible_default_action();
    one(ui, "Capture, 2").invoke_accessible_default_action();
    assert_eq!(h.shell.lane(), Lane::Capture);
    assert_eq!(one(ui, "Acknowledge").accessible_enabled(), Some(true));
    special(ui, Key::Return);
    assert!(matches!(
        last_action(&h).0,
        ReviewAction::Resolve {
            decision: Decision::Acknowledge,
            ..
        }
    ));
    special(ui, Key::Return);
    // the lane is clear: no item, no commit button, the chip shows 0
    one(ui, "Capture, 0");
    assert!(by_label(ui, "Acknowledge").is_empty());
    assert!(h.shell.current_item().is_none());
    assert_eq!(
        tab(ui, "Review, 28 open").accessible_item_selected(),
        Some(true)
    );
}

// ------------------------------------------------------------------------------------ layout

/// A frame of the shell: page, exam and, for review, the lane and n-th open item of the lane.
type Frame = (Page, &'static str, Option<(Lane, usize)>);

/// Every frame of the shell.
fn frames() -> Vec<Frame> {
    vec![
        (Page::Exams, CS211, None),
        (Page::Setup, CS211, None),
        (Page::Scan, MATH101, None),
        (Page::Scan, CS211, None),
        (Page::Review, CS211, Some((Lane::Marks, 0))),
        (Page::Review, CS211, Some((Lane::Marks, 19))), // blind verify
        (Page::Review, CS211, Some((Lane::Identity, 0))),
        (Page::Review, CS211, Some((Lane::Capture, 0))),
        (Page::Review, CS211, Some((Lane::Scoring, 0))),
        (Page::Results, CS211, None),
        (Page::Outcomes, CS211, None),
        (Page::Settings, CS211, None),
    ]
}

/// DESIGN §9: every screen works at 1440 × 900 nominal and down to 1280 × 800. The status bar
/// is fully inside the window and no control sticks out past its right edge (lists scroll
/// vertically only, so any horizontal overflow is a layout defect).
#[test]
fn req_a11_every_screen_fits_nominal_and_minimum_windows() {
    let h = harness();
    let ui = &h.ui;
    for (w, hgt) in [(1440u32, 900u32), (1280, 800)] {
        ui.window().set_size(slint::PhysicalSize::new(w, hgt));
        for (page, exam, review) in frames() {
            let exam = ExamId(exam.into());
            h.shell.select_exam(&exam);
            if let Some((lane, n)) = review {
                let q = h.demo.borrow().review_queue(&exam, lane);
                let id = q
                    .groups
                    .iter()
                    .flat_map(|g| g.items.iter())
                    .nth(n)
                    .map(|i| i.id);
                h.shell.set_lane(lane);
                h.shell.select_item(id);
            }
            h.shell.navigate(page);
            let what = format!("{page:?} {review:?} at {w}x{hgt}");
            let bars: Vec<_> = ElementHandle::find_by_element_type_name(ui, "StatusBar").collect();
            assert!(!bars.is_empty(), "{what}: no status bar");
            for b in bars {
                let (p, sz) = (b.absolute_position(), b.size());
                assert!(
                    p.y >= 0.0 && p.y + sz.height <= hgt as f32 + 0.5,
                    "{what}: status bar at y {} + {} is outside the window",
                    p.y,
                    sz.height
                );
                assert!(
                    p.x + sz.width <= w as f32 + 0.5,
                    "{what}: status bar too wide"
                );
            }
            for e in ElementQuery::from_root(ui).match_descendants().find_all() {
                let Some(role) = e.accessible_role() else {
                    continue;
                };
                if !INTERACTIVE.contains(&role) || e.computed_opacity() <= 0.0 {
                    continue;
                }
                let (p, sz) = (e.absolute_position(), e.size());
                if sz.width <= 0.0 || sz.height <= 0.0 {
                    continue;
                }
                assert!(
                    p.x + sz.width <= w as f32 + 0.5,
                    "{what}: {:?} ends at x {} past the window",
                    e.accessible_label().unwrap_or_default(),
                    p.x + sz.width
                );
            }
        }
    }
}

/// The rows of Settings' keymap, top to bottom, each once: (top, height).
fn keymap_rows(ui: &AppWindow) -> Vec<(f32, f32)> {
    let mut rows: Vec<(f32, f32)> = ElementHandle::find_by_element_type_name(ui, "KeyLine")
        .map(|e| (e.absolute_position().y, e.size().height))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    // the search may report an element once per level of its inheritance chain
    rows.dedup_by(|a, b| (a.0 - b.0).abs() < 0.25);
    rows
}

/// What each row of Settings' keymap says, top to bottom: its texts left to right (the action,
/// the keys, and the note when there is one). A row is read where it lies wholly in the view of
/// Settings' body; where the cards scroll, the body is read scrolled to its top and to its end,
/// and left at its top.
fn keymap_said(ui: &AppWindow) -> Vec<Vec<String>> {
    let body = list_holding(ui, "Reduce motion");
    let shown = || {
        settle();
        let (top, bottom) = (
            body.absolute_position().y,
            body.absolute_position().y + body.size().height,
        );
        let mut rows: Vec<(f32, Vec<String>)> =
            ElementHandle::find_by_element_type_name(ui, "KeyLine")
                .filter(|row| {
                    let y = row.absolute_position().y;
                    y >= top - 0.5 && y + row.size().height <= bottom + 0.5
                })
                .map(|row| {
                    let mut texts: Vec<(f32, String)> = row
                        .query_descendants()
                        .find_all()
                        .into_iter()
                        .filter(|e| e.accessible_role() == Some(AccessibleRole::Text))
                        .filter_map(|e| {
                            let label = e.accessible_label().filter(|l| !l.is_empty())?;
                            Some((e.absolute_position().x, label.to_string()))
                        })
                        .collect();
                    texts.sort_by(|a, b| a.0.total_cmp(&b.0));
                    texts.dedup();
                    (
                        row.absolute_position().y,
                        texts.into_iter().map(|(_, t)| t).collect(),
                    )
                })
                .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.dedup_by(|a, b| (a.0 - b.0).abs() < 0.25);
        rows.into_iter().map(|(_, texts)| texts).collect::<Vec<_>>()
    };
    let mut said = shown();
    for _ in 0..60 {
        support::a11::wheel(ui, &body, -40.0);
    }
    for row in shown() {
        if !said.contains(&row) {
            said.push(row);
        }
    }
    for _ in 0..60 {
        support::a11::wheel(ui, &body, 40.0);
    }
    said
}

/// The lines of Settings' keymap the shell holds, as [`keymap_said`] reads a row.
fn keymap_lines(ui: &AppWindow) -> Vec<Vec<String>> {
    use shell_slint::ui::Shortcuts;
    ui.global::<Shortcuts>()
        .get_keymap()
        .iter()
        .map(|l| {
            [l.action, l.keys, l.note]
                .into_iter()
                .filter(|t| !t.is_empty())
                .map(|t| t.to_string())
                .collect()
        })
        .collect()
}

#[test]
fn req_a11_settings_keeps_its_status_bar_in_the_window() {
    // Drawn by the software renderer, as the screenshots are. The demo's sixteen keymap rows
    // stood 10 px apart in any window 880 px tall or more, so at 1440 × 900 they pushed the
    // status bar down until 2 px of it showed. They close up as far as the window needs, and
    // where it has room they stand 10 px apart, never further. A run's notice takes room above
    // the status bar: in the smallest window the cards then pushed the bar 70 px out of it.
    use shell_slint::screenshot::{HEIGHT, MIN_HEIGHT, MIN_WIDTH, WIDTH};
    let window = screenshot::install_platform().expect("headless platform");
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.navigate(Page::Settings);
    let app = ui.global::<App>();
    app.set_notice_title("Graded 24 sheets".into());
    app.set_notice_text("Every sheet was read; 3 answers wait for review.".into());
    for (w, h, notice) in [
        (WIDTH, HEIGHT, false),
        (MIN_WIDTH, MIN_HEIGHT, false),
        (MIN_WIDTH, MIN_HEIGHT, true),
        (WIDTH, HEIGHT, true),
        (WIDTH, HEIGHT + 100, false),
    ] {
        window.set_size(slint::PhysicalSize::new(w, h));
        app.set_notice_open(notice);
        // the screens take the window's size and lay out before anything is measured; the
        // notice, made in the first frame, gives the screens its room in the next
        screenshot::capture(&window);
        screenshot::capture(&window);
        assert_eq!(app.get_notice_room() > 0.0, notice, "the notice's room");
        let what = format!(
            "Settings at {w} × {h}{}",
            if notice { " with a run's notice" } else { "" }
        );
        let bar = ElementHandle::find_by_element_type_name(&ui, "StatusBar")
            .next()
            .unwrap_or_else(|| panic!("{what}: no status bar"));
        let end = bar.absolute_position().y + bar.size().height;
        assert!(
            (end - h as f32).abs() <= 0.5,
            "{what}: the status bar ends at y {end}, not at the window's foot"
        );
        // with no notice the cards fit, the body's 24 px under them: nothing scrolls
        let cards = ElementHandle::find_by_element_type_name(&ui, "Card")
            .map(|c| c.absolute_position().y + c.size().height)
            .fold(0.0, f32::max);
        assert!(
            notice || cards + 24.0 <= bar.absolute_position().y + 0.5,
            "{what}: the cards end at y {cards}, the status bar starts at y {}",
            bar.absolute_position().y
        );
        // the rows say the keymap's lines, each once and in its order, however many it has
        let lines = keymap_lines(&ui);
        assert!(!lines.is_empty(), "{what}: the shell holds the keymap");
        assert_eq!(keymap_said(&ui), lines, "{what}: the keymap's rows");
        let rows = keymap_rows(&ui);
        if h > HEIGHT {
            let gaps: Vec<f32> = rows.windows(2).map(|r| r[1].0 - r[0].0 - r[0].1).collect();
            assert!(
                gaps.iter().all(|g| (g - 10.0).abs() <= 0.25),
                "{what}: the rows stand {gaps:?} px apart"
            );
        }
    }
}

#[test]
fn req_a11_reduce_motion_says_only_what_it_changes() {
    // The switch said every transition runs in 0 ms and follows the OS preference: the toolkit
    // follows the system's setting on Windows only, and the switch never reaches the scroll
    // bars' own fade. It names what it changes, true on every system.
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Settings);
    assert_eq!(
        one(ui, "Reduce motion").accessible_description().as_deref(),
        Some("Mizan's buttons, switches, bars and cards change at once")
    );
}

#[test]
fn req_a11_a_segment_sits_as_far_from_its_groups_top_as_from_its_bottom() {
    // The segmented control was 34 px tall around 28 px segments, so each segment sat 2 px below
    // the top of its frame and 4 px above its bottom.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    let segment = one(ui, "Light theme setting");
    let (sp, ss) = (segment.absolute_position(), segment.size());
    let group = ElementHandle::find_by_element_type_name(ui, "SegmentGroup")
        .find(|g| {
            let (p, s) = (g.absolute_position(), g.size());
            p.x <= sp.x
                && sp.x + ss.width <= p.x + s.width
                && p.y <= sp.y
                && sp.y + ss.height <= p.y + s.height
        })
        .expect("the segment's group");
    let (gp, gs) = (group.absolute_position(), group.size());
    let above = sp.y - gp.y;
    let below = gp.y + gs.height - (sp.y + ss.height);
    assert_eq!(
        (above, below),
        (2.0, 2.0),
        "the segment's inset above and below"
    );
}

// ------------------------------------------------------------------------------------ keys

#[test]
fn req_a11_exams_table_and_screen_shortcuts_work_from_the_keyboard() {
    let h = harness();
    let ui = &h.ui;
    let selected_exam = |ui: &AppWindow| -> String {
        ElementQuery::from_root(ui)
            .match_descendants()
            .match_accessible_role(AccessibleRole::ListItem)
            .find_all()
            .into_iter()
            .filter(|e| e.accessible_item_selected() == Some(true))
            .filter_map(|e| e.accessible_label().map(|l| l.to_string()))
            .find(|l| l.contains("sheets"))
            .unwrap_or_default()
    };
    assert!(selected_exam(ui).starts_with("CS 211 "));
    // activating a row selects it and puts focus on the table (one tab stop) ...
    let math = with_prefix(ui, "MATH 101 ");
    assert_eq!(math.len(), 1);
    math[0].1.invoke_accessible_default_action();
    assert!(selected_exam(ui).starts_with("MATH 101 "));
    // ... where the arrows move the selection, which is the exam the other screens show
    special(ui, Key::DownArrow);
    assert!(
        selected_exam(ui).starts_with("PHYS 110 "),
        "{}",
        selected_exam(ui)
    );
    assert!(ui.global::<App>().get_course().starts_with("PHYS 110"));
    special(ui, Key::UpArrow);
    special(ui, Key::UpArrow);
    assert!(selected_exam(ui).starts_with("CS 211 "));
    special(ui, Key::UpArrow); // stays on the first row
    assert!(selected_exam(ui).starts_with("CS 211 "));
    // Escape closes the drawer, Enter opens it again
    special(ui, Key::Escape);
    assert!(!ui.global::<ExamsVM>().get_drawer_open());
    special(ui, Key::Return);
    assert!(ui.global::<ExamsVM>().get_drawer_open());

    // the chords the buttons advertise: Ctrl+K focuses search, Ctrl+N starts a new exam
    chord(ui, Key::Control, "k");
    assert_eq!(ui.global::<ExamsVM>().get_search_request(), 1);
    chord(ui, Key::Control, "n");
    assert!(ui.global::<App>().get_message().starts_with("New exam"));

    // Scan: Ctrl+Space pauses and resumes the live batch
    h.shell.select_exam(&ExamId(MATH101.into()));
    chord(ui, Key::Control, "3");
    assert_eq!(ui.global::<App>().get_page(), Page::Scan);
    let running = ui.global::<ScanVM>().get_running();
    chord(ui, Key::Control, " ");
    assert_eq!(ui.global::<ScanVM>().get_running(), !running);
    chord(ui, Key::Control, " ");
    assert_eq!(ui.global::<ScanVM>().get_running(), running);
    chord(ui, Key::Control, "r");
    assert!(
        ui.global::<App>()
            .get_message()
            .starts_with("Rescan pull list")
    );

    // Results: Ctrl+P is the what-if preview
    h.shell.select_exam(&cs211());
    chord(ui, Key::Control, "5");
    assert_eq!(ui.global::<App>().get_page(), Page::Results);
    chord(ui, Key::Control, "p");
    assert!(ui.global::<App>().get_message().starts_with("What-if"));
}

/// Ctrl+F, the search key of most programs, did nothing on Exams: only Ctrl+K, the key its
/// search field shows, gave the field the keyboard. Ctrl+F does too, and Settings' keymap names
/// both, as the system writes them.
#[test]
fn req_a11_ctrl_f_puts_the_keyboard_in_the_exams_search() {
    let h = harness();
    let ui = &h.ui;
    // the keyboard in the table: a row activated
    let math = with_prefix(ui, "MATH 101 ");
    assert_eq!(math.len(), 1);
    math[0].1.invoke_accessible_default_action();
    chord(ui, Key::Control, "f");
    settle();
    type_text(ui, "cs");
    assert_eq!(
        ui.global::<ExamsVM>().get_search_text(),
        "cs",
        "what is typed after Ctrl+F is the search"
    );
    let ctrl = |key| {
        shell_slint::platform::shortcut(
            shell_slint::platform::Platform::current(),
            &[shell_slint::platform::Modifier::Ctrl],
            shell_slint::platform::ShortcutKey::Char(key),
        )
    };
    click(ui, &tab(ui, "Settings"));
    // each key with its Ctrl: F alone does nothing here, and E alone in Review is an answer
    one(
        ui,
        &format!("{} or {} · {}", ctrl('K'), ctrl('F'), ctrl('N')),
    );
}

/// F1 is the code help on Review; on any other screen it did nothing. There it says, in the
/// status line, where every key is listed: the sentence every code help ends with, its shortcut
/// as the system writes it.
#[test]
fn req_a11_f1_away_from_review_says_where_every_key_is_listed() {
    use i_slint_backend_testing::AccessibleLiveness;
    use shell_slint::ui::Tone;
    let h = harness();
    let ui = &h.ui;
    let app = ui.global::<App>();
    let settings = shell_slint::platform::shortcut(
        shell_slint::platform::Platform::current(),
        &[shell_slint::platform::Modifier::Ctrl],
        shell_slint::platform::ShortcutKey::Comma,
    );
    let listed = format!("Every key is listed in Settings ({settings}).");
    chord(ui, Key::Control, "5");
    assert_eq!(app.get_page(), Page::Results);
    special(ui, Key::F1);
    assert_eq!(app.get_message(), listed.as_str());
    assert_eq!(app.get_message_tone(), Tone::Info);
    // the status line shows it and reads it out
    assert_eq!(
        one(ui, &listed).accessible_live_region(),
        Some(AccessibleLiveness::Polite)
    );
    for (n, page) in [
        ("1", Page::Exams),
        ("2", Page::Setup),
        ("3", Page::Scan),
        ("6", Page::Outcomes),
        ("0", Page::Settings),
    ] {
        chord(ui, Key::Control, n);
        assert_eq!(app.get_page(), page);
        app.set_message("".into());
        special(ui, Key::F1);
        assert_eq!(app.get_message(), listed.as_str(), "F1 on {page:?}");
    }
    // on Review F1 opens the item's help, which ends with the same sentence
    chord(ui, Key::Control, "4");
    assert_eq!(app.get_page(), Page::Review);
    app.set_message("".into());
    special(ui, Key::F1);
    let rv = ui.global::<ReviewVM>();
    assert!(rv.get_help_open(), "F1 on Review opens the item's help");
    assert_ne!(app.get_message(), listed.as_str());
    assert!(
        rv.get_help_text().ends_with(&format!(" {listed}")),
        "{}",
        rv.get_help_text()
    );
}

/// On Review F1 opened the item's help only while the canvas had the keyboard: pressed in the
/// roster search (or on the theme toggle, Undo or Help, the top bar's controls) it did nothing,
/// though the Help button says F1. It opens and closes the help wherever the keyboard is; held,
/// it does so once, as on the canvas, and the field keeps the keyboard.
#[test]
fn req_a11_f1_opens_the_items_help_from_the_roster_search() {
    use support::a11::hold;
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    let rv = ui.global::<ReviewVM>();
    assert!(!rv.get_help_open());
    // "/" puts the keyboard in the field
    key(ui, "/");
    settle();
    type_text(ui, "9");
    special(ui, Key::F1);
    assert!(rv.get_help_open(), "F1 in the roster search opens the help");
    special(ui, Key::F1);
    assert!(!rv.get_help_open(), "F1 again closes it");
    hold(ui, &char::from(Key::F1).to_string(), 3);
    assert!(rv.get_help_open(), "F1 held opens it once");
    // what is typed next still goes into the field
    type_text(ui, "2");
    let field = by_label(ui, "Roster search")
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
        .expect("the roster search");
    assert_eq!(field.accessible_value().as_deref(), Some("92"));
    assert_eq!(h.shell.pending(), None, "no answer was chosen");
}

/// Settings' keymap listed D (duplicate) on identity items for the demo only, while Review takes D
/// wherever the backend records a duplicate: a backend that records one without being the demo
/// listed none. The keymap follows what the backend records, as the key does.
#[test]
fn req_a11_the_keymap_lists_d_wherever_a_duplicate_is_recorded() {
    let (ui, shell) = with_reasons(0);
    let ui = &ui;
    click(ui, &one(ui, "Identity, 5"));
    key(ui, "d");
    assert_eq!(
        shell.pending(),
        Some(Decision::Duplicate),
        "D on an identity item"
    );
    shell.navigate(Page::Settings);
    one(ui, "Identity: candidate · N · D");
    assert!(by_label(ui, "Identity: candidate · N").is_empty());
}

/// Scan: a paused batch reads as paused, never as finished: the status pill says Paused and the
/// time left says how many pages wait; resumed, it reads as recognising again.
#[test]
fn req_a11_a_paused_batch_reads_as_paused() {
    let h = harness();
    let ui = &h.ui;
    h.shell.select_exam(&ExamId(MATH101.into()));
    chord(ui, Key::Control, "3");
    assert_eq!(ui.global::<App>().get_page(), Page::Scan);
    let sc = ui.global::<ScanVM>();
    one(ui, "Recognising");
    chord(ui, Key::Control, " ");
    assert!(!sc.get_running(), "paused");
    one(ui, "Paused");
    assert!(by_label(ui, "Recognising").is_empty());
    let caption = sc.get_remaining_caption().to_string();
    assert!(
        caption.starts_with("paused · ") && caption.ends_with("\u{a0}pages wait"),
        "{caption}"
    );
    chord(ui, Key::Control, " ");
    one(ui, "Recognising");
    assert!(by_label(ui, "Paused").is_empty());
}

#[test]
fn req_a11_ctrl_space_changes_nothing_with_no_batch_to_pause() {
    // Ctrl+Space paused or resumed whatever the Scan screen showed: on CS211's batch, which
    // has ended and whose Resume button cannot be pressed, it said "cs211-mt1 has no running
    // batch"; on a real exam's, which has no Pause button, that the capture agent is not
    // connected.
    let h = harness();
    let ui = &h.ui;
    h.shell.select_exam(&cs211());
    chord(ui, Key::Control, "3");
    assert_eq!(ui.global::<App>().get_page(), Page::Scan);
    let sc = ui.global::<ScanVM>();
    assert!(
        sc.get_pausable() && !sc.get_running() && sc.get_done_frac() >= 1.0,
        "the batch has ended"
    );
    let said = ui.global::<App>().get_message();
    chord(ui, Key::Control, " ");
    settle();
    assert_eq!(ui.global::<App>().get_message(), said, "nothing is said");
    assert!(!sc.get_running());
}

// Slint's Meta is the Windows key, Super on Linux and, on a Mac, the Control key (Slint gives
// the Command key as Ctrl there, so the Ctrl shortcuts are Command shortcuts). The key handlers
// refused Alt but let Meta through; now they refuse Meta as they refuse Alt, and the Ctrl
// shortcuts are unchanged. The tests send the Meta press itself: on a Mac, Slint's window
// receives the Control key as that same press.

#[test]
fn req_a11_a_review_key_pressed_with_meta_does_nothing() {
    // On a Mac, Control+D, pressed by a reviewer used to Ctrl+D (defer), chose answer D.
    let h = harness();
    let ui = &h.ui;
    chord(ui, Key::Control, "4");
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    let first = "Q17 Version B, booklet 0412, MRK-001";
    assert_eq!(selected_queue_row(ui), first);
    let decisions = h.demo.borrow().review_history(&cs211()).len();
    settle();
    // an option letter, a digit, an Arabic option letter and Backspace (blank) choose nothing
    let backspace = char::from(Key::Backspace).to_string();
    for text in ["d", "2", "ج", backspace.as_str()] {
        chord(ui, Key::Meta, text);
        assert_eq!(h.shell.pending(), None, "Meta+{text:?} chose an answer");
    }
    // J moves nowhere, Enter accepts nothing
    chord(ui, Key::Meta, "j");
    assert_eq!(selected_queue_row(ui), first, "Meta+J moved");
    chord(ui, Key::Meta, &char::from(Key::Return).to_string());
    // Meta stops a Ctrl chord as Alt does: Ctrl+Meta+M and Ctrl+Meta+U mark nothing
    chord_with(ui, &[Key::Control, Key::Meta], "m");
    chord_with(ui, &[Key::Control, Key::Meta], "u");
    assert_eq!(h.shell.pending(), None, "Ctrl+Meta chose a mark");
    assert_eq!(selected_queue_row(ui), first);
    assert_eq!(
        h.demo.borrow().review_history(&cs211()).len(),
        decisions,
        "nothing is recorded"
    );

    // without Meta the same keys work: D chooses, Ctrl+D (Command+D on a Mac) defers
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));
    chord(ui, Key::Control, "d");
    assert_eq!(last_action(&h).0, ReviewAction::Defer);

    // identity items: N (not on roster), D (duplicate) and the candidate digits
    click(ui, &one(ui, "Identity, 5"));
    assert_eq!(h.shell.lane(), Lane::Identity);
    settle();
    for text in ["n", "d", "1"] {
        chord(ui, Key::Meta, text);
        assert_eq!(h.shell.pending(), None, "Meta+{text:?} decided");
    }
    key(ui, "n");
    assert_eq!(h.shell.pending(), Some(Decision::NotOnRoster));
}

#[test]
fn req_a11_a_letter_pressed_with_meta_never_sets_the_key() {
    // On a Mac, Control+D in a key cell set the key to D.
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Q02 CLO5 weight"));
    special(ui, Key::Tab);
    type_text(ui, "c");
    assert_eq!(key_answers(&h, 2)[0], "C");
    settle();
    chord(ui, Key::Meta, "d");
    assert_eq!(key_answers(&h, 2)[0], "C", "Meta+D set the key");
    assert_eq!(ui.global::<SetupVM>().get_error(), "");
    // Shift is the one key a key letter may carry
    chord(ui, Key::Shift, "d");
    assert_eq!(key_answers(&h, 2)[0], "D");
}

#[test]
fn req_a11_the_exams_table_takes_no_key_pressed_with_meta() {
    // On a Mac, Control+↓ moved the selection and Control+Return opened the drawer.
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    let course = || ui.global::<App>().get_course().to_string();
    let math = with_prefix(ui, "MATH 101 ");
    assert_eq!(math.len(), 1);
    let (x, y) = left_of(&math[0].1);
    click_at(ui, x, y);
    assert!(course().starts_with("MATH 101"), "{}", course());
    special(ui, Key::Escape);
    assert!(!ex.get_drawer_open());
    settle();
    for k in [Key::DownArrow, Key::UpArrow, Key::Return] {
        chord(ui, Key::Meta, &char::from(k).to_string());
        assert!(course().starts_with("MATH 101"), "Meta+{k:?}: {}", course());
        assert!(!ex.get_drawer_open(), "Meta+{k:?} opened the drawer");
    }
    chord(ui, Key::Meta, " ");
    assert!(!ex.get_drawer_open(), "Meta+Space opened the drawer");
    // without Meta the table keys work
    special(ui, Key::DownArrow);
    assert!(course().starts_with("PHYS 110"), "{}", course());
    special(ui, Key::Return);
    assert!(ex.get_drawer_open());
}

#[test]
fn req_a11_the_window_keys_take_no_key_pressed_with_meta() {
    // Meta+Escape closed the exams drawer, and Ctrl+Meta+4 (Command+Control+4 on a Mac) opened
    // Review.
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_drawer_open());
    settle();
    chord(ui, Key::Meta, &char::from(Key::Escape).to_string());
    assert!(ex.get_drawer_open(), "Meta+Escape closed the drawer");
    chord_with(ui, &[Key::Control, Key::Meta], "4");
    assert_eq!(ui.global::<App>().get_page(), Page::Exams);
    // without Meta: Escape closes the drawer, Ctrl+4 (Command+4 on a Mac) opens Review
    special(ui, Key::Escape);
    assert!(!ex.get_drawer_open());
    chord(ui, Key::Control, "4");
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
}

#[test]
fn req_a11_results_rank_flags_and_readiness_actions_lead_where_they_say() {
    let h = harness();
    let ui = &h.ui;
    tab(ui, "Results").invoke_accessible_default_action();
    // the worst flag (probable mis-key, SCO-001) is the first item row (§12.2)
    let rows: Vec<String> = ElementQuery::from_root(ui)
        .match_descendants()
        .match_accessible_role(AccessibleRole::ListItem)
        .find_all()
        .into_iter()
        .filter_map(|e| e.accessible_label().map(|l| l.to_string()))
        .filter(|l| l.starts_with('Q'))
        .collect();
    let first = rows
        .iter()
        .min_by_key(|l| {
            by_label(ui, l)
                .first()
                .map_or(i64::MAX, |e| e.absolute_position().y as i64)
        })
        .cloned()
        .unwrap_or_default();
    assert!(first.starts_with("Q12,"), "first item row: {first}");
    assert!(first.contains("SCO-001"));
    // the overall state is shown, and the mis-key check opens the Scoring lane
    one(ui, "Blocked · 24 ERROR open");
    let check = with_prefix(ui, "Review: 1 probable mis-key");
    assert_eq!(check.len(), 1);
    check[0].1.invoke_accessible_default_action();
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    assert_eq!(h.shell.lane(), Lane::Scoring);
}

/// The item analysis says whether the key is shown: its line ended "key hidden" whatever Show
/// key had done.
#[test]
fn req_a11_the_item_analysis_says_whether_the_key_is_shown() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    let line = || {
        let v = with_prefix(ui, "Corrected item–rest r with 95 % CI");
        assert_eq!(v.len(), 1, "the item analysis's line");
        v[0].0.clone()
    };
    assert!(line().ends_with(" · key hidden"), "{}", line());
    // the chip by how its label starts: it may say more after it
    let chips = with_prefix(ui, "Show key");
    assert_eq!(chips.len(), 1, "the Show key chip");
    let chip = &chips[0].1;
    click(ui, chip);
    assert!(ui.global::<ResultsVM>().get_show_key());
    assert!(line().ends_with(" · key shown"), "{}", line());
    click(ui, chip);
    assert!(!ui.global::<ResultsVM>().get_show_key());
    assert!(line().ends_with(" · key hidden"), "{}", line());
}

/// The demo's release readiness follows its open items. The probable mis-key on Q12 and the
/// batch count read as errors, each with the way to it, while their items are open in Review,
/// and as settled once those items are decided there; the other checks stay.
#[test]
fn req_a11_the_demos_readiness_follows_its_open_items() {
    use shell_slint::ui::Tone;
    let h = harness();
    let ui = &h.ui;
    let checks = || -> Vec<(Tone, String, String)> {
        settle();
        ui.global::<ResultsVM>()
            .get_readiness()
            .iter()
            .map(|c| (c.tone, c.text.to_string(), c.action.to_string()))
            .collect()
    };
    let check = |tone: Tone, text: &str, action: &str| (tone, text.to_string(), action.to_string());
    let miskey = "1 probable mis-key flagged (Q12)";
    let batch = "Batch count: 4 serials missing";
    click(ui, &tab(ui, "Results"));
    let open = checks();
    assert!(
        open.contains(&check(Tone::Error, miskey, "Review")),
        "{open:?}"
    );
    assert!(
        open.contains(&check(Tone::Error, batch, "Reconcile")),
        "{open:?}"
    );
    one(ui, &format!("Review: {miskey}"));
    one(ui, &format!("Reconcile: {batch}"));
    // the mis-key acknowledged in the Scoring lane
    click(ui, &tab(ui, "Review, 30 open"));
    click(ui, &one(ui, "Scoring, 2"));
    click(ui, &one(ui, "Q12 · key C, rank 1, SCO-001"));
    special(ui, Key::Return);
    click(ui, &tab(ui, "Results"));
    let decided = "Probable mis-key on Q12: decided";
    let now = checks();
    assert!(now.contains(&check(Tone::Success, decided, "")), "{now:?}");
    assert!(
        now.contains(&check(Tone::Error, batch, "Reconcile")),
        "{now:?}"
    );
    one(ui, decided);
    assert!(by_label(ui, &format!("Review: {miskey}")).is_empty());
    // the batch count acknowledged in the Capture lane
    click(ui, &tab(ui, "Review, 29 open"));
    click(ui, &one(ui, "Capture, 2"));
    click(ui, &one(ui, "Batch 2 count, header count, COL-005"));
    special(ui, Key::Return);
    click(ui, &tab(ui, "Results"));
    let counted = "Batch count: 4 missing serials accounted for";
    let now = checks();
    assert!(now.contains(&check(Tone::Success, decided, "")), "{now:?}");
    assert!(now.contains(&check(Tone::Success, counted, "")), "{now:?}");
    one(ui, counted);
    assert!(by_label(ui, &format!("Reconcile: {batch}")).is_empty());
    assert_eq!(now.len(), open.len(), "the other checks stay: {now:?}");
}

/// The demo's release readiness says what it counts in words: two of its lines ended with the
/// catalogue's codes ("(Q12, SCO-001)", "(COL-005)").
#[test]
fn req_a11_the_demos_readiness_names_no_code() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    // a code of the catalogue: three capitals, a hyphen and three digits ("COL-005")
    let coded = |t: &str| {
        t.as_bytes().windows(7).any(|w| {
            w[..3].iter().all(u8::is_ascii_uppercase)
                && w[3] == b'-'
                && w[4..].iter().all(u8::is_ascii_digit)
        })
    };
    let texts: Vec<String> = ui
        .global::<ResultsVM>()
        .get_readiness()
        .iter()
        .map(|c| c.text.to_string())
        .collect();
    assert!(texts.len() >= 4, "{texts:?}");
    for t in &texts {
        assert!(!coded(t), "a readiness line names a code: {t}");
    }
}

/// The open batch count's action leads to where its item is decided, Review's Capture lane: it
/// opened the Scan screen, where nothing decides it.
#[test]
fn req_a11_the_batch_counts_action_opens_the_capture_lane() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    let line = ui
        .global::<ResultsVM>()
        .get_readiness()
        .iter()
        .find(|c| c.text.starts_with("Batch count"))
        .expect("the batch count's line");
    assert!(!line.action.is_empty(), "{}: no action", line.text);
    click(ui, &one(ui, &format!("{}: {}", line.action, line.text)));
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    assert_eq!(h.shell.lane(), Lane::Capture);
}

/// A chip that acts is a plain button to a screen reader, never a toggle that is not pressed:
/// the first release readiness check with an action on Results, and on Review the Zoom chip and
/// the Registered chip (drawn chosen always, its words say which view is on) carry no pressed
/// state. The chips that switch something stay toggles: Show key on Results, Overlay on Review.
#[test]
fn req_a11_action_chips_are_plain_buttons() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    settle();
    // whichever check the demo's open items give an action
    let check = ui
        .global::<ResultsVM>()
        .get_readiness()
        .iter()
        .find(|c| !c.action.is_empty())
        .expect("a readiness check with an action");
    let action = format!("{}: {}", check.action, check.text);
    assert_ne!(
        one(ui, &action).accessible_checkable(),
        Some(true),
        "{action}"
    );
    let show_key = with_prefix(ui, "Show key");
    let labels: Vec<&String> = show_key.iter().map(|(l, _)| l).collect();
    assert_eq!(show_key.len(), 1, "one Show key chip: {labels:?}");
    assert_eq!(
        show_key[0].1.accessible_checkable(),
        Some(true),
        "{labels:?}"
    );
    click(ui, &tab(ui, "Review, 30 open"));
    settle();
    let zoom = with_prefix(ui, "Zoom ");
    let labels: Vec<&String> = zoom.iter().map(|(l, _)| l).collect();
    assert_eq!(zoom.len(), 1, "one Zoom chip: {labels:?}");
    assert_ne!(zoom[0].1.accessible_checkable(), Some(true), "{labels:?}");
    let registered = one(ui, "Registered, F2");
    assert_ne!(registered.accessible_checkable(), Some(true), "Registered");
    assert_ne!(registered.accessible_checked(), Some(true), "Registered");
    assert_eq!(
        one(ui, "Overlay, Space").accessible_checkable(),
        Some(true),
        "Overlay"
    );
}

#[test]
fn req_a11_outcomes_print_both_statistics_and_name_the_deciding_method() {
    let h = harness();
    let ui = &h.ui;
    tab(ui, "Outcomes").invoke_accessible_default_action();
    // every CLO row carries μ and π with their CIs and the verdict on the policy's method
    let rows = with_prefix(ui, "CLO");
    let clo_rows: Vec<&String> = rows
        .iter()
        .map(|(l, _)| l)
        .filter(|l| l.contains("verdict on"))
        .collect();
    assert_eq!(clo_rows.len(), 5);
    for l in &clo_rows {
        assert!(l.contains("average ") && l.contains("share at or above threshold "));
        assert!(l.contains("verdict on π"), "{l}");
    }
    assert!(
        clo_rows
            .iter()
            .any(|l| l.starts_with("CLO3 ") && l.contains("within the 95 % CI of the target"))
    );
    // §11.4 footnote: the deciding method, τ and T
    let foot = ui.global::<OutcomesVM>().get_footnote();
    assert!(foot.contains("τ = 60 %") && foot.contains("T = 70 %") && foot.contains("π"));
    assert_eq!(with_prefix(ui, "Footnote: Actual level").len(), 1);
    // the demo's Actual levels mark no figure with "*": the footnote starts with none
    assert!(!foot.starts_with('*'), "{foot}");
}

/// A backend that slips: it sends the engine's reading (a suggestion, fills, other answers)
/// with blind-verify items. The shell must mask it again (§13.4), so nothing of it reaches the
/// frame, the queue sparkline or the Enter key.
struct Leaky(DemoBackend);

impl Backend for Leaky {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.0.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.0.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.0.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.0.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        let mut q = self.0.review_queue(exam, lane);
        for it in q.groups.iter_mut().flat_map(|g| g.items.iter_mut()) {
            if it.kind == shell_slint::backend::ReviewKind::BlindVerify {
                it.fills = vec![0.05, 0.9, 0.1, 0.0, 0.0];
            }
        }
        q
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        let mut it = self.0.review_item(exam, item)?;
        if it.kind == shell_slint::backend::ReviewKind::BlindVerify {
            it.suggestion = Some(shell_slint::backend::Suggestion {
                decision: Decision::Option(1),
                source: shell_slint::backend::SuggestionSource::Engine,
                fill: 0.9,
                margin: 0.8,
            });
            for b in &mut it.bubbles {
                b.fill = 0.9;
                b.state = shell_slint::backend::MarkState::Filled;
            }
            it.other_fills = vec![0.8; 10];
        }
        Some(it)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.0.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.0.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.0.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.0.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.0.outcomes(exam)
    }
}

#[test]
fn req_a11_blind_items_never_show_a_leaked_engine_reading() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let leaky = Rc::new(RefCell::new(Leaky(DemoBackend::new())));
    let dynamic: Rc<RefCell<dyn Backend>> = leaky.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.navigate(Page::Review);
    let blind = leaky
        .borrow()
        .review_queue(&cs211(), Lane::Marks)
        .groups
        .iter()
        .find(|g| g.code == "VERIFY")
        .map(|g| g.items[0].id)
        .expect("a blind item");
    shell.select_item(Some(blind));
    let rv = ui.global::<ReviewVM>();
    assert!(!rv.get_has_suggestion(), "a leaked suggestion is masked");
    assert!(by_label(&ui, "B, suggested").is_empty());
    for b in rv.get_bubbles().iter() {
        assert_eq!((b.fill, b.overlay), (0.0, false), "{}", b.label);
    }
    assert_eq!(rv.get_other_fills().row_count(), 0);
    for row in rv.get_queue().iter().filter(|r| r.blind) {
        assert_eq!(row.fills.row_count(), 0, "a blind sparkline stays empty");
    }
    // Enter with nothing chosen records nothing (the leaked suggestion is never committed)
    let n = leaky.borrow().review_history(&cs211()).len();
    shell.accept();
    assert_eq!(leaky.borrow().review_history(&cs211()).len(), n);
    assert_eq!(
        one(&ui, "Choose what is marked").accessible_enabled(),
        Some(false)
    );
}

/// CR-04: demo data is marked on every screen (the rail carries "DEMO DATA" and says how to
/// open real exams, in plain words: no command line), and the demo backend releases nothing.
#[test]
fn req_a11_demo_data_is_marked_on_every_screen() {
    let h = harness();
    assert!(h.ui.global::<App>().get_demo());
    for page in [
        Page::Exams,
        Page::Setup,
        Page::Scan,
        Page::Review,
        Page::Results,
        Page::Outcomes,
        Page::Settings,
    ] {
        h.shell.navigate(page);
        let mark = with_prefix(&h.ui, "Demo data: invented exams");
        assert_eq!(mark.len(), 1, "{page:?}");
        assert!(
            mark[0].0.contains("start Mizan again") && technical(&mark[0].0).is_none(),
            "{page:?}: {}",
            mark[0].0
        );
    }
    let e = h.demo.borrow_mut().release(&cs211()).unwrap_err();
    assert!(e.to_string().contains("nothing is released"), "{e}");
    // New exam on demo data says how to open real exams, never a form that grades nothing
    h.shell.navigate(Page::Exams);
    one(&h.ui, "New exam").invoke_accessible_default_action();
    assert!(!h.ui.global::<ExamsVM>().get_new_open());
    let msg = h.ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("demo data") && msg.contains("start Mizan again") && technical(&msg).is_none(),
        "{msg}"
    );
}

/// The demo backend, counting the calls whose first answer is costly on a real exam: the
/// Scan screen's batch (it decodes the page thumbnails), the outcomes and the review items
/// (their crops); and two that a key held down must not repeat: the dashboard, read each time
/// an exam is opened, and the key changes, each a new key version on a real exam.
/// The lane of each review queue read is kept, in order.
#[derive(Default)]
struct Counting {
    demo: DemoBackend,
    batches: std::cell::Cell<u32>,
    outcomes: std::cell::Cell<u32>,
    items: std::cell::Cell<u32>,
    dashboards: std::cell::Cell<u32>,
    keys: std::cell::Cell<u32>,
    queues: RefCell<Vec<Lane>>,
}

impl Backend for Counting {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.dashboards.set(self.dashboards.get() + 1);
        self.demo.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.keys.set(self.keys.get() + 1);
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.batches.set(self.batches.get() + 1);
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.queues.borrow_mut().push(lane);
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.items.set(self.items.get() + 1);
        self.demo.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.outcomes.set(self.outcomes.get() + 1);
        self.demo.outcomes(exam)
    }
}

#[test]
fn req_a11_opening_an_exam_does_the_work_of_the_screen_on_show_only() {
    // The first look at an exam froze the window for about a second: every screen was
    // refreshed, shown or not, and Scan's page thumbnails and the outcomes are costly at first.
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let counted = Rc::new(RefCell::new(Counting::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = counted.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let calls = || {
        let c = counted.borrow();
        (c.batches.get(), c.outcomes.get(), c.items.get())
    };
    assert_eq!(calls(), (0, 0, 0), "the Exams screen needs none of them");
    let ex = ui.global::<ExamsVM>();
    let other = (0..ex.get_rows().row_count())
        .find(|&i| i as i32 != ex.get_selected())
        .expect("a second exam");
    ex.invoke_select(ex.get_rows().row_data(other).expect("row").id);
    assert_eq!(calls(), (0, 0, 0), "nor does opening another exam from it");
    // each screen reads its part when it is shown
    click(&ui, &tab(&ui, "Scan"));
    assert_eq!(calls(), (1, 0, 0));
    click(&ui, &tab(&ui, "Outcomes"));
    assert_eq!(calls(), (1, 1, 0));
    let review = with_prefix(&ui, "Review")
        .into_iter()
        .map(|(_, e)| e)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
        .expect("the Review tab");
    click(&ui, &review);
    assert!(calls().2 > 0, "Review opens the first item");
    assert!(shell.current_item().is_some());
}

#[test]
fn req_a11_a_decision_reads_its_lane_once() {
    // A decision refreshed Review twice, reading its lane's queue each time: once with the item
    // just decided still selected, then again with the next one.
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let counted = Rc::new(RefCell::new(Counting::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = counted.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    // the Identity lane: the exams list reads the Marks lane for its counts
    shell.set_lane(Lane::Identity);
    shell.navigate(Page::Review);
    let accept = one(&ui, &ui.global::<ReviewVM>().get_accept_label());
    let reads = || {
        let c = counted.borrow();
        let lanes = c.queues.borrow();
        lanes.iter().filter(|&&l| l == Lane::Identity).count()
    };
    let before = reads();
    click(&ui, &accept);
    assert_eq!(
        counted.borrow().demo.review_history(&cs211()).len(),
        1,
        "the decision is recorded"
    );
    assert_eq!(reads() - before, 1, "the lane's queue is read once");
}

/// The demo backend with what a test changes behind the shell: key sheets for one exam
/// (confirmed or pending), the CLO approval (none yet) and file, and a background job whose every `pump`
/// reverses the exams table, the Scan screen's tiles and codes (an exam whose batch ends
/// moves to the top) and the Results item rows (their flags drop, as a stability report reorders them).
/// With `no_originals` its items keep no original beside the crop, as a real exam's do not.
/// With `names` an identity item's candidates carry these invented names (Latin, Arabic), in
/// order, as a roster gives them: either may be empty. With `ks_versions` the key sheets give
/// these versions to confirm.
/// With `pages` the Scan screen's batch gives only its first sheets; with `unscored` the
/// results have no student with a score (the statistics and the histogram of none, as zeros).
/// With `group_of` every mark item is in a group of that many open items, which batch confirm
/// allows: the Marks lane's first items, taken again from its start where the lane has fewer.
/// With `option_labels` a mark item's answer row has a bubble for each of these labels, in
/// order: copies of its first bubble, each further along the row with a fill of its own.
/// With `no_warnings` no exam has a warning open.
#[derive(Default)]
struct Hooked {
    demo: DemoBackend,
    key_sheets: Option<(ExamId, bool)>,
    ks_versions: Vec<shell_slint::backend::KeySheetVersion>,
    approved: bool,
    clos_replaced: bool,
    reorders: bool,
    reversed: bool,
    no_originals: bool,
    names: Vec<(&'static str, &'static str)>,
    pages: Option<usize>,
    unscored: bool,
    group_of: usize,
    option_labels: Vec<&'static str>,
    no_warnings: bool,
}

impl Backend for Hooked {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        let mut d = self.demo.dashboard();
        for e in &mut d.exams {
            e.mapping_approval = self.approved;
            if self.clos_replaced {
                e.mapped_items = 0;
            }
            if self.no_warnings {
                e.open_exceptions.warn = 0;
            }
        }
        if self.reversed {
            d.exams.reverse();
        }
        d
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        let mut p = self.demo.batch_progress(exam)?;
        if self.reversed {
            p.thumbnails.reverse();
            p.exceptions.reverse();
        }
        if let Some(n) = self.pages {
            p.thumbnails.truncate(n);
        }
        Some(p)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        let mut it = self.demo.review_item(exam, item)?;
        if self.no_originals {
            it.original = None;
        }
        if let Some(ev) = it.identity.as_mut() {
            for (c, (name, name_ar)) in ev.candidates.iter_mut().zip(&self.names) {
                c.name = (*name).into();
                c.name_ar = (*name_ar).into();
            }
        }
        if self.group_of > 0 && it.kind == shell_slint::backend::ReviewKind::Mark {
            let lane: Vec<shell_slint::backend::ItemId> = self
                .demo
                .review_queue(exam, Lane::Marks)
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .map(|i| i.id)
                .collect();
            it.group = shell_slint::backend::GroupConfirm {
                size: self.group_of as u32,
                members: lane.iter().copied().cycle().take(self.group_of).collect(),
                allowed: true,
                reason: String::new(),
            };
        }
        if !self.option_labels.is_empty()
            && matches!(
                it.kind,
                shell_slint::backend::ReviewKind::Mark
                    | shell_slint::backend::ReviewKind::BlindVerify
            )
        {
            let first = it.bubbles.first().cloned().expect("a mark item's bubbles");
            let step = it.bubbles.get(1).map_or(3.0 * first.r, |b| b.cx - first.cx);
            let n = self.option_labels.len();
            it.bubbles = self
                .option_labels
                .iter()
                .enumerate()
                .map(|(i, &label)| shell_slint::backend::BubbleView {
                    label: label.into(),
                    cx: first.cx + i as f32 * step,
                    fill: (i + 1) as f32 / (n + 1) as f32,
                    ..first.clone()
                })
                .collect();
        }
        Some(it)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        let mut r = self.demo.results(exam)?;
        if self.reversed {
            // no flag rank any more: the rows fall back to question order
            for it in &mut r.items {
                it.flags.clear();
            }
        }
        if self.unscored {
            let st = &mut r.stats;
            st.students = 0;
            (st.mean_pct, st.median_pct, st.sd_pct, st.pass_rate) = (0.0, 0.0, 0.0, 0.0);
            (st.alpha, st.alpha_ci, st.sem_points) = (None, None, None);
            for c in &mut r.histogram.counts {
                *c = 0;
            }
            r.histogram.mean = 0.0;
        }
        Some(r)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.demo.outcomes(exam)
    }
    fn key_sheets(&self, exam: &ExamId) -> Option<shell_slint::backend::KeySheetSummary> {
        let (with, pending) = self.key_sheets.as_ref()?;
        (exam == with).then(|| shell_slint::backend::KeySheetSummary {
            source: "Key sheets graded with the exam".into(),
            preview: false,
            pending: *pending,
            superseded: false,
            versions: self.ks_versions.clone(),
            unusable: Vec::new(),
            other_versions: Vec::new(),
            consequence: String::new(),
            notes: Vec::new(),
        })
    }
    fn approve_mappings(
        &mut self,
        _: &ExamId,
    ) -> Result<String, shell_slint::backend::BackendError> {
        self.approved = true;
        Ok("Mapping approved".into())
    }
    fn replace_clos(
        &mut self,
        _: &ExamId,
        _: &std::path::Path,
    ) -> Result<String, shell_slint::backend::BackendError> {
        self.clos_replaced = true;
        Ok("CLOs replaced".into())
    }
    fn pump(&mut self) -> bool {
        if self.reorders {
            self.reversed = !self.reversed;
        }
        self.reorders
    }
}

fn hooked(backend: Hooked) -> (AppWindow, Rc<RefCell<Hooked>>, Rc<Shell>) {
    i_slint_backend_testing::init_no_event_loop();
    another_hooked(backend)
}

/// [`hooked`], for a test's second window (the platform is set once per test thread).
fn another_hooked(backend: Hooked) -> (AppWindow, Rc<RefCell<Hooked>>, Rc<Shell>) {
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let b = Rc::new(RefCell::new(backend));
    let dynamic: Rc<RefCell<dyn Backend>> = b.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    (ui, b, shell)
}

#[test]
fn req_a11_screenshots_show_the_key_summary_their_shot_names() {
    // Staging a shot read Setup's "has key sheets" flag, which only a Setup refresh sets:
    // with Setup no longer refreshed off show, the key-sheet shot lost its summary. And the
    // summary's first-show opening overrode a shot that wanted the matrix.
    let default = DemoBackend::new().default_exam().expect("an exam");
    i_slint_backend_testing::init_no_event_loop();
    for (exam, pending) in [
        (ExamId(MATH101.into()), false),
        (ExamId(MATH101.into()), true),
        (default.clone(), true),
    ] {
        assert_ne!(ExamId(MATH101.into()), default);
        let (ui, b, shell) = another_hooked(Hooked {
            key_sheets: Some((exam.clone(), pending)),
            ..Hooked::default()
        });
        let shots = screenshot::real_shots(&*b.borrow());
        assert!(shots.iter().any(|s| s.keysheet), "a key-sheet shot");
        // both themes: the same shots twice
        for _ in 0..2 {
            for shot in &shots {
                screenshot::stage(&shell, &*b, shot);
                if shot.page == Page::Setup {
                    assert_eq!(
                        ui.global::<SetupVM>().get_ks_open(),
                        shot.keysheet,
                        "{} with the key sheets of {exam} (pending: {pending})",
                        shot.name
                    );
                }
            }
        }
    }
}

#[test]
fn req_a11_approving_the_clo_mapping_shows_in_the_exams_drawer() {
    // The drawer is filled with the dashboard, which approving the mapping in Setup did not
    // refresh: the drawer still said "mapped" when the instructor went back to it.
    let (ui, _, shell) = hooked(Hooked::default());
    let drawer = || ui.global::<ExamsVM>().get_drawer();
    assert!(ui.global::<ExamsVM>().get_drawer_open());
    assert_eq!(drawer().mapped_word, "mapped");
    shell.navigate(Page::Setup);
    ui.global::<SetupVM>().invoke_approve_mappings();
    assert_eq!(drawer().mapped_word, "approved");
}

#[test]
fn req_a11_replacing_the_clos_shows_in_the_exams_drawer() {
    // Replacing the CLOs in Setup did not refresh the dashboard either.
    let (ui, _, shell) = hooked(Hooked::default());
    let drawer = || ui.global::<ExamsVM>().get_drawer();
    assert!(drawer().mapped > 0);
    shell.navigate(Page::Setup);
    ui.global::<SetupVM>().invoke_replace_clos("clo.csv".into());
    assert_eq!(drawer().mapped, 0);
}

#[test]
fn req_a11_the_drawer_says_no_clause_about_zero_warnings() {
    // An exam in review with no warning open: the drawer's call-out still said "and 0 warnings
    // need a look", and where the line broke after the "0" the next one read "warnings need a
    // look", the opposite of what is meant. It names the warnings only when some are open, and
    // keeps each figure on the line of its word.
    let (ui, _b, shell) = hooked(Hooked {
        no_warnings: true,
        ..Hooked::default()
    });
    shell.navigate(Page::Exams);
    settle();
    let d = ui.global::<ExamsVM>().get_drawer();
    assert_eq!(d.callout_title, "Review required");
    assert!(
        d.callout_text.ends_with("block release."),
        "{}",
        d.callout_text
    );
    assert!(!d.callout_text.contains("warning"), "{}", d.callout_text);
    // the demo's exam has warnings open as well: they are named, each figure with its word
    let (ui, _b, shell) = another_hooked(Hooked::default());
    shell.navigate(Page::Exams);
    settle();
    let d = ui.global::<ExamsVM>().get_drawer();
    assert_eq!(d.callout_title, "Review required");
    assert!(
        d.callout_text.contains("4\u{a0}warnings need a look"),
        "{}",
        d.callout_text
    );
    assert!(
        !d.callout_text
            .as_bytes()
            .windows(2)
            .any(|w| w[0].is_ascii_digit() && w[1] == b' '),
        "no figure is parted from its word: {}",
        d.callout_text
    );
}

#[test]
fn req_a11_showing_the_exams_screen_reads_the_dashboard() {
    // Showing the Exams screen refreshed nothing: a change the shell did not make itself (a
    // finished job, another program) stayed out of the table and the drawer.
    let (ui, b, shell) = hooked(Hooked {
        clos_replaced: true,
        ..Hooked::default()
    });
    let drawer = || ui.global::<ExamsVM>().get_drawer();
    assert_eq!(drawer().mapped, 0);
    shell.navigate(Page::Setup);
    b.borrow_mut().clos_replaced = false;
    click(&ui, &tab(&ui, "Exams"));
    assert!(drawer().mapped > 0);
}

/// A point inside `e`, near its left end (clear of the drawer that may lie over a row's right).
fn left_of(e: &ElementHandle) -> (f32, f32) {
    let (p, s) = (e.absolute_position(), e.size());
    (p.x + 24.0, p.y + s.height / 2.0)
}

#[test]
fn req_a11_an_exam_row_pressed_during_a_refresh_opens_the_exam_pressed() {
    // Rows were resolved by their index at the release: a refresh between press and release
    // that reorders the table (a finished batch moves its exam to the top) opened the exam
    // that had moved under the pointer.
    let (ui, b, shell) = hooked(Hooked::default());
    let ex = ui.global::<ExamsVM>();
    let rows = ex.get_rows();
    let n = rows.row_count();
    let i = (0..n)
        .find(|&i| i as i32 != ex.get_selected() && n - 1 - i != i)
        .expect("a row that a reversal moves");
    let pressed = rows.row_data(i).expect("row");
    let (x, y) = left_of(&one(&ui, &pressed.label));
    b.borrow_mut().reorders = true;
    press_at(&ui, x, y);
    assert!(shell.pump(), "the job reorders the table");
    assert_ne!(
        ex.get_rows().row_data(i).expect("row").id,
        pressed.id,
        "another exam is in the row pressed"
    );
    release_at(&ui, x, y);
    let selected = ex.get_rows().row_data(ex.get_selected() as usize);
    assert_eq!(selected.expect("a selection").id, pressed.id);
    assert!(ex.get_drawer_open());
}

#[test]
fn req_a11_a_tile_pressed_during_a_refresh_opens_the_sheet_pressed() {
    // The Scan screen refreshes twice a second during a run; a tile read its sheet at the
    // release, so a sheet that moved under the pointer was opened instead.
    let (ui, b, shell) = hooked(Hooked::default());
    click(&ui, &tab(&ui, "Scan"));
    let sc = ui.global::<ScanVM>();
    // a tile of the first row (always shown), with no review code
    let thumbs = sc.get_thumbs();
    let n = thumbs.row_count();
    let t = (0..10)
        .filter_map(|i| thumbs.row_data(i).map(|t| (i, t)))
        .find(|(i, t)| t.code.is_empty() && n - 1 - i != *i)
        .map(|(_, t)| t)
        .expect("a tile without a code");
    let (x, y) = left_of(&one(&ui, &t.label));
    b.borrow_mut().reorders = true;
    press_at(&ui, x, y);
    assert!(shell.pump());
    release_at(&ui, x, y);
    assert_eq!(ui.global::<App>().get_page(), Page::Scan);
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.starts_with(&format!("Sheet {}:", t.serial)), "{msg}");
}

#[test]
fn req_a11_the_arrow_keys_move_through_the_sheets() {
    // The Sheets card says "arrows move", but a tile took only Enter: the arrows did nothing,
    // and only Tab moved, through every tile in turn.
    let h = harness();
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    slint::platform::update_timers_and_animations();
    click(ui, &tab(ui, "Scan"));
    let thumbs = ui.global::<ScanVM>().get_thumbs();
    let tile = |i: usize| thumbs.row_data(i).expect("a tile");
    // tiles with no open item: Enter names the sheet on the status line, and Scan stays
    let i = (0..9)
        .find(|&i| [i, i + 1, i + 11].iter().all(|&j| tile(j).code.is_empty()))
        .expect("three tiles without a code");
    let opened = || ui.global::<App>().get_message().to_string();
    click(ui, &one(ui, &tile(i).label));
    assert!(opened().starts_with(&format!("Sheet {}:", tile(i).serial)));
    special(ui, Key::RightArrow);
    special(ui, Key::Return);
    assert!(
        opened().starts_with(&format!("Sheet {}:", tile(i + 1).serial)),
        "{}",
        opened()
    );
    special(ui, Key::DownArrow);
    special(ui, Key::Return);
    assert!(
        opened().starts_with(&format!("Sheet {}:", tile(i + 11).serial)),
        "{}",
        opened()
    );
    special(ui, Key::LeftArrow);
    special(ui, Key::UpArrow);
    special(ui, Key::Return);
    assert!(opened().starts_with(&format!("Sheet {}:", tile(i).serial)));
    // never onto a row left out of the card: in a window this short the card shows one row
    // (the others have no tile on screen), and Down stays on it
    ui.window().set_size(slint::LogicalSize::new(1280.0, 600.0));
    slint::platform::update_timers_and_animations();
    let c = (0..10)
        .find(|&c| tile(c).code.is_empty())
        .expect("a tile without a code");
    click(ui, &one(ui, &tile(c).label));
    special(ui, Key::DownArrow);
    special(ui, Key::Return);
    assert!(
        opened().starts_with(&format!("Sheet {}:", tile(c).serial)),
        "{}",
        opened()
    );
}

#[test]
fn req_a11_the_sheets_card_counts_the_sheets_it_shows() {
    // The Sheets card said "Latest 30" whatever it showed: a batch of twelve sheets, or the
    // one row of thirty that fits a short window.
    let (ui, b, shell) = hooked(Hooked {
        pages: Some(12),
        ..Hooked::default()
    });
    let latest =
        |n: usize| format!("Latest {n} · arrows move, Enter opens the sheet's review item");
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    click(&ui, &tab(&ui, "Scan"));
    assert_eq!(with_prefix(&ui, "Sheet ").len(), 12);
    one(&ui, &latest(12));
    // thirty sheets: as many as the rows that fit show, ten a row
    b.borrow_mut().pages = None;
    shell.refresh_all();
    for (width, height, shown) in [(1600.0, 1100.0, 30), (1280.0, 600.0, 10)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        let tiles = with_prefix(&ui, "Sheet ").len() + with_prefix(&ui, "Key sheet ").len();
        assert_eq!(tiles, shown, "{width}x{height}");
        one(&ui, &latest(shown));
    }
}

#[test]
fn req_a11_a_batch_with_no_sheets_counts_none() {
    // With no sheets the Sheets card said "Latest 0 · arrows move, Enter opens the sheet's
    // review item" over "No sheets in this batch yet": no sheet to move through or open.
    let (ui, _b, _shell) = hooked(Hooked {
        pages: Some(0),
        ..Hooked::default()
    });
    click(&ui, &tab(&ui, "Scan"));
    settle();
    let latest: Vec<String> = all_texts(&ui)
        .into_iter()
        .filter(|t| t.starts_with("Latest "))
        .collect();
    assert!(latest.is_empty(), "{latest:?}");
    one(&ui, "No sheets in this batch yet");
}

#[test]
fn req_a11_a_queued_sheet_says_so_in_letters_that_can_be_read() {
    // A queued sheet faded whole, its tag with it: "queued" stood at 2.7:1 on the tile in the
    // light theme and 4.0:1 in the dark, where text needs 4.5:1. The page fades; the tag strip
    // under it keeps its strength.
    /// The relative luminance of a drawn colour, as WCAG 2 reckons it: 0 for black, 1 for white.
    fn luminance((r, g, b): support::stage::Rgb) -> f64 {
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    let st = support::stage::stage(screenshot::WIDTH, screenshot::HEIGHT, false);
    let ui = &st.ui;
    // the demo's batch being read: its last sheets wait in the queue
    st.shell.select_exam(&ExamId(MATH101.into()));
    click(ui, &tab(ui, "Scan"));
    for dark in [false, true] {
        ui.global::<Theme>().set_dark(dark);
        let queued: Vec<(String, ElementHandle)> = with_prefix(ui, "Sheet ")
            .into_iter()
            .filter(|(l, _)| l.ends_with(", queued"))
            .collect();
        assert!(!queued.is_empty(), "no queued sheet on show (dark {dark})");
        for (label, tile) in &queued {
            settle();
            let (p, s) = (tile.absolute_position(), tile.size());
            let f = st.frame();
            // the tag strip under the page, from its label to the tile's edge
            let (left, right) = ((p.x + 16.0) as u32, (p.x + s.width - 4.0) as u32);
            let (top, bottom) = (
                (p.y + s.height - 20.0) as u32,
                (p.y + s.height - 2.0) as u32,
            );
            let (darkest, lightest) = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .map(|(x, y)| luminance(f.at(x as f32, y as f32)))
                .fold((f64::MAX, f64::MIN), |(lo, hi), l| (lo.min(l), hi.max(l)));
            let ratio = (lightest + 0.05) / (darkest + 0.05);
            assert!(
                ratio >= 4.5,
                "{label} (dark {dark}): its tag reaches {ratio:.2}:1"
            );
        }
    }
}

#[test]
fn req_a11_a_code_pressed_during_a_refresh_opens_the_code_pressed() {
    // The same for the exceptions by code beside the tiles.
    let (ui, b, shell) = hooked(Hooked::default());
    click(&ui, &tab(&ui, "Scan"));
    let sc = ui.global::<ScanVM>();
    let first = sc.get_codes().row_data(0).expect("a code");
    let row = one(
        &ui,
        &format!("{} {}, {} open", first.code, first.title, first.count),
    );
    let (x, y) = left_of(&row);
    b.borrow_mut().reorders = true;
    press_at(&ui, x, y);
    assert!(shell.pump());
    assert_ne!(
        sc.get_codes().row_data(0).expect("a code").code,
        first.code,
        "another code is in the row pressed"
    );
    release_at(&ui, x, y);
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    let item = shell.current_item().expect("an item of the code");
    let code = b.borrow().review_item(&cs211(), item).expect("item").code;
    assert_eq!(code, first.code.as_str());
}

/// The labels of the selected rows on show (exam rows, item rows, queue rows).
fn selected_rows(ui: &AppWindow) -> Vec<String> {
    let rows: std::collections::BTreeSet<String> = ElementQuery::from_root(ui)
        .match_descendants()
        .match_accessible_role(AccessibleRole::ListItem)
        .find_all()
        .into_iter()
        .filter(|e| e.accessible_item_selected() == Some(true))
        .filter_map(|e| e.accessible_label().map(|l| l.to_string()))
        .collect();
    rows.into_iter().collect()
}

#[test]
fn req_a11_a_results_row_stays_selected_when_the_rows_move() {
    // Item rows were selected by their index: a refresh that reordered them (the flag
    // stability job reporting) highlighted whichever question moved into the row, and the
    // next exam's row at that index showed selected too.
    let (ui, b, shell) = hooked(Hooked::default());
    // tall enough for every item row (a list shows only the rows on screen)
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 4000.0));
    slint::platform::update_timers_and_animations();
    click(&ui, &tab(&ui, "Results"));
    // the question of each selected row ("Q12, p 0.21, …" → "Q12")
    let selected = |ui: &AppWindow| -> Vec<String> {
        selected_rows(ui)
            .iter()
            .filter_map(|l| l.split(',').next())
            .map(str::to_string)
            .collect()
    };
    let row = |i: usize| {
        ui.global::<ResultsVM>()
            .get_items()
            .row_data(i)
            .expect("a row")
    };
    assert!(ui.global::<ResultsVM>().get_items().row_count() > 2);
    let it = row(0);
    click(&ui, &one(&ui, &it.label));
    assert_eq!(selected(&ui), [it.q.to_string()]);
    b.borrow_mut().reorders = true;
    assert!(shell.pump(), "the job reorders the rows");
    assert_ne!(row(0).q, it.q, "another question is in the row clicked");
    assert_eq!(selected(&ui), [it.q.to_string()]);
    // pressed while a refresh moves the rows: the question pressed is selected
    let other = row(1);
    let (x, y) = left_of(&one(&ui, &other.label));
    press_at(&ui, x, y);
    assert!(shell.pump());
    assert_ne!(row(1).q, other.q);
    release_at(&ui, x, y);
    assert_eq!(selected(&ui), [other.q.to_string()]);
    // another exam opens with no item row selected
    b.borrow_mut().reorders = false;
    let ex = ui.global::<ExamsVM>();
    let rows = ex.get_rows();
    let next = (0..rows.row_count())
        .filter_map(|i| rows.row_data(i))
        .find(|r| r.id.as_str() != CS211)
        .expect("a second exam");
    ex.invoke_select(next.id);
    shell.navigate(Page::Results);
    assert!(ui.global::<ResultsVM>().get_items().row_count() > 2);
    assert_eq!(selected(&ui), Vec::<String>::new());
}

/// A spot of a floating bar's background: the middle of the gap between two of its controls.
fn gap_between(ui: &AppWindow, left: &str, right: &str) -> (f32, f32) {
    let (l, r) = (one(ui, left), one(ui, right));
    let (lp, ls, rp) = (l.absolute_position(), l.size(), r.absolute_position());
    assert!(lp.x + ls.width < rp.x, "{left} is left of {right}");
    ((lp.x + ls.width + rp.x) / 2.0, lp.y + ls.height / 2.0)
}

#[test]
fn req_a11_a_click_on_a_bar_gives_it_the_keyboard_back() {
    // The floating bars' Escape scopes no longer take the focus on a press (so a field being
    // typed in keeps it), and nothing else did: after a click elsewhere, a click on the bar
    // left the keyboard outside it, and Escape did nothing.
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    let rs = ui.global::<shell_slint::ui::ResultsVM>();
    let rm = ui.global::<shell_slint::ui::RemarkVM>();
    let sc = ui.global::<ScanVM>();
    type Bar<'a> = (
        &'a str,
        Page,
        &'a str,
        Box<dyn Fn(bool) + 'a>,
        Box<dyn Fn() -> bool + 'a>,
        (&'a str, &'a str),
    );
    let bars: Vec<Bar> = vec![
        (
            "New exam",
            Page::Exams,
            "Exams",
            Box::new(|v| ex.set_new_open(v)),
            Box::new(|| ex.get_new_open()),
            ("Import from Remark export…", "Cancel"),
        ),
        (
            "Import from Remark export",
            Page::Exams,
            "Exams",
            Box::new(|v| {
                ex.set_new_open(v);
                rm.set_new_panel(v);
            }),
            Box::new(|| rm.get_new_panel()),
            ("Back to the form", "Use this import"),
        ),
        (
            "Exports",
            Page::Results,
            "Results",
            Box::new(|v| rs.set_export_open(v)),
            Box::new(|| rs.get_export_open()),
            ("Write Blackboard CSV", "Close"),
        ),
        (
            "Release",
            Page::Results,
            "Results",
            Box::new(|v| rs.set_release_open(v)),
            Box::new(|| rs.get_release_open()),
            ("Release", "Cancel"),
        ),
        (
            "Compare with Remark",
            Page::Results,
            "Results",
            Box::new(|v| rm.set_cmp_bar(v)),
            Box::new(|| rm.get_cmp_bar()),
            ("Compare", "Cancel"),
        ),
        (
            "Add scans",
            Page::Scan,
            "Scan",
            Box::new(|v| {
                // the demo adds no scans; the bar's field takes the keyboard when it can
                sc.set_can_add(true);
                sc.set_add_open(v);
            }),
            Box::new(|| sc.get_add_open()),
            ("Add and regrade", "Cancel"),
        ),
    ];
    for (name, page, tab_label, open, is_open, (left, right)) in bars {
        h.shell.navigate(page);
        open(true);
        slint::platform::update_timers_and_animations();
        assert!(is_open(), "{name} opens");
        let (x, y) = gap_between(ui, left, right);
        // the keyboard goes elsewhere (the screen's own tab), then the bar is clicked
        click(ui, &tab(ui, tab_label));
        assert!(is_open(), "{name} stays open");
        click_at(ui, x, y);
        special(ui, Key::Escape);
        assert!(!is_open(), "Escape closes {name} after a click on it");
        open(false);
    }
}

#[test]
fn req_a11_a_click_on_a_bar_leaves_the_keyboard_in_its_field() {
    // A click on the bar's background gives the keyboard to its first control only when no
    // control inside has it: the field being typed in keeps it.
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    ex.set_new_open(true);
    slint::platform::update_timers_and_animations();
    click(ui, &one(ui, "Exam title"));
    type_text(ui, "Mid");
    let (x, y) = gap_between(ui, "Import from Remark export…", "Cancel");
    click_at(ui, x, y);
    type_text(ui, "term");
    assert_eq!(ex.get_new_title(), "Midterm");
    assert_eq!(ex.get_new_scans(), "");
    special(ui, Key::Escape);
    assert!(!ex.get_new_open());
}

#[test]
fn req_a11_a_click_on_a_setup_bar_leaves_the_keyboard_in_its_field() {
    // Setup's bars took the keyboard from their field on a click on their background: what was
    // typed next went nowhere. The field keeps it, and a click on the bar once the keyboard has
    // left it gives it back to the field, as on the New-exam card.
    let h = harness();
    let ui = &h.ui;
    let su = ui.global::<SetupVM>();
    click(ui, &tab(ui, "Setup"));
    // the demo replaces no key, reads no key sheets, takes no roster and imports nothing from
    // Remark: the bars open, and their fields take the keyboard, when they can
    su.set_can_replace_key(true);
    su.set_can_read_keysheets(true);
    su.set_can_set_roster(true);
    ui.global::<shell_slint::ui::RemarkVM>().set_can_setup(true);
    for (open, field, next) in [
        ("Replace key…", "Key file", "Replace and rescore"),
        (
            "Read key from answer sheet…",
            "Key-sheet files",
            "Read key sheets",
        ),
        ("4 Roster", "Roster file", "Add roster and match students"),
        (
            "Import from Remark export…",
            "Remark workbooks",
            "Points file (optional)",
        ),
    ] {
        let (_, opener) = with_prefix(ui, open)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no {open:?}"));
        click(ui, &opener);
        type_text(ui, "a");
        let (x, y) = gap_between(ui, field, next);
        click_at(ui, x, y);
        type_text(ui, "b");
        // the keyboard goes elsewhere (Shift+Tab, to the top bar), then the bar is clicked
        shift_tab(ui);
        settle();
        click_at(ui, x, y);
        type_text(ui, "c");
        assert_eq!(
            one(ui, field).accessible_value().unwrap_or_default(),
            "abc",
            "typed in {field:?}, around clicks on its bar"
        );
        special(ui, Key::Escape);
        assert!(by_label(ui, field).is_empty(), "Escape closes its bar");
    }
}

#[test]
fn req_a11_a_closed_results_bar_gives_the_keyboard_back_to_its_button() {
    // Only the Exports bar gave the keyboard back to its button: the Release and Compare bars,
    // closed with Escape or their Cancel, took the control that had it with them, and the
    // keyboard was nowhere (Return did nothing, Tab began again at the window's first control).
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let rm = ui.global::<shell_slint::ui::RemarkVM>();
    click(ui, &tab(ui, "Results"));
    // the demo releases nothing and compares with no Remark export: the window offers both
    rs.set_release_blocked(false);
    rm.set_can_compare(true);
    settle();
    type Open<'a> = Box<dyn Fn() -> bool + 'a>;
    let bars: [(&str, &str, Open); 3] = [
        ("Export…", "Close", Box::new(|| rs.get_export_open())),
        (
            "Release results…",
            "Cancel",
            Box::new(|| rs.get_release_open()),
        ),
        (
            "Compare with Remark export…",
            "Cancel",
            Box::new(|| rm.get_cmp_bar()),
        ),
    ];
    for (opener, cancel, open) in &bars {
        click(ui, &one(ui, opener));
        assert!(open(), "{opener} opens its bar");
        special(ui, Key::Escape);
        settle();
        assert!(!open(), "Escape closes the bar of {opener}");
        special(ui, Key::Return);
        settle();
        assert!(
            open(),
            "the keyboard is back on {opener}: Return opens its bar again"
        );
        click(ui, &one(ui, cancel));
        assert!(!open(), "{cancel} closes the bar of {opener}");
        special(ui, Key::Return);
        settle();
        assert!(
            open(),
            "after {cancel} the keyboard is back on {opener}: Return opens its bar again"
        );
        special(ui, Key::Escape);
        settle();
        assert!(!open());
    }
    // released, the exam turns Release results… off: Export… takes the keyboard
    click(ui, &one(ui, "Release results…"));
    assert!(rs.get_release_open());
    // as the window does once the results are released
    rs.set_released(true);
    rs.set_release_open(false);
    settle();
    special(ui, Key::Return);
    settle();
    assert!(
        rs.get_export_open(),
        "released, the keyboard is on Export…: Return opens the Exports bar"
    );
}

#[test]
fn req_a11_a_results_bar_that_replaces_another_keeps_the_keyboard() {
    // A bar opened while the Exports bar was open gave its field or its Cancel the keyboard,
    // and then lost it to Export…, which the closing Exports bar gave it back to: what was typed
    // went nowhere, Return closed the new bar and Escape did nothing.
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let rm = ui.global::<shell_slint::ui::RemarkVM>();
    click(ui, &tab(ui, "Results"));
    // the demo releases nothing and compares with no Remark export: the window offers both
    rs.set_release_blocked(false);
    rm.set_can_compare(true);
    settle();
    click(ui, &one(ui, "Export…"));
    click(ui, &one(ui, "Compare with Remark export…"));
    type_text(ui, "x");
    settle();
    assert_eq!(
        rm.get_cmp_path(),
        "x",
        "the Compare bar's field kept the keyboard"
    );
    special(ui, Key::Escape);
    settle();
    // every bar opened in another's place: Escape, which reaches a bar only from a control
    // inside it, closes it
    type Open<'a> = Box<dyn Fn() -> bool + 'a>;
    let bars: [(&str, Open); 3] = [
        ("Export…", Box::new(|| rs.get_export_open())),
        ("Release results…", Box::new(|| rs.get_release_open())),
        ("Compare with Remark export…", Box::new(|| rm.get_cmp_bar())),
    ];
    for (first, first_open) in &bars {
        for (then, open) in &bars {
            if first == then {
                continue;
            }
            click(ui, &one(ui, first));
            assert!(first_open(), "{first} opens its bar");
            click(ui, &one(ui, then));
            assert!(
                open() && !first_open(),
                "{then} opens its bar in place of the bar of {first}"
            );
            special(ui, Key::Escape);
            settle();
            assert!(
                !open(),
                "the bar of {then}, opened in place of the bar of {first}, kept the keyboard: \
                 Escape closes it"
            );
        }
    }
}

#[test]
fn req_a11_a_results_bar_another_exam_closes_gives_no_other_control_the_keyboard() {
    // A bar closed as another exam is shown (another exams folder opened, say) gave the
    // keyboard back to its button even when that exam had turned the button off. A button that
    // is off refuses it, and the toolkit then gives it to the next control that takes it: the
    // theme switch, which Return pressed. Kept from the switch, it went nowhere, and the
    // window's keys did nothing until a click or Tab.
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let rm = ui.global::<shell_slint::ui::RemarkVM>();
    let theme = ui.global::<Theme>();
    type Open<'a> = Box<dyn Fn() -> bool + 'a>;
    let bars: [(&str, Open); 3] = [
        ("Export…", Box::new(|| rs.get_export_open())),
        ("Release results…", Box::new(|| rs.get_release_open())),
        ("Compare with Remark export…", Box::new(|| rm.get_cmp_bar())),
    ];
    for (opener, open) in &bars {
        h.shell.select_exam(&cs211());
        click(ui, &tab(ui, "Results"));
        // the demo releases nothing and compares with no Remark export: the window offers both
        rs.set_release_blocked(false);
        rm.set_can_compare(true);
        settle();
        click(ui, &one(ui, opener));
        assert!(open(), "{opener} opens its bar");
        // nothing of MATH 101 is graded yet: Results has nothing to show, its buttons are off
        h.shell.select_exam(&ExamId(MATH101.into()));
        settle();
        assert!(
            !open() && !rs.get_available(),
            "another exam closes the bar"
        );
        special(ui, Key::Return);
        settle();
        assert!(
            !theme.get_dark(),
            "the bar of {opener} closed with its button off, and the theme switch got the keyboard"
        );
        // the window has it: Ctrl+1 opens Exams
        chord(ui, Key::Control, "1");
        assert_eq!(
            ui.global::<App>().get_page(),
            Page::Exams,
            "the bar of {opener} closed with its button off, and the window's keys did nothing"
        );
    }
}

#[test]
fn req_a11_a_held_key_presses_a_shared_control_once() {
    // The system repeats a key that is held down, and the shared buttons, switches and toggles
    // took every repeat as a new press: Enter held on a button pressed it again and again, and a
    // switch or a toggle ended where the number of repeats left it. Held, Space or Enter presses
    // a control once.
    use support::a11::hold;
    let h = harness();
    let ui = &h.ui;
    let enter = char::from(Key::Return).to_string();
    // an icon button: the theme toggle, clicked, has the keyboard
    let theme = ui.global::<Theme>();
    click(ui, &one(ui, "Dark theme"));
    assert!(theme.get_dark(), "clicked");
    hold(ui, &enter, 3);
    assert!(!theme.get_dark(), "Enter held on the theme toggle");
    // a button: Advanced options on the New-exam card
    let ex = ui.global::<ExamsVM>();
    ex.set_new_open(true);
    slint::platform::update_timers_and_animations();
    click(ui, &one(ui, "Advanced options"));
    assert!(ex.get_new_advanced(), "clicked");
    hold(ui, &enter, 3);
    assert!(!ex.get_new_advanced(), "Enter held on Advanced options");
    special(ui, Key::Escape);
    // a switch
    click(ui, &tab(ui, "Settings"));
    let app = ui.global::<App>();
    let before = app.get_single_key();
    click(ui, &one(ui, "Single-key shortcuts"));
    assert_eq!(app.get_single_key(), !before, "clicked");
    hold(ui, " ", 3);
    assert_eq!(app.get_single_key(), before, "Space held on the switch");
}

#[test]
fn req_a11_every_shared_control_reads_whether_a_key_is_held() {
    // The test above holds a key on three of the shared controls. Every control theme.slint and
    // widgets.slint give the screens that presses on Space or Enter reads the repeat flag in its
    // key handler, so none of them presses again while the key stays down.
    let mut faults = Vec::new();
    for (file, text) in [
        ("theme.slint", include_str!("../ui/theme.slint")),
        ("widgets.slint", include_str!("../ui/widgets.slint")),
    ] {
        let mut presses = 0;
        for (at, head) in text.match_indices("key-pressed(event) => {") {
            let open = at + head.len() - 1;
            let mut depth = 0;
            let close = text[open..]
                .char_indices()
                .find(|&(_, c)| {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map_or(text.len(), |(i, _)| open + i);
            let handler = &text[open..close];
            if !handler.contains("Key.Return") {
                continue;
            }
            presses += 1;
            if !handler.contains("event.repeat") {
                let line = text[..at].matches('\n').count() + 1;
                faults.push(format!("{file}:{line}"));
            }
        }
        assert!(presses > 0, "{file}: no control that presses on Enter");
    }
    assert!(
        faults.is_empty(),
        "these press on every repeat of a held key: {faults:?}"
    );
}

#[test]
fn req_a11_a_held_key_opens_an_exam_once_and_a_held_arrow_moves_on() {
    // The exams table took every repeat of a held Enter or Space as a new press: each opened
    // the exam again, reading every exam's summary and the screen on show each time. Held,
    // Enter or Space opens the exam once; an arrow held moves on with every repeat.
    use support::a11::hold;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let counted = Rc::new(RefCell::new(Counting::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = counted.clone();
    let _shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let reads = || counted.borrow().dashboards.get();
    let ex = ui.global::<ExamsVM>();
    let course = || ui.global::<App>().get_course().to_string();
    // a click on a row gives the table the keyboard
    let math = with_prefix(&ui, "MATH 101 ");
    assert_eq!(math.len(), 1);
    let (x, y) = left_of(&math[0].1);
    click_at(&ui, x, y);
    assert!(course().starts_with("MATH 101"), "{}", course());
    // pressed, Enter opens the exam: what one opening reads
    special(&ui, Key::Escape);
    let n = reads();
    special(&ui, Key::Return);
    assert!(ex.get_drawer_open());
    let once = reads() - n;
    assert!(once > 0, "opening the exam reads the dashboard");
    for k in [char::from(Key::Return).to_string(), " ".to_string()] {
        special(&ui, Key::Escape);
        assert!(!ex.get_drawer_open());
        let n = reads();
        hold(&ui, &k, 3);
        assert!(ex.get_drawer_open(), "{k:?} held");
        assert_eq!(
            reads() - n,
            once,
            "{k:?} held opened the exam again and again"
        );
    }
    // held, an arrow moves a row with every repeat
    hold(&ui, &char::from(Key::DownArrow).to_string(), 1);
    assert!(course().starts_with("CHEM 101"), "{}", course());
    hold(&ui, &char::from(Key::UpArrow).to_string(), 1);
    assert!(course().starts_with("MATH 101"), "{}", course());
}

#[test]
fn req_a11_a_held_key_changes_a_key_cell_once() {
    // A key cell took every repeat of a held key as a new press: Space or Enter held stepped
    // its answer on by the number of repeats, and Delete or Backspace held cleared it again and
    // again, each time a key change. Held, each of them changes the answer once.
    use support::a11::hold;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let counted = Rc::new(RefCell::new(Counting::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = counted.clone();
    let _shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let changes = || counted.borrow().keys.get();
    let setup = || counted.borrow().demo.exam_setup(&cs211()).expect("a setup");
    let answer = || setup().keys[0].answers[1].clone();
    // the answer a click or Space gives after `a`: the next option, round to the first
    let next = |a: &str| {
        let options = setup().template.option_labels;
        let i = options
            .iter()
            .position(|o| o == a)
            .map_or(0, |i| (i + 1) % options.len());
        options[i].clone()
    };
    click(&ui, &tab(&ui, "Setup"));
    // a click steps Q02's version A answer and gives its cell the keyboard
    let (a, n) = (answer(), changes());
    click(&ui, &one(&ui, "Q02 version A key"));
    assert_eq!((answer(), changes()), (next(&a), n + 1), "clicked");
    for k in [" ".to_string(), char::from(Key::Return).to_string()] {
        let (a, n) = (answer(), changes());
        hold(&ui, &k, 3);
        assert_eq!((answer(), changes()), (next(&a), n + 1), "{k:?} held");
    }
    for k in [Key::Delete, Key::Backspace] {
        // the cell holds an answer to clear
        key(&ui, " ");
        let n = changes();
        hold(&ui, &char::from(k).to_string(), 3);
        assert_eq!((answer(), changes()), (String::new(), n + 1), "{k:?} held");
    }
}

#[test]
fn req_a11_a_key_letter_typed_or_held_changes_a_key_cell_once() {
    // A key cell took the letter it holds, typed again, as a key change, and a letter held down
    // as one more with every repeat: each a new key version on a real exam. The letter the cell
    // holds changes nothing; held, another letter changes the answer once.
    use support::a11::hold;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let counted = Rc::new(RefCell::new(Counting::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = counted.clone();
    let _shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let changes = || counted.borrow().keys.get();
    let setup = || counted.borrow().demo.exam_setup(&cs211()).expect("a setup");
    let answer = || setup().keys[0].answers[1].clone();
    click(&ui, &tab(&ui, "Setup"));
    // a click gives Q02's version A cell the keyboard (and steps its answer)
    click(&ui, &one(&ui, "Q02 version A key"));
    let (a, n) = (answer(), changes());
    assert!(!a.is_empty(), "the cell holds an answer");
    key(&ui, &a);
    settle();
    assert_eq!((answer(), changes()), (a.clone(), n), "{a:?} typed again");
    let other = setup()
        .template
        .option_labels
        .into_iter()
        .find(|o| *o != a)
        .expect("another option");
    hold(&ui, &other, 3);
    settle();
    assert_eq!(
        (answer(), changes()),
        (other.clone(), n + 1),
        "{other:?} held"
    );
}

#[test]
fn req_a11_a_held_key_chooses_a_key_sheet_answer_once() {
    // A choice on a key-sheet row took every repeat of a held Space or Enter as a new press,
    // and a choice pressed again is taken back: held a moment too long, the answer ended chosen
    // or not by the number of repeats. Held, the key chooses it, or takes it back, once.
    use shell_slint::backend::{KeyRowStatus, KeySheetRow, KeySheetVersion};
    use support::a11::hold;
    // version A's Q07 reads two marks, A and C, and waits for the instructor's decision
    let rows = vec![KeySheetRow {
        question: 7,
        read: "A+C".into(),
        answer: String::new(),
        status: KeyRowStatus::MultiMark,
        detail: String::new(),
        key_file: None,
        fills: Vec::new(),
        marked: vec![0, 2],
        crop: None,
    }];
    let (ui, _, _shell) = hooked(Hooked {
        key_sheets: Some((cs211(), true)),
        ks_versions: vec![KeySheetVersion {
            version: "A".into(),
            form: 0,
            sheets: Vec::new(),
            rows,
            open: 1,
            confirmed: None,
        }],
        ..Hooked::default()
    });
    click(&ui, &tab(&ui, "Setup"));
    let chosen = || one(&ui, "Q07 version A answer A").accessible_checked();
    click(&ui, &one(&ui, "Q07 version A answer A"));
    assert_eq!(chosen(), Some(true), "clicked");
    hold(&ui, " ", 3);
    assert_eq!(chosen(), Some(false), "Space held");
    hold(&ui, &char::from(Key::Return).to_string(), 3);
    assert_eq!(chosen(), Some(true), "Enter held");
}

#[test]
fn req_a11_enter_held_on_a_tile_opens_only_the_sheet_pressed() {
    // A tile took every repeat of a held Enter as a new press, and the Scan screen refreshes
    // twice a second during a run: a repeat after a refresh opened the sheet that had moved
    // into the tile, which nobody had chosen. Held, Enter opens the tile's sheet once.
    let (ui, b, shell) = hooked(Hooked::default());
    click(&ui, &tab(&ui, "Scan"));
    let sc = ui.global::<ScanVM>();
    let thumbs = sc.get_thumbs();
    let n = thumbs.row_count();
    // a tile of the first row (always shown), with no review code, to which the job's
    // reversal brings another sheet
    let (i, t) = (0..10)
        .filter_map(|i| thumbs.row_data(i).map(|t| (i, t)))
        .find(|(i, t)| t.code.is_empty() && n - 1 - i != *i)
        .expect("a tile without a code");
    let said = || ui.global::<App>().get_message().to_string();
    // clicked, it names its sheet on the status line and has the keyboard
    click(&ui, &one(&ui, &t.label));
    assert!(
        said().starts_with(&format!("Sheet {}:", t.serial)),
        "{}",
        said()
    );
    // Enter goes down, the job reorders the tiles, and the system repeats the key
    let enter = char::from(Key::Return).to_string();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: enter.clone().into(),
    });
    settle();
    b.borrow_mut().reorders = true;
    assert!(shell.pump(), "the job reorders the tiles");
    assert_ne!(
        sc.get_thumbs().row_data(i).expect("a tile").serial,
        t.serial,
        "another sheet is in the tile"
    );
    for _ in 0..3 {
        ui.window().dispatch_event(WindowEvent::KeyPressRepeated {
            text: enter.clone().into(),
        });
        settle();
    }
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: enter.into() });
    assert_eq!(ui.global::<App>().get_page(), Page::Scan, "Enter held");
    assert!(
        said().starts_with(&format!("Sheet {}:", t.serial)),
        "Enter held: {}",
        said()
    );
}

#[test]
fn req_a11_a_held_key_presses_a_code_once() {
    // A code beside the tiles took every repeat of a held Enter or Space as a new press, as
    // the shared buttons did. Opening a code leaves Scan, and the screen it opens takes the
    // repeats: a stand-in that stays on Scan counts the presses here.
    use support::a11::hold;
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Scan"));
    let sc = ui.global::<ScanVM>();
    let presses = Rc::new(std::cell::Cell::new(0));
    let p = presses.clone();
    sc.on_open_code(move |_| p.set(p.get() + 1));
    let first = sc.get_codes().row_data(0).expect("a code");
    click(
        ui,
        &one(
            ui,
            &format!("{} {}, {} open", first.code, first.title, first.count),
        ),
    );
    assert_eq!(presses.get(), 1, "clicked");
    for k in [char::from(Key::Return).to_string(), " ".to_string()] {
        let n = presses.get();
        hold(ui, &k, 3);
        assert_eq!(presses.get(), n + 1, "{k:?} held");
    }
}

// ------------------------------------------------------------------- shadows, columns, ends

/// The bars' pixels a floating surface's shadow could reach (shadow-2 blurs 24 px) and nothing
/// else changes: the top bar's lowest 6 rows (2 px below its buttons' focus rings, as an opening
/// bar takes the focus ring off a button), the status bar's top 8 rows (its text lies lower) and
/// the nav rail's right 8 columns, in a `w` × `h` frame whose nav rail is `rail` wide and whose
/// top and status bars are `top` and `status` high. Names each bar where `shown` differs from
/// `closed`, and by how many pixels.
fn shadow_on_the_bars(
    closed: &[slint::Rgb8Pixel],
    shown: &[slint::Rgb8Pixel],
    (w, h): (usize, usize),
    (rail, top, status): (usize, usize, usize),
) -> Vec<String> {
    [
        ("top bar", rail..w, top - 6..top),
        ("status bar", rail..w, h - status..h - status + 8),
        ("nav rail", rail - 8..rail, top..h - status),
    ]
    .into_iter()
    .filter_map(|(bar, xs, ys)| {
        let n = ys
            .flat_map(|y| xs.clone().map(move |x| y * w + x))
            .filter(|&i| closed[i] != shown[i])
            .count();
        (n > 0).then(|| format!("{bar}: {n} px"))
    })
    .collect()
}

/// Opens each floating surface of the demo in turn, in a `width` × `height` window drawn by the
/// software renderer, and lists the bars its shadow darkens.
fn shadows_on_the_bars(width: u32, height: u32) -> Vec<String> {
    use shell_slint::ui::RemarkVM;
    let window = screenshot::install_platform().expect("headless platform");
    window.set_size(slint::PhysicalSize::new(width, height));
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let (app, ex, rs, rm, sc) = (
        ui.global::<App>(),
        ui.global::<ExamsVM>(),
        ui.global::<ResultsVM>(),
        ui.global::<RemarkVM>(),
        ui.global::<ScanVM>(),
    );
    type Surface<'a> = (&'a str, Page, Box<dyn Fn(bool) + 'a>);
    let surfaces: Vec<Surface> = vec![
        (
            "the exam drawer",
            Page::Exams,
            Box::new(|v| ex.set_drawer_open(v)),
        ),
        (
            "the New-exam card",
            Page::Exams,
            Box::new(|v| ex.set_new_open(v)),
        ),
        (
            "the Remark import panel",
            Page::Exams,
            Box::new(|v| {
                ex.set_new_open(v);
                rm.set_new_panel(v);
            }),
        ),
        (
            "the add-scans card",
            Page::Scan,
            Box::new(|v| {
                // the demo adds no scans
                sc.set_can_add(true);
                sc.set_add_open(v);
            }),
        ),
        (
            "the cancel bar",
            Page::Scan,
            Box::new(|v| {
                // as if a run were going
                sc.set_can_cancel(true);
                sc.set_cancel_confirm(v);
            }),
        ),
        (
            "the export card",
            Page::Results,
            Box::new(|v| rs.set_export_open(v)),
        ),
        (
            "the release bar",
            Page::Results,
            Box::new(|v| rs.set_release_open(v)),
        ),
        (
            "the compare bar",
            Page::Results,
            Box::new(|v| rm.set_cmp_bar(v)),
        ),
        (
            "a run's notice",
            Page::Exams,
            Box::new(|v| {
                app.set_notice_title("Graded 24 sheets".into());
                app.set_notice_text("Every sheet was read; 3 answers wait for review.".into());
                app.set_notice_open(v);
            }),
        ),
    ];
    let frame = (width as usize, height as usize);
    let theme = ui.global::<Theme>();
    let bars = (
        theme.get_nav_rail_width() as usize,
        theme.get_top_bar_height() as usize,
        theme.get_status_bar_height() as usize,
    );
    let mut found = Vec::new();
    for (name, page, open) in &surfaces {
        shell.navigate(*page);
        open(false);
        let closed = screenshot::capture(&window);
        open(true);
        let shown = screenshot::capture(&window);
        open(false);
        assert!(
            closed != shown,
            "{name} shows in a {width} × {height} window"
        );
        found.extend(
            shadow_on_the_bars(&closed, &shown, frame, bars)
                .into_iter()
                .map(|bar| format!("{name} at {width} × {height}: {bar}")),
        );
    }
    found
}

#[test]
fn req_a11_floating_surfaces_cast_no_shadow_on_the_bars() {
    // Slint 1.19's software renderer draws the shadows the floating cards, the Exams drawer and
    // a run's notice declare. Each screen draws its top bar and status bar before its cards, so
    // the shadows darkened both bars and the nav rail until the cards were clipped to the band
    // between the bars: opening one leaves the bars as they were.
    let found = shadows_on_the_bars(screenshot::WIDTH, screenshot::HEIGHT);
    assert!(
        found.is_empty(),
        "shadows on the bars:\n{}",
        found.join("\n")
    );
}

#[test]
fn req_a11_floating_surfaces_cast_no_shadow_on_the_bars_of_the_smallest_window() {
    // below 1420 px the drawer floats over the dashboard: another drawer, in the same clip
    let found = shadows_on_the_bars(screenshot::MIN_WIDTH, screenshot::MIN_HEIGHT);
    assert!(
        found.is_empty(),
        "shadows on the bars:\n{}",
        found.join("\n")
    );
}

#[test]
fn req_a11_outcomes_columns_hold_their_widest_texts() {
    // The B1 table's PLO header carries the Arabic subtitle رمز مخرج البرنامج, 76.1 px wide in
    // IBM Plex Sans Arabic at 12 px. A 96 px column left its text 72 px, so it was elided in
    // the middle of a word; the column is 12 px wider now and the target column gave them up.
    // Each text box holds its column's widest text (measured in the app's fonts): the subtitle,
    // and the demo's target "70 % of students ≥ 60 %" (133 px), on one line.
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Outcomes);
    for (text, natural) in [
        ("رمز مخرج البرنامج", 76.1_f32),
        ("70 % of students ≥ 60 %", 133.0),
    ] {
        let boxes = by_label(ui, text);
        assert!(!boxes.is_empty(), "{text} shows");
        for b in boxes {
            let width = b.size().width;
            assert!(
                width >= natural.ceil(),
                "{text}: a {width} px box for {natural} px of text"
            );
        }
    }
}

/// Outcomes' μ and π figures show whole beside their bars at 1440 × 900 and 1280 × 800. The
/// longest, "π 100 %", is seven glyphs of IBM Plex Mono at 12 px, 50.4 px; their place was 40
/// px, which a figure written with a space before its percent sign outgrew ("μ 74 %", 43 px),
/// cut at its left.
#[test]
fn req_a11_outcomes_figures_show_whole_beside_their_bars() {
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Outcomes);
    let clos: Vec<String> = ui
        .global::<OutcomesVM>()
        .get_clos()
        .iter()
        .map(|c| c.code.to_string())
        .collect();
    assert!(!clos.is_empty());
    let mut cut = Vec::new();
    for (w, ht) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        for code in &clos {
            for bar in [
                format!("{code} average"),
                format!("{code} share at or above threshold"),
            ] {
                let meter = one(ui, &bar);
                let figure = meter
                    .query_descendants()
                    .match_type_name("Text")
                    .find_first()
                    .expect("the bar's figure");
                let (m, f) = (meter.absolute_position(), figure.absolute_position());
                let (right, end) = (m.x + meter.size().width, f.x + figure.size().width);
                if figure.size().width < 50.4 || end > right + 0.5 {
                    cut.push(format!(
                        "{w} × {ht}: {bar} has a {} px place for its figure, ending at {end} \
                         in a bar that ends at {right}",
                        figure.size().width
                    ));
                }
            }
        }
    }
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

#[test]
fn req_a11_the_parallel_run_list_ends_in_a_fade() {
    // The parallel run's Identity card ends its list wherever the card's height runs out, often
    // inside an entry: at 1280 × 800 a cut-off heading showed as a 2 px strip. The list's last
    // 16 px fade into the card, the lowest 4 wholly, and its entries keep out of the scroll bar's
    // lane, where the fade stops, so wherever it is scrolled no line shows in its last rows; its
    // bottom padding lets the last entry scroll clear of the fade.
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    use shell_slint::ui::{CmpLine, RemarkVM, Tone};
    use slint::{ModelRc, VecModel};
    let window = screenshot::install_platform().expect("headless platform");
    window.set_size(slint::PhysicalSize::new(MIN_WIDTH, MIN_HEIGHT));
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.navigate(Page::Results);
    // the demo compares with no Remark export: the view gets the lines a comparison writes
    let line = |i: usize| CmpLine {
        title: format!("booklet {i:04} with no row in Remark").into(),
        detail: format!(
            "Booklet {i:04} (scan-{i:03}.jpg page 1) · ours •••••••{i:03} · Remark no row - no \
             Remark row with this ID, and none whose answers match"
        )
        .into(),
        tone: Tone::Warning,
    };
    let rm = ui.global::<RemarkVM>();
    rm.set_identity(ModelRc::new(VecModel::from(
        (1..=12).map(line).collect::<Vec<_>>(),
    )));
    rm.set_cmp_key_sheets(ModelRc::new(VecModel::from(vec![line(13)])));
    rm.set_cmp_open(true);
    screenshot::capture(&window);
    let entries = || {
        ElementQuery::from_root(&ui)
            .match_descendants()
            .find_all()
            .into_iter()
            .filter(|e| {
                e.accessible_label().is_some_and(|l| {
                    ["Identity difference: ", "Total: ", "Key sheets: "]
                        .iter()
                        .any(|k| l.starts_with(k))
                })
            })
            .collect::<Vec<_>>()
    };
    let first = || entries()[0].absolute_position().y;
    // the list: the innermost scroll view that holds the first entry
    let top = entries()[0].absolute_position();
    let list = ElementHandle::find_by_element_type_name(&ui, "ScrollView")
        .filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            (p.x..p.x + s.width).contains(&(top.x + 1.0))
                && (p.y..p.y + s.height).contains(&(top.y + 1.0))
        })
        .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
        .expect("the parallel run's list");
    let (p, s) = (list.absolute_position(), list.size());
    let bottom = p.y + s.height;
    let wheel = |dy: f32| {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(p.x + s.width / 2.0, p.y + s.height / 2.0),
            delta_x: 0.0,
            delta_y: dy,
        })
    };
    // a pixel at a time through more than one entry: the list's lowest 3 rows keep the card's
    // colour across the list's whole width, the scroll bar's lane too; the colour is taken in
    // the card's 16 px inset below the list
    let w = MIN_WIDTH as usize;
    let (x0, x1) = (p.x.ceil() as usize, (p.x + s.width).floor() as usize);
    let rows = bottom.floor() as usize - 3..bottom.floor() as usize;
    let inset = (bottom + 8.0) as usize * w + (p.x + s.width / 2.0) as usize;
    let surface = ui.global::<Theme>().get_surface();
    let start = first();
    let mut shown = Vec::new();
    for step in 0..48 {
        let px = screenshot::capture(&window);
        let card = px[inset];
        assert_eq!(
            (card.r, card.g, card.b),
            (surface.red(), surface.green(), surface.blue()),
            "the card's inset below the list is the card's colour"
        );
        let ink = rows
            .clone()
            .flat_map(|y| (x0..x1).map(move |x| y * w + x))
            .filter(|&i| px[i] != card)
            .count();
        if ink > 0 {
            shown.push(format!("scrolled {step} px: {ink} px"));
        }
        wheel(-1.0);
    }
    screenshot::capture(&window);
    assert_eq!(start - first(), 48.0, "the list scrolls a pixel at a time");
    assert!(
        shown.is_empty(),
        "a line shows in the list's last rows:\n{}",
        shown.join("\n")
    );
    // at its end, the last entry ends above the fade
    for _ in 0..60 {
        wheel(-40.0);
    }
    screenshot::capture(&window);
    let end = entries()
        .iter()
        .map(|e| e.absolute_position().y + e.size().height)
        .fold(f32::MIN, f32::max);
    assert!(
        end <= bottom - 16.0 + 0.5,
        "the last entry ends at {end}, in the fade above {bottom}"
    );
}

/// At 1280 × 800 the Scan screen's Activity log holds a few of a long run's lines and scrolls to
/// the last one, the run's first (its warnings, or why it stopped), long lines wrapped: the log
/// clipped what did not fit, out of reach. Scrolled to its end, the last line ends 16 px above
/// the log's bottom, whose lowest 4 rows keep the log's colour.
#[test]
fn req_a11_the_scan_activity_log_scrolls_to_its_last_line() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    use slint::{ModelRc, SharedString, VecModel};
    let window = screenshot::install_platform().expect("headless platform");
    window.set_size(slint::PhysicalSize::new(MIN_WIDTH, MIN_HEIGHT));
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.navigate(Page::Scan);
    // newest first, so the run's first line comes last; every fifth line is a long one
    let line = |i: usize| {
        let what = if i.is_multiple_of(5) {
            format!(
                "saved …/exams of the first term/section {i:02}/project.omrproj, with every \
                 export file beside it"
            )
        } else {
            format!("step {i:02} of the run")
        };
        SharedString::from(format!("2026-12-01 10:{i:02} UTC · {what}"))
    };
    let lines: Vec<SharedString> = (1..=30).rev().map(line).collect();
    ui.global::<ScanVM>()
        .set_activity(ModelRc::new(VecModel::from(lines)));
    let px = screenshot::capture(&window);
    let drawn = |i: usize| {
        ElementHandle::find_by_accessible_label(&ui, &line(i))
            .next()
            .map(|e| (e.absolute_position(), e.size()))
    };
    // the log's box, from its colour: down, up and left of the newest line's start (the fade at
    // its foot draws that colour over itself, rounded a unit off)
    let sunken = ui.global::<Theme>().get_surface_sunken();
    let w = MIN_WIDTH as usize;
    let is_sunken = |x: usize, y: usize| {
        let c = px[y * w + x];
        c.r.abs_diff(sunken.red()) <= 2
            && c.g.abs_diff(sunken.green()) <= 2
            && c.b.abs_diff(sunken.blue()) <= 2
    };
    let (p, s) = drawn(30).expect("the newest line is drawn");
    let (x, y) = (p.x as usize - 4, p.y as usize);
    assert!(is_sunken(x, y), "the newest line lies in the log");
    let top = (0..y)
        .rev()
        .find(|&y| !is_sunken(x, y))
        .expect("the log's top")
        + 1;
    let bottom = (y..MIN_HEIGHT as usize)
        .find(|&y| !is_sunken(x, y))
        .expect("the log's bottom");
    for _ in 0..40 {
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(p.x + 40.0, (top + bottom) as f32 / 2.0),
            delta_x: 0.0,
            delta_y: -40.0,
        });
    }
    let px = screenshot::capture(&window);
    let (q, t) = drawn(1).expect("the run's first line is drawn");
    let (y0, y1) = (q.y, q.y + t.height);
    assert!(
        y0 >= top as f32 && y1 <= bottom as f32 - 16.0 + 0.5,
        "the run's first line lies at {y0}..{y1}, not inside the log's {top}..{bottom} and 16 px \
         above its bottom"
    );
    // across the lines' width, the lowest 4 rows hold no ink
    let ink = (bottom - 4..bottom)
        .flat_map(|y| (p.x as usize..(p.x + s.width) as usize).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            (px[y * w + x].r, px[y * w + x].g, px[y * w + x].b)
                != (sunken.red(), sunken.green(), sunken.blue())
        })
        .count();
    assert_eq!(ink, 0, "the log's lowest 4 rows keep its colour");
}

/// At 1280 × 800 the Results screen's score histogram ends inside its card's 16 px inset, above
/// the status bar, and its last tick ("100") ends inside the chart: the chart kept a fixed height
/// and was drawn over the status bar, its last tick past its right edge.
#[test]
fn req_a11_the_score_histogram_fits_its_card_at_1280() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    settle();
    let charts = with_prefix(ui, "Score histogram, ");
    assert_eq!(
        charts.len(),
        1,
        "{}",
        support::a11::near(ui, "Score histogram")
    );
    let (p, s) = (charts[0].1.absolute_position(), charts[0].1.size());
    let (right, bottom) = (p.x + s.width, p.y + s.height);
    // its card: the smallest one that holds the chart's top left corner
    let card = ElementHandle::find_by_element_type_name(ui, "Card")
        .filter(|c| {
            let (cp, cs) = (c.absolute_position(), c.size());
            (cp.x..cp.x + cs.width).contains(&(p.x + 1.0))
                && (cp.y..cp.y + cs.height).contains(&(p.y + 1.0))
        })
        .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
        .expect("the chart's card");
    let card_bottom = card.absolute_position().y + card.size().height;
    let bar = ElementHandle::find_by_element_type_name(ui, "StatusBar")
        .map(|b| b.absolute_position().y)
        .fold(f32::MAX, f32::min);
    assert!(
        bottom <= card_bottom - 16.0 + 0.5 && bottom <= bar + 0.5,
        "the chart ends at {bottom}: its card ends at {card_bottom}, the status bar starts at {bar}"
    );
    let ticks: Vec<_> = by_label(ui, "100")
        .into_iter()
        .filter(|t| {
            let q = t.absolute_position();
            (p.y..bottom).contains(&q.y) && (p.x - 24.0..right + 24.0).contains(&q.x)
        })
        .collect();
    assert_eq!(ticks.len(), 1, "the chart's last tick");
    let end = ticks[0].absolute_position().x + ticks[0].size().width;
    assert!(
        end <= right + 0.5,
        "the last tick ends at {end}, past the chart's right edge {right}"
    );
}

/// The boxes (x, y, width, height) of the texts drawn inside `e`'s box, whether a screen reader
/// reads them or not (a tile's caption, a field's placeholder, a field's label), top to bottom.
fn texts_inside(ui: &AppWindow, e: &ElementHandle) -> Vec<(f32, f32, f32, f32)> {
    settle();
    let (p, s) = (e.absolute_position(), e.size());
    let mut v: Vec<_> = ElementHandle::find_by_element_type_name(ui, "Text")
        .map(|t| {
            let (q, z) = (t.absolute_position(), t.size());
            (q.x, q.y, z.width, z.height)
        })
        .filter(|&(x, y, w, h)| {
            x >= p.x - 0.5
                && x + w <= p.x + s.width + 0.5
                && y >= p.y - 0.5
                && y + h <= p.y + s.height + 0.5
        })
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

/// At 1280 × 800 the parallel run's six count tiles share their row alike and show their
/// captions whole, wrapped where a tile is too narrow for one line: each tile took the width its
/// one-line caption asked for, and a caption longer than its tile was cut off.
#[test]
fn req_a11_the_parallel_run_tiles_share_their_row_and_show_their_captions_whole() {
    use shell_slint::ui::{CmpTile, RemarkVM, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    settle();
    // the captions a comparison writes, with a synthetic run's counts, and each one's width on
    // one line in the app's font (IBM Plex Sans at 12 px, 15.6 px a line)
    let tiles = [
        (
            "BOOKLETS PAIRED",
            "60/60",
            "ID 57 · partial 2 · answers 1",
            149.0_f32,
        ),
        (
            "QUESTIONS EQUAL",
            "2388",
            "of 2400 · 12 pending, same",
            148.0,
        ),
        (
            "TO ADJUDICATE",
            "3",
            "3 settled · 2 pending · 1 held in Review",
            208.0,
        ),
        (
            "TOTALS EQUAL",
            "55/60",
            "this exam's grades · provisional 55/60 if resolved",
            263.2,
        ),
        ("IDENTITY", "2", "differences to check", 108.8),
        ("KEY SHEETS", "1", "graded as students", 102.7),
    ];
    let rm = ui.global::<RemarkVM>();
    rm.set_cmp_tiles(ModelRc::new(VecModel::from(
        tiles
            .iter()
            .map(|&(label, value, caption, _)| CmpTile {
                label: label.into(),
                value: value.into(),
                caption: caption.into(),
                tone: Tone::Neutral,
            })
            .collect::<Vec<_>>(),
    )));
    rm.set_cmp_refused(false);
    rm.set_cmp_open(true);
    let mut widths = Vec::new();
    for (label, value, caption, natural) in tiles {
        let tile = one(ui, &format!("{label}: {value}, {caption}"));
        widths.push(tile.size().width);
        // the caption is the tile's lowest text
        let &(_, _, w, ht) = texts_inside(ui, &tile).last().expect("the caption");
        let lines = (natural / w).ceil();
        assert!(
            ht >= lines * 15.6 - 0.5,
            "{label}: {natural} px of caption in a {w} × {ht} box"
        );
    }
    let (lo, hi) = widths
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &w| (lo.min(w), hi.max(w)));
    assert!(hi - lo <= 1.0, "the tiles' widths: {widths:?}");
}

/// At 1280 × 800 the Scan screen's tiles show their captions whole, wrapped where a tile is too
/// narrow for one line: a stored batch says what became of the pages it found, a run that stopped
/// on an error says where to read why, and the tiles beside them, made narrower by theirs, keep
/// their own. They were cut off with an ellipsis.
#[test]
fn req_a11_the_scan_tiles_show_their_captions_whole_at_1280() {
    use shell_slint::ui::{KV, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.select_exam(&ExamId(MATH101.into()));
    h.shell.navigate(Page::Scan);
    settle();
    let sc = ui.global::<ScanVM>();
    // the longest captions the Scan screen writes (a stored batch's pages, a run that failed),
    // with a synthetic exam's counts: each tile's label, value, unit and caption
    let tiles = [
        (
            "PAGES",
            "1,250",
            "",
            "of 1,672\u{a0}found · 418\u{a0}blank, 3\u{a0}refused, 1\u{a0}duplicate",
        ),
        (
            "AUTO-ACCEPTED",
            "99.4",
            "%",
            "questions · AR\u{a0}0.6\u{a0}%",
        ),
        ("FIRST RESULT", "1.7", "s", "target <\u{a0}3\u{a0}s"),
        (
            "REMAINING",
            "–",
            "",
            "the run failed: the log below says why",
        ),
    ];
    // each caption's width on one line: a pipeline stage's name is drawn as wide as its text,
    // in the captions' font and size
    sc.set_stages(ModelRc::new(VecModel::from(
        tiles
            .iter()
            .map(|&(.., caption)| KV {
                label: caption.into(),
                value: "1".into(),
                tone: Tone::Neutral,
            })
            .collect::<Vec<_>>(),
    )));
    let natural: Vec<f32> = tiles
        .iter()
        .map(|&(.., caption)| one(ui, caption).size().width)
        .collect();
    sc.set_pages_value(tiles[0].1.into());
    sc.set_pages_caption(tiles[0].3.into());
    sc.set_auto_value(tiles[1].1.into());
    sc.set_auto_caption(tiles[1].3.into());
    sc.set_first_value(tiles[2].1.into());
    sc.set_first_caption(tiles[2].3.into());
    sc.set_remaining_value(tiles[3].1.into());
    sc.set_remaining_caption(tiles[3].3.into());
    for (&(label, value, unit, caption), natural) in tiles.iter().zip(natural) {
        let shown = if unit.is_empty() {
            format!("{label}: {value}, {caption}")
        } else {
            format!("{label}: {value} {unit}, {caption}")
        };
        let tile = one(ui, &shown);
        // the label, the value, its unit and, lowest, the caption, each inside the tile
        let texts = texts_inside(ui, &tile);
        let count = if unit.is_empty() { 3 } else { 4 };
        assert_eq!(texts.len(), count, "{label}: {texts:?}");
        let &(_, _, w, ht) = texts.last().expect("the caption");
        let lines = (natural / w).ceil();
        assert!(
            ht >= lines * 15.6 - 0.5,
            "{label}: {natural} px of caption in a {w} × {ht} box"
        );
    }
}

/// At 1280 × 800 the Exams search field shows its placeholder whole: "Search exams and
/// courses", 155.2 px in the app's font at 13 px, had 120 px of a 220 px field.
#[test]
fn req_a11_the_exams_search_field_shows_its_placeholder_whole_at_1280() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Exams);
    settle();
    let field = one(ui, "Search exams and courses");
    // the placeholder's box is the field's widest text (the other is its key hint)
    let room = texts_inside(ui, &field)
        .iter()
        .map(|t| t.2)
        .fold(0.0_f32, f32::max);
    assert!(
        room >= 155.2_f32.ceil(),
        "a {room} px box for 155.2 px of placeholder in a {} px field",
        field.size().width
    );
}

/// At 1280 × 800, Browse… beside each, the New-exam form's file fields show their placeholders
/// whole and say beside their labels, and to a screen reader, which of them are optional or
/// recommended: "(optional)" at the end of a placeholder was cut off with it, and the key
/// sheets' field, beside a field with a longer label, left 141 px for 146 px of placeholder.
#[test]
fn req_a11_new_exam_file_fields_show_their_placeholders_whole_at_1280() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Exams);
    ui.global::<App>().set_can_browse(true);
    let ex = ui.global::<ExamsVM>();
    ex.set_new_open(true);
    // nothing proposed yet (the demo proposes a key file, shown in its place)
    ex.set_h_key(Default::default());
    ex.set_h_key_sheets(Default::default());
    settle();
    // each placeholder's width on one line in the app's font (IBM Plex Sans at 13 px)
    for (label, hint, placeholder, natural) in [
        ("Answer key file", "optional", "key.csv", 42.0_f32),
        ("Key sheets", "optional", "your filled answer sheets", 145.5),
        ("Roster file", "recommended", "roster.csv or .xlsx", 100.6),
        ("CLO mapping file", "optional", "clo.csv", 39.6),
    ] {
        let field = one(ui, label);
        one(ui, &format!("Browse for {label}"));
        assert_eq!(
            field.accessible_placeholder_text().unwrap_or_default(),
            placeholder,
            "{label}: the placeholder, with {hint:?} beside the label"
        );
        assert_eq!(
            field.accessible_description().unwrap_or_default(),
            hint,
            "{label}"
        );
        // the placeholder's box: the field less its 8 px margins
        let room = field.size().width - 16.0;
        assert!(
            room >= natural.ceil(),
            "{label}: a {room} px box for {natural} px of placeholder"
        );
        // the label's row ends 2 px above the field: the label at the field's left, then the
        // hint 4 px after it (the dashboard's texts lie under the form, a little higher)
        let p = field.absolute_position();
        let on_the_row = |x: f32| {
            ElementHandle::find_by_element_type_name(ui, "Text")
                .map(|t| (t.absolute_position(), t.size()))
                .find(|(q, z)| (q.x - x).abs() < 0.5 && (q.y + z.height - (p.y - 2.0)).abs() < 1.0)
        };
        let (q, z) = on_the_row(p.x).expect("the label above the field");
        assert!(
            on_the_row(q.x + z.width + 4.0).is_some(),
            "{label}: {hint:?} beside the label"
        );
    }
}

/// At 1280 × 800, Browse… beside them, the parallel run's fields show their placeholders whole.
/// The Compare bar's field names Remark's exports, and a line under it says what else it takes
/// (the only place that names the columns of the handwritten student numbers); its placeholder
/// was 951 px in a field of about 740. The report's folder keeps room for its placeholder
/// (181 px, in about 132), Save report on a row of its own.
#[test]
fn req_a11_the_parallel_run_fields_show_their_placeholders_whole_at_1280() {
    use shell_slint::ui::RemarkVM;
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    ui.global::<App>().set_can_browse(true);
    let rm = ui.global::<RemarkVM>();
    rm.set_cmp_bar(true);
    settle();
    // in the app's font (IBM Plex Sans at 13 px), 218 px on one line
    let field = one(ui, "Remark workbooks to compare");
    one(ui, "Browse for Remark workbooks to compare");
    assert_eq!(
        field.accessible_placeholder_text().unwrap_or_default(),
        "Remark's graded Excel exports (.xlsx)"
    );
    let room = field.size().width - 16.0;
    assert!(room >= 218.0, "a {room} px box for 218 px of placeholder");
    let more = one(
        ui,
        "You can add a .csv of handwritten student numbers (columns: file, page, student_id). \
         Separate several files with ;",
    );
    let (p, s) = (field.absolute_position(), field.size());
    let (q, z) = (more.absolute_position(), more.size());
    assert!(
        q.y >= p.y + s.height && q.x + z.width <= 1280.0,
        "the line under the field: {q:?} {z:?}"
    );
    rm.set_cmp_bar(false);
    rm.set_cmp_refused(false);
    rm.set_cmp_open(true);
    settle();
    let folder = one(ui, "Report folder");
    one(ui, "Browse for Report folder");
    let room = folder.size().width - 16.0;
    assert!(
        room >= 180.6_f32.ceil(),
        "a {room} px box for 180.6 px of placeholder"
    );
    let save = one(ui, "Save report");
    let (p, s) = (folder.absolute_position(), folder.size());
    assert!(
        save.absolute_position().y >= p.y + s.height,
        "Save report on a row of its own, under the folder's field"
    );
}

/// At 1280 × 800 the exam drawer wraps a long exam title, English and Arabic, inside the drawer:
/// neither wrapped nor ended in an ellipsis, so their ends were lost.
#[test]
fn req_a11_the_exam_drawer_wraps_a_long_title() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Exams);
    let ex = ui.global::<ExamsVM>();
    assert!(
        ex.get_drawer_open(),
        "the drawer of the current exam is open"
    );
    let mut d = ex.get_drawer();
    d.title = "Introduction to Programming for Engineering and Applied Sciences, Section 3, \
               Midterm Examination of the First Term"
        .into();
    d.title_ar = "مقدمة في البرمجة لطلاب كليات الهندسة والعلوم التطبيقية، الشعبة الثالثة، اختبار \
                  منتصف الفصل الدراسي الأول"
        .into();
    ex.set_drawer(d.clone());
    let close = one(ui, "Close details (Esc)");
    let right = close.absolute_position().x + close.size().width;
    // a line of IBM Plex Sans at 14 px, of IBM Plex Sans Arabic at 13 px
    for (title, line) in [
        (d.title.to_string(), 18.2_f32),
        (d.title_ar.to_string(), 19.5),
    ] {
        let t = one(ui, &title);
        let (p, s) = (t.absolute_position(), t.size());
        assert!(
            s.height >= 2.0 * line - 0.5 && p.x + s.width <= right + 0.5,
            "{title}: a {} × {} box at x {}, the drawer ends at {right}",
            s.width,
            s.height,
            p.x
        );
    }
}

/// The exam drawer's coverage ring holds its share inside the ring with room to spare, every
/// item mapped too: "100 %", five glyphs of IBM Plex Mono at 11 px (33 px), ran into the ring of
/// a 32 px hole. Read on a drawn frame: a path is fitted into its size less its stroke, so a ring
/// can be drawn smaller than its markup says.
#[test]
fn req_a11_the_coverage_ring_holds_its_share_inside_the_ring() {
    let st = support::stage::stage(screenshot::WIDTH, screenshot::HEIGHT, false);
    let ui = &st.ui;
    let ex = ui.global::<ExamsVM>();
    assert!(
        ex.get_drawer_open(),
        "the drawer of the current exam is open"
    );
    let mut d = ex.get_drawer();
    d.mapped = d.total;
    ex.set_drawer(d);
    let share = one(ui, "100 %");
    let ring = ElementHandle::find_by_element_type_name(ui, "CoverageRing")
        .next()
        .expect("the coverage ring");
    let frame = st.frame();
    let (r, s) = (ring.absolute_position(), share.absolute_position());
    let (left, right) = (s.x, s.x + share.size().width);
    let paper = frame.at(r.x + ring.size().width / 2.0, r.y + 9.0);
    for x in [left - 1.0, right + 1.0] {
        let c = frame.at(x, s.y + share.size().height / 2.0);
        assert!(
            c.0.abs_diff(paper.0) <= 40 && c.1.abs_diff(paper.1) <= 40,
            "\"100 %\" from x {left} to {right}: the ring is drawn at x {x}, {c:?} on {paper:?}"
        );
    }
}

/// At 1280 × 800 the Remark import's card in Setup shows the workbooks' file names and its
/// facts whole, wrapped: both were cut off at one line.
#[test]
fn req_a11_the_remark_import_card_wraps_its_files_and_facts() {
    use shell_slint::ui::{KV, RemarkVM, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Setup);
    settle();
    let files = "section-01-advanced-grade-report.xlsx · section-02-advanced-grade-report.xlsx · \
                 section-03-advanced-grade-report.xlsx · section-04-advanced-grade-report.xlsx";
    let fact = "1 point per question in versions A and B, 2 points for questions 41 to 50 in \
                version B, checked against every Remark total";
    let rm = ui.global::<RemarkVM>();
    rm.set_context(2);
    rm.set_has(true);
    rm.set_refused(false);
    rm.set_title("Remark import · 4 workbook(s) · versions A, B · 50 questions".into());
    rm.set_files(files.into());
    rm.set_facts(ModelRc::new(VecModel::from(vec![KV {
        label: "Points given".into(),
        value: fact.into(),
        tone: Tone::Accent,
    }])));
    rm.set_setup_open(true);
    // a line of IBM Plex Mono at 11 px, of IBM Plex Sans at 13 px
    for (text, line) in [(files, 14.3_f32), (fact, 16.9)] {
        let t = one(ui, text);
        let ht = t.size().height;
        assert!(ht >= 2.0 * line - 0.5, "{text}: one line, {ht} px high");
    }
}

/// The ink of the last line of the text `v` on a drawn frame, whose colours `at` reads: the left
/// and right edges of what differs by more than 40 on a channel from the colour 4 px left of `v`
/// beside that line, in the band from 16 px to 2 px above `v`'s foot.
fn last_line_ink(at: impl Fn(f32, f32) -> support::stage::Rgb, v: &ElementHandle) -> (f32, f32) {
    settle();
    let (p, s) = (v.absolute_position(), v.size());
    let foot = p.y + s.height;
    let paper = at(p.x - 4.0, foot - 9.0);
    let inked = |x: i32| {
        ((foot - 16.0) as i32..(foot - 2.0) as i32).any(|y| {
            let c = at(x as f32, y as f32);
            c.0.abs_diff(paper.0) > 40 || c.1.abs_diff(paper.1) > 40 || c.2.abs_diff(paper.2) > 40
        })
    };
    let columns = p.x.floor() as i32..(p.x + s.width).ceil() as i32;
    let (Some(left), Some(right)) = (
        columns.clone().find(|&x| inked(x)),
        columns.rev().find(|&x| inked(x)),
    ) else {
        panic!(
            "{:?}: no ink in its last line",
            v.accessible_label().unwrap_or_default().as_str()
        );
    };
    (left as f32, right as f32 + 1.0)
}

/// A value too long for its line wraps, and its lines kept the right edge of the values around
/// it: each line started at another place, and a last word alone at the right read as a value of
/// its own (Setup's template at 1440 × 900: "page" under "None on the form: the bubble grid
/// places the"). A value that wraps starts its lines at its left edge, as a paragraph does, and
/// one that fits keeps the right edge. So does a folder's path in About Mizan at 1280 × 800.
#[test]
fn req_a11_a_wrapped_value_starts_its_lines_at_its_left_edge() {
    use shell_slint::screenshot::{HEIGHT, MIN_HEIGHT, MIN_WIDTH, WIDTH};
    let st = support::stage::stage(WIDTH, HEIGHT, false);
    let ui = &st.ui;
    click(ui, &tab(ui, "Setup"));
    let wrapped = one(ui, "None on the form: the bubble grid places the page");
    assert!(
        wrapped.size().height > 30.0,
        "the page identity on one line, {} px high",
        wrapped.size().height
    );
    let frame = st.frame();
    let left = wrapped.absolute_position().x;
    let (start, _) = last_line_ink(|x, y| frame.at(x, y), &wrapped);
    assert!(
        start - left <= 3.0,
        "the page identity's last line starts at x {start}, {} px right of its left edge",
        start - left
    );
    // a value that fits on its line keeps the right edge
    let dpi = ui
        .global::<SetupVM>()
        .get_template()
        .iter()
        .find(|kv| kv.label == "Resolution")
        .expect("the template's resolution")
        .value;
    let fits = one(ui, &dpi);
    assert!(
        fits.size().height < 30.0,
        "{dpi}: {} px high",
        fits.size().height
    );
    let right = fits.absolute_position().x + fits.size().width;
    let (_, end) = last_line_ink(|x, y| frame.at(x, y), &fits);
    assert!(
        right - end <= 3.0,
        "{dpi} ends at x {end}, {} px left of its right edge",
        right - end
    );

    // a folder's path, which wraps between its words
    st.resize(MIN_WIDTH, MIN_HEIGHT);
    click(ui, &tab(ui, "Settings"));
    click(ui, &one(ui, "About Mizan…"));
    let folder = "/home/test/Documents/Mizan data for a long folder name/exams of the first term";
    ui.global::<App>().set_data_folder(folder.into());
    let path = one(ui, folder);
    assert!(
        path.size().height > 30.0,
        "the folder on one line, {} px high",
        path.size().height
    );
    let frame = st.frame();
    let left = path.absolute_position().x;
    let (start, _) = last_line_ink(|x, y| frame.at(x, y), &path);
    assert!(
        start - left <= 3.0,
        "the folder's last line starts at x {start}, {} px right of its left edge",
        start - left
    );
}

// ------------------------------------------------------------------- a command's answer

/// A refusal far longer than the status line shows, naming the command refused (synthetic).
fn refusal(what: &str) -> String {
    format!(
        "{what} was refused: the folder D:/Faculty/Assessment/2026-2027/Term 1/CS 213 Data \
         Structures/Quiz 1, sections 01 and 02/exports is kept read-only for this account by \
         the storage policy of the faculty; ask for it to be made writable, or choose another \
         folder, then try again"
    )
}

/// The demo backend whose file commands are each refused at length ([`refusal`]), with the
/// commands offered: the exam's results may be released (the release is the default refusal)
/// and its Blackboard upload written, a key, key sheets, a roster, a CLO file, Remark's
/// workbooks and a later batch may be given.
struct Refusing(DemoBackend);

impl Backend for Refusing {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.0.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.0.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.0.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        let mut p = self.0.batch_progress(exam)?;
        p.append.allowed = true;
        Some(p)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.0.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.0.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.0.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.0.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.0.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        let mut r = self.0.results(exam)?;
        r.release_blocked = None;
        r.blackboard_blocked = None;
        Some(r)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.0.outcomes(exam)
    }
    fn export(&mut self, _: &ExamId) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Writing the exports",
        )))
    }
    fn export_blackboard(
        &mut self,
        _: &ExamId,
        _: Option<&str>,
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "The Blackboard upload",
        )))
    }
    fn can_replace_key(&self, _: &ExamId) -> bool {
        true
    }
    fn replace_key(
        &mut self,
        _: &ExamId,
        _: &std::path::Path,
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Replacing the key",
        )))
    }
    fn replace_clos(
        &mut self,
        _: &ExamId,
        _: &std::path::Path,
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Replacing the CLOs",
        )))
    }
    fn read_key_sheets(
        &mut self,
        _: &ExamId,
        _: &[std::path::PathBuf],
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Reading the key sheets",
        )))
    }
    fn can_import_remark(&self, _: Option<&ExamId>) -> bool {
        true
    }
    fn read_remark_import(
        &mut self,
        _: Option<&ExamId>,
        _: &shell_slint::backend::RemarkRequest,
    ) -> Result<shell_slint::backend::RemarkImportView, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Reading Remark's workbooks",
        )))
    }
    fn compare_remark(
        &mut self,
        _: &ExamId,
        _: &shell_slint::backend::RemarkRequest,
    ) -> Result<shell_slint::backend::ParallelRunView, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "The comparison",
        )))
    }
    fn add_scans(
        &mut self,
        _: &ExamId,
        _: &[std::path::PathBuf],
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Adding the scans",
        )))
    }
    fn can_set_roster(&self, _: &ExamId) -> bool {
        true
    }
    fn set_roster(
        &mut self,
        _: &ExamId,
        _: &std::path::Path,
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(shell_slint::backend::BackendError::Denied(refusal(
            "Adding the roster",
        )))
    }
}

fn refusing() -> (AppWindow, Rc<Shell>) {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let b = Rc::new(RefCell::new(Refusing(DemoBackend::new())));
    let dynamic: Rc<RefCell<dyn Backend>> = b;
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    (ui, shell)
}

/// A line of IBM Plex Sans at 12 px (a bar's line under its buttons).
const LINE_XS: f32 = 15.6;

/// The failure `text` is said whole in its bar: wrapped, never cut to one line.
fn whole_in_bar(ui: &AppWindow, text: &str) {
    let line = said_in_bar(ui, text);
    let ht = line.size().height;
    assert!(ht >= 2.0 * LINE_XS - 0.5, "{text}: one line, {ht} px high");
}

#[test]
fn req_a11_results_say_a_refused_command_whole_in_its_bar() {
    // A refusal showed as one cut-off line in the status bar, far from the button that ran the
    // command, and the Release bar closed before the answer was known.
    let (ui, _shell) = refusing();
    let ui = &ui;
    let rs = ui.global::<ResultsVM>();
    click(ui, &tab(ui, "Results"));
    click(ui, &one(ui, "Export…"));
    click(ui, &one(ui, "Write all exports"));
    whole_in_bar(ui, &refusal("Writing the exports"));
    click(ui, &one(ui, "Write Blackboard CSV"));
    whole_in_bar(ui, &refusal("The Blackboard upload"));
    assert!(rs.get_export_open(), "the bar stays open to try again");
    click(ui, &one(ui, "Release results…"));
    click(ui, &one(ui, "Release"));
    said_in_bar(
        ui,
        "Releasing needs a graded exam: close the demo and start Mizan again to open your exams",
    );
    assert!(rs.get_release_open(), "the bar stays open until released");
    click(ui, &one(ui, "Cancel"));
    click(ui, &one(ui, "Compare with Remark export…"));
    one(ui, "Remark workbooks to compare").set_accessible_value("/remark/cs-211.xlsx");
    click(ui, &one(ui, "Compare"));
    whole_in_bar(ui, &refusal("The comparison"));
    assert!(ui.global::<shell_slint::ui::RemarkVM>().get_cmp_bar());
}

#[test]
fn req_a11_setup_bars_say_a_refused_command_whole_under_their_buttons() {
    // Setup's bars had no place for an error: a wrong file seemed to do nothing, its reason at
    // the far corner of the window. The reason is the field's description too, until the field
    // is typed in again.
    let (ui, _shell) = refusing();
    let ui = &ui;
    let su = ui.global::<SetupVM>();
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Replace key…"));
    one(ui, "Key file").set_accessible_value("/exams/cs-211/key.csv");
    click(ui, &one(ui, "Replace and rescore"));
    let why = refusal("Replacing the key");
    whole_in_bar(ui, &why);
    assert!(su.get_key_open(), "the bar stays open to correct it");
    let field = one(ui, "Key file");
    assert_eq!(field.accessible_description().unwrap_or_default(), why);
    field.set_accessible_value("/exams/cs-211/key-2.csv");
    assert_eq!(
        by_label(ui, &why).len(),
        1,
        "typed again: only the status line says it"
    );
    assert_eq!(field.accessible_description().unwrap_or_default(), "");
    click(ui, &one(ui, "Cancel"));
    click(ui, &one(ui, "Read key from answer sheet…"));
    one(ui, "Key-sheet files").set_accessible_value("/exams/cs-211/key-sheets");
    click(ui, &one(ui, "Read key sheets"));
    let why = refusal("Reading the key sheets");
    whole_in_bar(ui, &why);
    assert!(su.get_ks_bar_open());
    assert_eq!(
        one(ui, "Key-sheet files")
            .accessible_description()
            .unwrap_or_default(),
        why
    );
    click(ui, &one(ui, "Cancel"));
    let (_, step) = with_prefix(ui, "4 Roster")
        .into_iter()
        .next()
        .expect("the roster step");
    click(ui, &step);
    one(ui, "Roster file").set_accessible_value("/exams/cs-211/roster.csv");
    click(ui, &one(ui, "Add roster and match students"));
    let why = refusal("Adding the roster");
    whole_in_bar(ui, &why);
    assert!(su.get_roster_open());
    assert_eq!(
        one(ui, "Roster file")
            .accessible_description()
            .unwrap_or_default(),
        why
    );
    click(ui, &one(ui, "Cancel"));
    click(ui, &one(ui, "Import from Remark export…"));
    one(ui, "Remark workbooks").set_accessible_value("/remark/cs-211.xlsx");
    click(ui, &one(ui, "Read export"));
    whole_in_bar(ui, &refusal("Reading Remark's workbooks"));
    assert!(ui.global::<shell_slint::ui::RemarkVM>().get_setup_bar());
    click(ui, &one(ui, "Cancel"));
    one(ui, "CLO file").set_accessible_value("/exams/cs-211/clo.csv");
    click(ui, &one(ui, "Replace CLOs"));
    let why = refusal("Replacing the CLOs");
    said_in_bar(ui, &why);
    assert_eq!(
        one(ui, "CLO file")
            .accessible_description()
            .unwrap_or_default(),
        why
    );
}

#[test]
fn req_a11_a_refused_batch_is_said_whole_in_the_add_scans_bar() {
    let (ui, _shell) = refusing();
    let ui = &ui;
    click(ui, &tab(ui, "Scan"));
    click(ui, &one(ui, "Add scans…"));
    one(ui, "Scan files or folders to add").set_accessible_value("/scans/section-02");
    click(ui, &one(ui, "Add and regrade"));
    whole_in_bar(ui, &refusal("Adding the scans"));
    assert!(ui.global::<ScanVM>().get_add_open(), "the bar stays open");
}

/// The demo backend whose New-exam card, exams folder and name in the audit trail go wrong each
/// time they are used, naming the command: the disk under it failed (`failing`), or it was
/// refused. Its card asks a question while its scans are being checked, and nothing keeps
/// *Grade exam* waiting.
#[derive(Default)]
struct GoingWrong {
    demo: DemoBackend,
    failing: bool,
}

impl GoingWrong {
    /// What went wrong with `what`: a failure, or a refusal.
    fn wrong(&self, what: &str) -> shell_slint::backend::BackendError {
        use shell_slint::backend::BackendError;
        if self.failing {
            BackendError::Failed(format!("{what} failed: the disk stopped answering"))
        } else {
            BackendError::Invalid(format!("{what} was refused: it does not apply here"))
        }
    }
}

impl Backend for GoingWrong {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.demo.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.demo.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.demo.outcomes(exam)
    }
    fn can_create_exam(&self) -> bool {
        true
    }
    fn new_exam_card(&self) -> shell_slint::backend::NewExamCard {
        let mut card = self.demo.new_exam_card();
        card.survey = shell_slint::backend::SurveyState::Running { done: 1, total: 4 };
        card.blocker = None;
        card
    }
    fn choose_on_card(
        &mut self,
        _: usize,
        _: usize,
    ) -> Result<shell_slint::backend::CardAction, shell_slint::backend::BackendError> {
        Err(self.wrong("The answer"))
    }
    fn stop_survey(&mut self) -> Result<String, shell_slint::backend::BackendError> {
        Err(self.wrong("Stopping the check"))
    }
    fn create_exam(
        &mut self,
        _: &shell_slint::backend::NewExam,
    ) -> Result<(ExamId, String), shell_slint::backend::BackendError> {
        Err(self.wrong("Grading the new exam"))
    }
    fn can_open_workspace(&self) -> bool {
        true
    }
    fn open_workspace(
        &mut self,
        _: &std::path::Path,
    ) -> Result<String, shell_slint::backend::BackendError> {
        Err(self.wrong("Opening the folder"))
    }
    fn refresh_workspace(&mut self) -> Result<String, shell_slint::backend::BackendError> {
        Err(self.wrong("Reading the folder again"))
    }
    fn set_operator(&mut self, _: &str) -> Result<String, shell_slint::backend::BackendError> {
        Err(self.wrong("Saving your name"))
    }
}

#[test]
fn req_a11_a_failure_is_said_in_the_error_tone_and_a_refusal_as_a_warning() {
    // Six commands said whatever went wrong as a warning: the New-exam card's answers, Stop
    // checking and Grade exam, Open folder…, Refresh and Save your name. A failure (the disk,
    // the exam's folder, Mizan itself) is said in the error tone and announced at once, as the
    // other commands say it; a refusal stays a warning.
    use i_slint_backend_testing::AccessibleLiveness;
    use shell_slint::host::Prefs;
    use shell_slint::ui::Tone;
    use support::harness::FakeHost;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let backend = Rc::new(RefCell::new(GoingWrong::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = backend.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let host = FakeHost::new();
    shell.set_host(host.host(Prefs::default()));
    let ui = &ui;
    // the status line as it stands: its message, in which tone, announced how
    let status_line = || {
        settle();
        let app = ui.global::<App>();
        let text = app.get_message().to_string();
        let bottom = ui.window().size().height as f32 - 28.0;
        let line: Vec<_> = by_label(ui, &text)
            .into_iter()
            .filter(|e| e.absolute_position().y >= bottom)
            .collect();
        assert_eq!(line.len(), 1, "{text:?} is said on the status line");
        (
            text,
            app.get_message_tone(),
            line[0].accessible_live_region(),
        )
    };
    for (failing, tone, live) in [
        (true, Tone::Error, AccessibleLiveness::Assertive),
        (false, Tone::Warning, AccessibleLiveness::Polite),
    ] {
        backend.borrow_mut().failing = failing;
        let mut heard = Vec::new();
        click(ui, &tab(ui, "Exams"));
        click(ui, &one(ui, "New exam"));
        click(
            ui,
            &one(
                ui,
                "Keep 29 questions: rows beyond are not part of the exam",
            ),
        );
        heard.push(status_line());
        click(ui, &one(ui, "Stop checking"));
        heard.push(status_line());
        click(ui, &one(ui, "Grade exam"));
        heard.push(status_line());
        click(ui, &one(ui, "Cancel"));
        host.will_pick(&[std::path::Path::new("/exams/fall")]);
        click(ui, &one(ui, "Open folder…"));
        heard.push(status_line());
        click(ui, &one(ui, "Refresh the exams list (F5)"));
        heard.push(status_line());
        click(ui, &tab(ui, "Settings"));
        click(ui, &one(ui, "Save your name"));
        heard.push(status_line());
        let said: Vec<_> = [
            "The answer",
            "Stopping the check",
            "Grading the new exam",
            "Opening the folder",
            "Reading the folder again",
            "Saving your name",
        ]
        .into_iter()
        .map(|what| (backend.borrow().wrong(what).to_string(), tone, Some(live)))
        .collect();
        assert_eq!(heard, said);
    }
}

/// The demo backend that notes, as it writes the exports, what the window shows meanwhile.
#[derive(Default)]
struct Watching {
    demo: DemoBackend,
    ui: Option<slint::Weak<AppWindow>>,
    seen: Vec<String>,
}

impl Backend for Watching {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.demo.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.demo.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.demo.outcomes(exam)
    }
    fn export(&mut self, _: &ExamId) -> Result<String, shell_slint::backend::BackendError> {
        let ui = self
            .ui
            .as_ref()
            .and_then(slint::Weak::upgrade)
            .expect("the window");
        let app = ui.global::<App>();
        let button = ElementHandle::find_by_accessible_label(&ui, "Write all exports")
            .next()
            .expect("the button");
        self.seen.push(format!(
            "{} ({:?}); the button {}",
            app.get_message(),
            app.get_message_tone(),
            if button.accessible_enabled() == Some(true) {
                "is free"
            } else {
                "waits"
            }
        ));
        Ok("Wrote 12 files to ~/exams/cs-211".into())
    }
}

#[test]
fn req_a11_writing_the_exports_says_what_started_and_the_button_waits() {
    // A long export froze the window without a word: the status line said nothing until it
    // ended, and the button could be pressed again.
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let watching = Rc::new(RefCell::new(Watching::default()));
    let dynamic: Rc<RefCell<dyn Backend>> = watching.clone();
    let _shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    watching.borrow_mut().ui = Some(ui.as_weak());
    click(&ui, &tab(&ui, "Results"));
    click(&ui, &one(&ui, "Export…"));
    click(&ui, &one(&ui, "Write all exports"));
    settle();
    assert_eq!(
        watching.borrow().seen,
        ["Writing the exports… (Info); the button waits"]
    );
    // done: what it did is said, and the button is free again
    assert_eq!(
        ui.global::<App>().get_message(),
        "Wrote 12 files to ~/exams/cs-211"
    );
    assert_eq!(
        one(&ui, "Write all exports").accessible_enabled(),
        Some(true)
    );
}

#[test]
fn req_a11_the_key_sheet_confirm_buttons_wait_while_a_command_runs() {
    // The key read from key sheets kept its Confirm buttons free whatever the window was doing:
    // while a command that reads or writes files ran, the confirmation itself among them, they
    // looked and were announced as pressable and a press did nothing, where the bars' buttons
    // wait.
    use shell_slint::backend::{KeyRowStatus, KeySheetRow, KeySheetVersion};
    // versions A and B, each read clearly, both waiting for the confirmation
    let read = |version: &str, form: usize| KeySheetVersion {
        version: version.into(),
        form,
        sheets: Vec::new(),
        rows: vec![KeySheetRow {
            question: 1,
            read: "B".into(),
            answer: "B".into(),
            status: KeyRowStatus::Read,
            detail: String::new(),
            key_file: None,
            fills: Vec::new(),
            marked: vec![1],
            crop: None,
        }],
        open: 0,
        confirmed: None,
    };
    let (ui, _, _shell) = hooked(Hooked {
        key_sheets: Some((cs211(), true)),
        ks_versions: vec![read("A", 0), read("B", 1)],
        ..Hooked::default()
    });
    let app = ui.global::<App>();
    click(&ui, &tab(&ui, "Setup"));
    let buttons = [
        one(&ui, "Confirm version A"),
        one(&ui, "Confirm every version"),
    ];
    for b in &buttons {
        assert_eq!(
            b.accessible_enabled(),
            Some(true),
            "{:?}",
            b.accessible_label()
        );
    }
    // pressed, the confirmation runs on the window's next turn: until it ends the window is
    // busy and neither button can be pressed
    click(&ui, &buttons[1]);
    assert!(app.get_busy());
    assert_eq!(app.get_message(), "Confirming the key…");
    for b in &buttons {
        assert_eq!(
            b.accessible_enabled(),
            Some(false),
            "{:?} waits",
            b.accessible_label()
        );
    }
    settle();
    // done (the demo refuses it): both are free again
    assert!(!app.get_busy());
    for label in ["Confirm version A", "Confirm every version"] {
        assert_eq!(one(&ui, label).accessible_enabled(), Some(true), "{label}");
    }
}

#[test]
fn req_a11_the_tp154_export_waits_while_a_command_runs() {
    // Outcomes' export followed only whether the exam had outcomes: while a command that reads
    // or writes files ran, its own export among them, it looked and was announced as free and a
    // press did nothing, where Results' export buttons wait.
    let h = harness();
    let ui = &h.ui;
    let app = ui.global::<App>();
    click(ui, &tab(ui, "Outcomes"));
    // the export Results' button of the same name writes; it asks nothing first, so no ellipsis
    let export = one(ui, "Write all exports");
    assert_eq!(export.accessible_enabled(), Some(true));
    // pressed, the exports are written on the window's next turn: until that ends the window
    // is busy and the button waits
    click(ui, &export);
    assert!(app.get_busy());
    assert_eq!(app.get_message(), "Writing the exports…");
    assert_eq!(export.accessible_enabled(), Some(false), "the button waits");
    settle();
    // done (the demo refuses it): the button is free again
    assert!(!app.get_busy());
    assert_eq!(
        one(ui, "Write all exports").accessible_enabled(),
        Some(true)
    );
}

// ------------------------------------------------------------------------------- scroll ends

/// The innermost list (a scroll view; a list view is one) that holds the element labelled
/// `label`.
fn list_holding(ui: &AppWindow, label: &str) -> ElementHandle {
    settle();
    ElementHandle::find_by_element_type_name(ui, "ScrollView")
        .filter(|l| {
            l.query_descendants()
                .match_accessible_label(label)
                .find_first()
                .is_some()
        })
        .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
        .unwrap_or_else(|| panic!("no list holds {label:?}"))
}

/// The top and bottom edges of the lowest thing `list` shows: of its labelled elements, the
/// scroll bar's lane aside, the one that ends lowest.
fn lowest_in(list: &ElementHandle) -> (f32, f32) {
    settle();
    let lane = list.absolute_position().x + list.size().width - 14.0;
    list.query_descendants()
        .find_all()
        .into_iter()
        .filter(|e| {
            e.accessible_label().is_some_and(|l| !l.is_empty()) && e.absolute_position().x < lane
        })
        .map(|e| {
            let y = e.absolute_position().y;
            (y, y + e.size().height)
        })
        .fold(
            (f32::MIN, f32::MIN),
            |low, e| if e.1 > low.1 { e } else { low },
        )
}

/// While `list` scrolls by the mouse wheel a pixel at a time, through 48 px or to its end, the
/// pixel rows of its lowest 4 px show `surface` alone across its whole width, the scroll bar's
/// lane with it (corners rounded by `corner` aside): no line shows there cut through. Scrolled to
/// its end, the lowest thing it shows lies wholly in view, at least 16 px above its bottom, clear
/// of the fade.
fn ends_in_a_fade(
    st: &support::stage::Stage,
    list: &ElementHandle,
    surface: support::stage::Rgb,
    corner: f32,
) {
    settle();
    let (p, s) = (list.absolute_position(), list.size());
    let bottom = p.y + s.height;
    let rows = (bottom - 4.0).ceil() as u32..bottom.floor() as u32;
    let columns = (p.x + corner).ceil() as u32..(p.x + s.width - corner).floor() as u32;
    let mut frame = st.frame();
    let mut shown = Vec::new();
    let mut scrolled = 0;
    loop {
        let ink = rows
            .clone()
            .flat_map(|y| columns.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| frame.at(x as f32, y as f32) != surface)
            .count();
        if ink > 0 {
            shown.push(format!("scrolled {scrolled} px: {ink} px"));
        }
        if scrolled == 48 {
            break;
        }
        support::a11::wheel(&st.ui, list, -1.0);
        let next = st.frame();
        if next.changed(&frame).is_none() {
            break;
        }
        frame = next;
        scrolled += 1;
    }
    assert!(
        scrolled >= 24,
        "the list scrolls {scrolled} px: it holds too little for the test"
    );
    assert!(
        shown.is_empty(),
        "a line shows in the list's last rows:\n{}",
        shown.join("\n")
    );
    for _ in 0..60 {
        support::a11::wheel(&st.ui, list, -40.0);
    }
    let (top, end) = lowest_in(list);
    assert!(
        top >= p.y - 0.5 && end <= bottom - 16.0 + 0.5,
        "at the list's end its last line lies at {top}..{end}: not wholly in view, 16 px above the \
         list's bottom at {bottom}"
    );
}

/// At 1280 × 800 the New-exam card's body scrolls inside the card, and it ended in a line cut
/// through wherever the card's height ran out. Its last 16 px fade into the card, the lowest 4
/// wholly, and its fields keep out of the scroll bar's lane: wherever it is scrolled no cut line
/// shows in its last rows, and at its end its last line ends above the fade.
#[test]
fn req_a11_the_new_exam_card_ends_its_body_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.set_bars(false, false, true);
    let body = list_holding(ui, "Scan files or folders");
    let surface = support::stage::rgb(ui.global::<Theme>().get_surface_raised());
    ends_in_a_fade(&st, &body, surface, 0.0);
}

/// At 1280 × 800 Setup's Remark import lists the export's learning objectives and the key sheets
/// it leaves out in a side card, whose list ended in an entry cut through wherever the card's
/// height ran out. Its last 16 px fade into the card and its entries keep out of the scroll bar's
/// lane: no cut line shows in its last rows, and at its end its last entry ends above the fade.
#[test]
fn req_a11_the_remark_side_card_ends_its_list_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    use shell_slint::ui::{RemarkVM, RmKeySheet, RmObjective};
    use slint::{ModelRc, VecModel};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Setup);
    let objective = |i: usize| RmObjective {
        code: format!("LO{i}").into(),
        label: format!("Objective {i}").into(),
        detail: format!(
            "questions {} to {}: apply the methods of the course to a problem not seen before \
             and explain the result",
            4 * i - 3,
            4 * i
        )
        .into(),
    };
    let rm = ui.global::<RemarkVM>();
    rm.set_context(2);
    rm.set_has(true);
    rm.set_refused(false);
    rm.set_title("Remark import · 2 workbook(s) · versions A, B · 40 questions".into());
    rm.set_objectives(ModelRc::new(VecModel::from(
        (1..=10).map(objective).collect::<Vec<_>>(),
    )));
    rm.set_key_sheets(ModelRc::new(VecModel::from(vec![RmKeySheet {
        title: "Booklet 9001".into(),
        detail: "graded as a student, 40 of 40".into(),
    }])));
    rm.set_setup_open(true);
    let first = objective(1);
    let list = list_holding(
        ui,
        &format!(
            "Learning objective {}: {}, imported, needs review",
            first.label, first.detail
        ),
    );
    let surface = support::stage::rgb(ui.global::<Theme>().get_surface());
    ends_in_a_fade(&st, &list, surface, 0.0);
}

/// The Scan screen's Activity log at 1280 × 800, with 30 synthetic lines: wherever it is
/// scrolled no line shows cut through in its last rows, which fade into the log's sunken colour
/// with the scroll bar's lane (the box's rounded corners show the card), and at its end its last
/// line ends above the fade.
#[test]
fn req_a11_the_scan_activity_log_ends_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    use slint::{ModelRc, SharedString, VecModel};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Scan);
    // newest first; every fifth line a long one, wrapped
    let line = |i: usize| {
        let what = if i.is_multiple_of(5) {
            format!(
                "saved …/exams of the first term/section {i:02}/project.omrproj, with every \
                 export file beside it"
            )
        } else {
            format!("step {i:02} of the run")
        };
        SharedString::from(format!("2026-12-01 10:{i:02} UTC · {what}"))
    };
    ui.global::<ScanVM>()
        .set_activity(ModelRc::new(VecModel::from(
            (1..=30).rev().map(line).collect::<Vec<_>>(),
        )));
    let list = list_holding(ui, &line(30));
    let theme = ui.global::<Theme>();
    let surface = support::stage::rgb(theme.get_surface_sunken());
    ends_in_a_fade(&st, &list, surface, theme.get_radius_md());
}

/// At 1280 × 800 a run's notice leaves Settings' cards less room than they take, and they
/// pushed the status bar 70 px out of the window. They scroll, and their last 16 px fade into
/// the window behind them: wherever they are scrolled no cut line shows in the lowest rows, and
/// at their end their last line ends above the fade.
#[test]
fn req_a11_settings_scrolls_its_cards_above_a_notice_and_ends_them_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Settings);
    let app = ui.global::<App>();
    app.set_notice_title("Graded 24 sheets".into());
    app.set_notice_text("Every sheet was read; 3 answers wait for review.".into());
    app.set_notice_open(true);
    // the notice, made in this frame, gives the screens its room
    st.frame();
    let room = app.get_notice_room();
    assert!(room > 0.0, "the notice takes its room");
    // the screens keep that room with the notice closed: the shadow it casts on the cards' last
    // rows is the notice's own, no line of theirs
    app.set_notice_open(false);
    st.frame();
    app.set_notice_room(room);
    let body = list_holding(ui, "Reduce motion");
    let surface = support::stage::rgb(ui.global::<Theme>().get_canvas());
    ends_in_a_fade(&st, &body, surface, 0.0);
}

/// Scrolled to its end by the mouse wheel at 1280 × 800, each table shows its last row whole, at
/// least 16 px above the list's bottom: the tables ended flush with their edge, so while they
/// scrolled the last row was cut wherever the list's height ran out. Their rows can be tinted or
/// selected, so no fade covers them. Synthetic rows fill the tables the demo keeps short.
#[test]
fn req_a11_each_table_ends_with_its_last_row_whole() {
    use shell_slint::ui::{B1Row, CmpDiff, KsRow, RemarkVM, RmRow, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    let cut = RefCell::new(Vec::new());
    let ends_whole = |table: &str, first: &str| {
        let list = list_holding(ui, first);
        let (top, bottom) = (
            list.absolute_position().y,
            list.absolute_position().y + list.size().height,
        );
        assert!(
            lowest_in(&list).1 > bottom - 16.0,
            "{table}: the table holds too few rows for the test"
        );
        for _ in 0..80 {
            support::a11::wheel(ui, &list, -40.0);
        }
        let (y0, y1) = lowest_in(&list);
        if y0 < top - 0.5 || y1 > bottom - 16.0 + 0.5 {
            cut.borrow_mut().push(format!(
                "{table}: at its end the last row lies at {y0}..{y1}, not whole 16 px above the \
                 list's bottom at {bottom}"
            ));
        }
    };
    h.shell.navigate(Page::Exams);
    settle();
    let ex = ui.global::<ExamsVM>();
    let exams: Vec<_> = ex.get_rows().iter().collect();
    ex.set_rows(ModelRc::new(VecModel::from(
        (0..16)
            .map(|i| {
                let mut r = exams[i % exams.len()].clone();
                r.id = format!("exam-{i:02}").into();
                r.label = format!("Exam {i:02}").into();
                r
            })
            .collect::<Vec<_>>(),
    )));
    ends_whole("Exams", "Exam 00");
    h.shell.navigate(Page::Setup);
    settle();
    let sv = ui.global::<SetupVM>();
    let first = sv.get_rows().row_data(0).expect("a question");
    let version = sv.get_versions().row_data(0).expect("a version");
    ends_whole(
        "the key and CLO mapping",
        &format!("{} version {version} key", first.label),
    );
    sv.set_ks_rows(ModelRc::new(VecModel::from(
        (1..=24)
            .map(|q| KsRow {
                q: format!("Q{q:02}").into(),
                read: "B".into(),
                answer: "B".into(),
                status: "read".into(),
                status_tone: Tone::Success,
                label: format!("Key sheet Q{q:02}").into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    sv.set_has_keysheets(true);
    sv.set_ks_open(true);
    ends_whole("the key read from key sheets", "Key sheet Q01");
    let rm = ui.global::<RemarkVM>();
    rm.set_context(2);
    rm.set_has(true);
    rm.set_refused(false);
    rm.set_rows(ModelRc::new(VecModel::from(
        (1..=40)
            .map(|q| RmRow {
                q: q.to_string().into(),
                key: "C".into(),
                points: "2".into(),
                objective: "".into(),
            })
            .collect::<Vec<_>>(),
    )));
    rm.set_setup_open(true);
    ends_whole("the Remark import's questions", "Q1: 2 points");
    rm.set_setup_open(false);
    h.shell.navigate(Page::Results);
    settle();
    let item = ui
        .global::<ResultsVM>()
        .get_items()
        .row_data(0)
        .expect("an item");
    ends_whole("the item analysis", &item.label);
    rm.set_diffs(ModelRc::new(VecModel::from(
        (1..=16)
            .map(|q| CmpDiff {
                q: format!("Q{q:02}").into(),
                booklet: format!("Booklet {q:04}").into(),
                student: format!("•••••••{q:03}").into(),
                remark: "B".into(),
                ours: "D".into(),
                status: "settled · differs".into(),
                tone: Tone::Error,
                label: format!("Difference Q{q:02}").into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    rm.set_cmp_refused(false);
    rm.set_cmp_open(true);
    ends_whole("the parallel run's differences", "Difference Q01");
    rm.set_cmp_open(false);
    h.shell.navigate(Page::Outcomes);
    settle();
    ui.global::<OutcomesVM>()
        .set_b1(ModelRc::new(VecModel::from(
            (0..30)
                .map(|i| B1Row {
                    number: format!("1.{i}").into(),
                    clo: format!("Outcome {i:02}").into(),
                    plo: "K1".into(),
                    methods: "Midterm".into(),
                    targeted: "70 %".into(),
                    actual: "72 %".into(),
                    comment: "Attained".into(),
                    comment_tone: Tone::Success,
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )));
    ends_whole(
        "the CLO table (B1)",
        "1.0 Outcome 00, actual 72 %, Attained",
    );
    let cut = cut.into_inner();
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

/// The rows of the review queue, the parallel run's differences, the key read from key sheets,
/// the item analysis and Outcomes' B.1 table keep what they show out of the scroll bar's 14 px
/// lane at their right edge: the queue's glyphs ended 12 px from it, a long status or flag pill or
/// a cut line 12 or 8 px, and a B.1 comment 12 px, under the scroll bar.
#[test]
fn req_a11_table_rows_keep_out_of_the_scroll_bar_lane() {
    use shell_slint::ui::{CmpDiff, CmpTile, KsRow, RemarkVM, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    // what `row` shows of the given kinds ends 14 px from its right edge or more
    let under = RefCell::new(Vec::new());
    let clear = |what: &str, row: &ElementHandle, kinds: &[&str]| {
        settle();
        let shown = kinds
            .iter()
            .flat_map(|k| row.query_descendants().match_inherits(*k).find_all())
            .map(|e| e.absolute_position().x + e.size().width)
            .fold(f32::MIN, f32::max);
        let right = row.absolute_position().x + row.size().width;
        assert!(shown > f32::MIN, "{what}: none of {kinds:?} shown");
        if shown > right - 14.0 + 0.5 {
            under.borrow_mut().push(format!(
                "{what}: shows up to {shown}, {} px from its right edge at {right}",
                right - shown
            ));
        }
    };
    let long = "the key sheets disagree on this answer and the second reading differs again";
    h.shell.navigate(Page::Review);
    settle();
    let header = ElementHandle::find_by_element_type_name(ui, "GroupHeader")
        .next()
        .expect("a group of the queue");
    clear("the queue's group", &header, &["Image"]);
    let item = ElementHandle::find_by_element_type_name(ui, "QueueRow")
        .next()
        .expect("an item of the queue");
    clear("the queue's item", &item, &["SeverityGlyph", "FillDots"]);
    h.shell.navigate(Page::Results);
    settle();
    let rv = ui.global::<ResultsVM>();
    let mut items: Vec<_> = rv.get_items().iter().collect();
    items[0].has_flag = true;
    items[0].flag = long.into();
    items[0].label = "Item with a long flag".into();
    rv.set_items(ModelRc::new(VecModel::from(items)));
    clear(
        "a flagged item",
        &one(ui, "Item with a long flag"),
        &["StatusPill"],
    );
    let rm = ui.global::<RemarkVM>();
    rm.set_diffs(ModelRc::new(VecModel::from(vec![CmpDiff {
        q: "Q07".into(),
        booklet: "Booklet 0007".into(),
        student: "•••••••007".into(),
        remark: "B".into(),
        ours: "D".into(),
        status: "settled · differs".into(),
        tone: Tone::Error,
        findings: long.into(),
        label: "Difference Q07".into(),
        ..Default::default()
    }])));
    // with no tile the run lays out at its least width, too narrow for a difference's status
    rm.set_cmp_tiles(ModelRc::new(VecModel::from(vec![CmpTile {
        label: "Booklets paired".into(),
        value: "1/1".into(),
        caption: "".into(),
        tone: Tone::Neutral,
    }])));
    rm.set_cmp_refused(false);
    rm.set_cmp_open(true);
    clear("a difference", &one(ui, "Difference Q07"), &["Text"]);
    rm.set_cmp_open(false);
    h.shell.navigate(Page::Setup);
    settle();
    let sv = ui.global::<SetupVM>();
    sv.set_ks_rows(ModelRc::new(VecModel::from(vec![KsRow {
        q: "Q07".into(),
        read: "B".into(),
        answer: "B".into(),
        status: long.into(),
        status_tone: Tone::Warning,
        label: "Key sheet Q07".into(),
        ..Default::default()
    }])));
    sv.set_has_keysheets(true);
    sv.set_ks_open(true);
    clear(
        "a key-sheet row",
        &one(ui, "Key sheet Q07"),
        &["StatusPill"],
    );
    h.shell.navigate(Page::Outcomes);
    settle();
    let ov = ui.global::<OutcomesVM>();
    let mut b1: Vec<_> = ov.get_b1().iter().collect();
    let row = b1.iter_mut().find(|r| !r.header).expect("a B.1 row");
    row.comment = long.into();
    let label = format!(
        "{} {}, actual {}, {}",
        row.number, row.clo, row.actual, row.comment
    );
    ov.set_b1(ModelRc::new(VecModel::from(b1)));
    clear("a B.1 comment", &one(ui, &label), &["Text"]);
    let under = under.into_inner();
    assert!(under.is_empty(), "{}", under.join("\n"));
}

/// Results' grade distribution shown as a table lists counts: its rows take no click, so under
/// the pointer they stay as they are. They lit up as a row that selects does, and a click did
/// nothing.
#[test]
fn req_a11_the_grade_table_rows_stay_as_they_are_under_the_pointer() {
    let st = support::stage::stage(screenshot::WIDTH, screenshot::HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Results);
    click(ui, &one(ui, "Grade table view"));
    settle();
    let table = ElementHandle::find_by_element_type_name(ui, "GradeTable")
        .next()
        .expect("the grade table");
    // its rows top to bottom, the header first
    let mut rows = table
        .query_descendants()
        .match_inherits("TableRow")
        .find_all();
    rows.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
    rows.dedup_by(|a, b| (a.absolute_position().y - b.absolute_position().y).abs() < 0.5);
    assert!(rows.len() > 2, "the grade table's rows: {}", rows.len());
    for row in &rows[1..3] {
        support::a11::leave(ui);
        let before = st.frame().inset(row, 4.0);
        support::a11::hover(ui, row);
        let under = st.frame().inset(row, 4.0);
        assert_eq!(under, before, "a grade row under the pointer");
    }
}

// ----------------------------------------------------------------------- setup's side lists

/// A synthetic finding of Setup's checks, long enough to wrap.
fn setup_finding(i: usize) -> shell_slint::ui::LintRow {
    shell_slint::ui::LintRow {
        code: "SCO-014".into(),
        severity: shell_slint::ui::Severity::Warn,
        message: format!(
            "Thin evidence: CLO{i} has 1 item (minimum 3); add items that assess it, or merge it \
             with another outcome, before the key is published"
        )
        .into(),
    }
}

/// The course learning outcome `c` with synthetic titles, English and Arabic, that need more
/// than one line in Setup's CLO card.
fn with_long_titles(c: shell_slint::ui::CloHead) -> shell_slint::ui::CloHead {
    shell_slint::ui::CloHead {
        title: format!(
            "{}: describe the behaviour of core data structures and explain the complexity of \
             their standard operations in writing",
            c.code
        )
        .into(),
        title_ar: format!(
            "{}: وصف سلوك هياكل البيانات الأساسية وشرح تعقيد عملياتها القياسية في إجابة مكتوبة \
             مع مثال من المقرر",
            c.code
        )
        .into(),
        ..c
    }
}

/// A synthetic key-sheet scan as Setup lists it beside the key read from key sheets.
fn setup_key_sheet(i: usize) -> shell_slint::ui::KsScan {
    shell_slint::ui::KsScan {
        label: format!("key-sheets-of-every-version-{i:02}.pdf page 1").into(),
        origin: "named as a key sheet".into(),
        id_read: "".into(),
        version: "A".into(),
        registration: "registered on its four corner marks, 0.4 px from the form at most".into(),
        refusal: "".into(),
    }
}

/// Setup's side lists at 1280 × 800: the findings, the course learning outcomes and the
/// key-sheet scans. Each ended in an entry cut through wherever its card's height ran out, under
/// the scroll bar. Their last 16 px fade into the card and their entries keep out of the scroll
/// bar's lane: no cut line shows in their last rows, and at their end the last entry ends above
/// the fade.
#[test]
fn req_a11_setup_side_lists_end_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    use slint::{ModelRc, SharedString, VecModel};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Setup);
    let sv = ui.global::<SetupVM>();
    sv.set_lints(ModelRc::new(VecModel::from(
        (1..=12).map(setup_finding).collect::<Vec<_>>(),
    )));
    // the demo's outcomes (as many as the mapping matrix has columns for), titled at length
    let clos: Vec<_> = sv.get_clos().iter().map(with_long_titles).collect();
    let meter = format!("{} share of the evidence", clos[0].code);
    sv.set_clos(ModelRc::new(VecModel::from(clos)));
    let surface = support::stage::rgb(ui.global::<Theme>().get_surface());
    let findings = list_holding(ui, &setup_finding(1).message);
    ends_in_a_fade(&st, &findings, surface, 0.0);
    let clos = list_holding(ui, &meter);
    ends_in_a_fade(&st, &clos, surface, 0.0);
    sv.set_ks_scans(ModelRc::new(VecModel::from(
        (1..=10).map(setup_key_sheet).collect::<Vec<_>>(),
    )));
    sv.set_ks_notes(ModelRc::new(VecModel::from(vec![
        SharedString::from(
            "Versions B and C have no key sheet: their key comes from the key file, as before \
             the key sheets were read",
        ),
        SharedString::from(
            "A sheet bubbled with another version's marker is listed under that version, never \
             under the one shown",
        ),
    ])));
    sv.set_has_keysheets(true);
    sv.set_ks_open(true);
    let scans = list_holding(ui, &setup_key_sheet(1).label);
    ends_in_a_fade(&st, &scans, surface, 0.0);
}

/// At 1280 × 800 and 1440 × 900 Setup's side lists and the key read from key sheets show their
/// text whole and keep it out of the scroll bar's 14 px lane. A CLO's titles ended in an
/// ellipsis and its share ran under the scroll bar, as a finding and a key sheet's name did. A
/// key-sheet row was 58 px whatever it held: the line that says what to decide ended in an
/// ellipsis, so did the status "key sheets disagree", and its choices stood 4 px apart.
#[test]
fn req_a11_setup_side_lists_and_key_sheet_rows_show_their_text_whole() {
    use shell_slint::ui::{KsRow, Tone};
    use slint::{ModelRc, SharedString, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    settle();
    let sv = ui.global::<SetupVM>();
    let finding = setup_finding(2);
    sv.set_lints(ModelRc::new(VecModel::from(vec![finding.clone()])));
    // the demo's first outcome, titled at length
    let mut clos: Vec<_> = sv.get_clos().iter().collect();
    clos[0] = with_long_titles(clos[0].clone());
    let long = clos[0].clone();
    let meter = format!("{} share of the evidence", long.code);
    sv.set_clos(ModelRc::new(VecModel::from(clos)));
    let scan = setup_key_sheet(1);
    sv.set_ks_scans(ModelRc::new(VecModel::from(vec![scan.clone()])));
    sv.set_ks_version_letter("A".into());
    sv.set_ks_option_labels(ModelRc::new(VecModel::from(
        ["A", "B", "C", "D", "E"].map(SharedString::from).to_vec(),
    )));
    sv.set_ks_rows(ModelRc::new(VecModel::from(vec![KsRow {
        q: "Q07".into(),
        read: "A|C".into(),
        answer: "".into(),
        status: "key sheets disagree".into(),
        status_tone: Tone::Warning,
        open: true,
        highlight: true,
        marked: "A|C".into(),
        detail: "MRK-002 several options are marked on the key sheet: choose the intended \
                 answer, accept every marked option or void the question"
            .into(),
        label: "Key sheet Q07".into(),
        ..Default::default()
    }])));
    sv.set_has_keysheets(true);
    let cut = RefCell::new(Vec::new());
    // `label`'s box ends 14 px or more inside the list that holds it, clear of the scroll bar
    let clear = |size: &str, label: &str| {
        let list = list_holding(ui, label);
        let e = one(ui, label);
        let right = list.absolute_position().x + list.size().width;
        let end = e.absolute_position().x + e.size().width;
        if end > right - 14.0 + 0.5 {
            cut.borrow_mut().push(format!(
                "{size}: {label:?} ends {} px from its list's right edge",
                right - end
            ));
        }
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        sv.set_ks_open(false);
        settle();
        clear(&size, &finding.message);
        clear(&size, &meter);
        // a line of IBM Plex Sans at 12 px, of IBM Plex Sans Arabic at 12 px: each title
        // wraps, never ending in an ellipsis
        for (title, line) in [(&long.title, 15.6_f32), (&long.title_ar, 18.0)] {
            clear(&size, title);
            let high = one(ui, title).size().height;
            if high < 2.0 * line - 0.5 {
                cut.borrow_mut()
                    .push(format!("{size}: {title:?} on one line, {high} px high"));
            }
        }
        sv.set_ks_open(true);
        settle();
        clear(&size, &scan.label);
        let row = one(ui, "Key sheet Q07");
        if row.size().height <= 58.0 {
            cut.borrow_mut().push(format!(
                "{size}: the open row is {} px high",
                row.size().height
            ));
        }
        // the line that says what to decide, under the choices and in line with the first:
        // wrapped, a line of IBM Plex Sans at 11 px being 14.3 px
        let first = one(ui, "Q07 version A answer A");
        let (x, below) = (
            first.absolute_position().x,
            first.absolute_position().y + first.size().height,
        );
        let detail = row
            .query_descendants()
            .match_type_name("Text")
            .find_all()
            .into_iter()
            .find(|t| (t.absolute_position().x - x).abs() < 0.5 && t.absolute_position().y >= below)
            .expect("the row's instruction");
        if detail.size().height < 2.0 * 14.3 - 0.5 {
            cut.borrow_mut().push(format!(
                "{size}: the row's instruction on one line, {} px high",
                detail.size().height
            ));
        }
        // "key sheets disagree" takes 108.8 px of IBM Plex Sans Medium at 12 px: its pill
        // holds it whole
        let pill = row
            .query_descendants()
            .match_inherits("StatusPill")
            .find_first()
            .expect("the row's status");
        let text = pill
            .query_descendants()
            .match_type_name("Text")
            .find_first()
            .expect("the status's text");
        if text.size().width < 108.8 - 0.5 {
            cut.borrow_mut().push(format!(
                "{size}: \"key sheets disagree\" in a {} px box",
                text.size().width
            ));
        }
        // the choices, left to right, stand 8 px apart
        let mut chips: Vec<_> = ["answer A", "answer B", "answer C", "answer D", "answer E"]
            .iter()
            .chain(&["accept A|C", "void"])
            .map(|c| {
                let e = one(ui, &format!("Q07 version A {c}"));
                (e.absolute_position().x, e.size().width)
            })
            .collect();
        chips.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in chips.windows(2) {
            let gap = pair[1].0 - (pair[0].0 + pair[0].1);
            if gap < 8.0 - 0.5 {
                cut.borrow_mut()
                    .push(format!("{size}: two choices {gap} px apart"));
            }
        }
    }
    let cut = cut.into_inner();
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

/// Ten course learning outcomes at 1280 × 800: their cells stop at the 44 px floor, and the key
/// and CLO mapping table, then wider than its card, scrolls sideways inside it, its header rows
/// with its rows, by the wheel and as Tab reaches a cell out of view; widened to 1920 × 1080,
/// where the ten fit, the window brings the table back to its start. Its columns widened the card
/// instead and pushed the side column, the CLO list with it, 62 px past the window's right edge.
/// With the demo's outcomes the columns fit the card, at 1440 × 900 and 1280 × 800, and the table
/// does not move sideways.
#[test]
fn req_a11_ten_clos_scroll_the_mapping_table_sideways_in_its_card() {
    use shell_slint::ui::{CloHead, MapCell};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    settle();
    let sv = ui.global::<SetupVM>();
    // a sideways turn of the wheel over the control labelled `label`, by `dx` logical pixels
    let sideways = |label: &str, dx: f32| {
        let (x, y) = support::a11::centre(ui, &one(ui, label));
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(x, y),
            delta_x: dx,
            delta_y: 0.0,
        });
        settle();
    };
    let q = sv
        .get_rows()
        .row_data(0)
        .expect("a question")
        .label
        .to_string();
    let first = sv.get_clos().row_data(0).expect("an outcome").code;
    let first = format!("{q} {first} weight");
    for (w, ht) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        let before = one(ui, &first).absolute_position().x;
        sideways(&first, -400.0);
        let after = one(ui, &first).absolute_position().x;
        assert!(
            (after - before).abs() < 0.5,
            "{w} × {ht}: with the demo's outcomes the table moves sideways from {before} to \
             {after}"
        );
    }
    // ten synthetic outcomes, and a cell of each in every question's row
    sv.set_clos(ModelRc::new(VecModel::from(
        (1..=10)
            .map(|k| CloHead {
                code: format!("CLO{k}").into(),
                domain: "K".into(),
                title: format!("Synthetic outcome {k}").into(),
                plo: "K1".into(),
                share: 0.1,
                share_text: "10 %".into(),
                items: 3,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    let rows: Vec<_> = sv
        .get_rows()
        .iter()
        .map(|mut r| {
            let question = r.label.clone();
            r.cells = ModelRc::new(VecModel::from(
                (1..=10)
                    .map(|k| MapCell {
                        label: format!("{question} CLO{k} weight").into(),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            ));
            r
        })
        .collect();
    sv.set_rows(ModelRc::new(VecModel::from(rows)));
    settle();
    // the side column and the CLO list in it end inside the window, its 24 px margin kept
    let mut out = Vec::new();
    for (what, card) in [("the cell", "CellCard"), ("the CLOs", "CloCard")] {
        let card = ElementHandle::find_by_element_type_name(ui, card)
            .next()
            .unwrap_or_else(|| panic!("the card of {what}"));
        let right = card.absolute_position().x + card.size().width;
        if right > 1280.0 - 24.0 + 0.5 {
            out.push(format!("the card of {what} ends at {right}"));
        }
    }
    let list = list_holding(ui, "CLO1 share of the evidence");
    let right = list.absolute_position().x + list.size().width;
    if right > 1280.0 - 24.0 + 0.5 {
        out.push(format!("the CLO list ends at {right}"));
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
    // the tenth outcome's column lies past the table's right edge, under its scroll bar
    let card = ElementHandle::find_by_element_type_name(ui, "MatrixCard")
        .next()
        .expect("the key and CLO mapping");
    let table = list_holding(ui, &format!("{q} CLO1 weight"));
    let shown = (
        table.absolute_position().x,
        table.absolute_position().x + table.size().width - 14.0,
    );
    let in_view = |e: &ElementHandle| {
        let (x, w) = (e.absolute_position().x, e.size().width);
        x >= shown.0 - 0.5 && x + w <= shown.1 + 0.5
    };
    let tenth = format!("{q} CLO10 weight");
    assert!(
        !in_view(&one(ui, &tenth)),
        "the table fits its card: it has nothing to scroll"
    );
    // where the first question's first key cell lies in the table at its start
    let key = format!(
        "{q} version {} key",
        sv.get_versions().row_data(0).expect("a version")
    );
    let start = one(ui, &key).absolute_position().x - table.absolute_position().x;
    // the tenth outcome's cell lies in view, its header over it
    let place = |e: &ElementHandle| {
        let (p, s) = (e.absolute_position(), e.size());
        format!("{:.1}..{:.1}", p.x, p.x + s.width)
    };
    let centre = |e: &ElementHandle| e.absolute_position().x + e.size().width / 2.0;
    let brought_in = |how: &str| {
        let cell = one(ui, &tenth);
        let header = card
            .query_descendants()
            .match_accessible_label("CLO10")
            .find_first()
            .expect("the tenth outcome's header");
        assert!(
            in_view(&cell) && in_view(&header),
            "{how}, the tenth outcome's cell lies at {} and its header at {}, not inside the \
             table at {:.1}..{:.1}",
            place(&cell),
            place(&header),
            shown.0,
            shown.1
        );
        assert!(
            (centre(&cell) - centre(&header)).abs() < 0.5,
            "{how}, the tenth outcome's header lies at {}, its cell at {}",
            place(&header),
            place(&cell)
        );
    };
    let first = format!("{q} CLO1 weight");
    sideways(&first, -400.0);
    brought_in("scrolled sideways by the wheel");
    // the wheel takes the table back; Tab from the ninth outcome's cell to the tenth brings that
    // one in whole, at once, and it stays (the toolkit's own reveal glides to the cell's text)
    sideways(&first, 400.0);
    assert!(
        !in_view(&one(ui, &tenth)),
        "the wheel takes the table back to its start"
    );
    click(ui, &one(ui, &format!("{q} CLO9 weight")));
    special(ui, Key::Tab);
    brought_in("reached by Tab");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    brought_in("a second after Tab");
    // widened to 1920 × 1080, where the ten outcomes fit, the table scrolled to the tenth comes
    // back to its start: it has no scroll bar left to take it there
    ui.window()
        .set_size(slint::LogicalSize::new(1920.0, 1080.0));
    settle();
    let now = one(ui, &key).absolute_position().x - table.absolute_position().x;
    assert!(
        (now - start).abs() < 0.5,
        "widened to 1920 × 1080, the table stays scrolled: the first question's first key cell \
         lies {now} px into it, not {start}"
    );
}

/// With ten CLOs at 1280 × 800, a cell selected under the CLO of the cell selected before, in
/// another question's row, comes into view whole and clear of the scroll bar's lane, at once, as
/// a cell of another CLO does: with the first question's tenth cell selected and the table taken
/// back to its start by the wheel, a screen reader's press on the second question's tenth cell
/// brings it in. The table watched the selected CLO alone, and the cell stayed out of view while
/// the toolkit's own reveal glided to its text, which stops under the scroll bar.
#[test]
fn req_a11_a_cell_selected_under_the_same_clo_comes_into_view() {
    use shell_slint::ui::{CloHead, MapCell};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    let sv = ui.global::<SetupVM>();
    // ten synthetic outcomes, and a cell of each in every question's row
    sv.set_clos(ModelRc::new(VecModel::from(
        (1..=10)
            .map(|k| CloHead {
                code: format!("CLO{k}").into(),
                domain: "K".into(),
                title: format!("Synthetic outcome {k}").into(),
                plo: "K1".into(),
                share: 0.1,
                share_text: "10 %".into(),
                items: 3,
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    let rows: Vec<_> = sv
        .get_rows()
        .iter()
        .map(|mut r| {
            let question = r.label.clone();
            r.cells = ModelRc::new(VecModel::from(
                (1..=10)
                    .map(|k| MapCell {
                        label: format!("{question} CLO{k} weight").into(),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            ));
            r
        })
        .collect();
    let (first, second) = (rows[0].label.to_string(), rows[1].label.to_string());
    sv.set_rows(ModelRc::new(VecModel::from(rows)));
    settle();
    let table = list_holding(ui, &format!("{first} CLO1 weight"));
    let shown = (
        table.absolute_position().x,
        table.absolute_position().x + table.size().width - 14.0,
    );
    let in_view = |label: &str| {
        let e = one(ui, label);
        let (x, w) = (e.absolute_position().x, e.size().width);
        x >= shown.0 - 0.5 && x + w <= shown.1 + 0.5
    };
    let place = |label: &str| {
        let e = one(ui, label);
        let (x, w) = (e.absolute_position().x, e.size().width);
        format!("{x:.1}..{:.1}", x + w)
    };
    // the first question's tenth cell selected, by Tab from its ninth
    click(ui, &one(ui, &format!("{first} CLO9 weight")));
    special(ui, Key::Tab);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    assert!(in_view(&format!("{first} CLO10 weight")));
    // the wheel takes the table back to its start
    let (x, y) = support::a11::centre(ui, &one(ui, &format!("{first} CLO1 weight")));
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(x, y),
        delta_x: 400.0,
        delta_y: 0.0,
    });
    settle();
    let next = format!("{second} CLO10 weight");
    assert!(
        !in_view(&next),
        "the wheel takes the table back to its start"
    );
    // a screen reader's press on the second question's tenth cell selects it
    one(ui, &next).invoke_accessible_default_action();
    settle();
    assert_eq!((sv.get_sel_row(), sv.get_sel_col()), (1, 9));
    assert!(
        in_view(&next),
        "selected, the second question's tenth cell lies at {}, not inside the table at \
         {:.1}..{:.1}",
        place(&next),
        shown.0,
        shown.1
    );
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    assert!(
        in_view(&next),
        "a second after it was selected, the second question's tenth cell lies at {}, not \
         inside the table at {:.1}..{:.1}",
        place(&next),
        shown.0,
        shown.1
    );
}

/// A key-sheet row offering eight or ten options and "Accept A|C" keeps every choice in its
/// key-entry column, left of its status, at 1280 × 800 and 1440 × 900: "Accept …" and "Void"
/// take a line of their own under the options when the options' line has no room for them, and
/// the row grows to hold it. The choices stood on one line that never wrapped: with eight
/// options "Void" ran into the status at 1280 × 800, and with ten at 1440 × 900 (the core allows
/// ten).
#[test]
fn req_a11_key_sheet_choices_that_do_not_fit_take_a_second_line() {
    use shell_slint::ui::{KsRow, Tone};
    use slint::{ModelRc, SharedString, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    settle();
    let sv = ui.global::<SetupVM>();
    sv.set_ks_version_letter("A".into());
    sv.set_ks_rows(ModelRc::new(VecModel::from(vec![KsRow {
        q: "Q07".into(),
        read: "A|C".into(),
        answer: "".into(),
        status: "key sheets disagree".into(),
        status_tone: Tone::Warning,
        open: true,
        highlight: true,
        marked: "A|C".into(),
        detail: "several options are marked on the key sheet: choose the intended answer, \
                 accept every marked option or void the question"
            .into(),
        label: "Key sheet Q07".into(),
        ..Default::default()
    }])));
    sv.set_has_keysheets(true);
    sv.set_ks_open(true);
    let letters = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
    let mut out = Vec::new();
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        for n in [8, 10] {
            let size = format!("{w} × {ht}, {n} options");
            ui.window().set_size(slint::LogicalSize::new(w, ht));
            sv.set_ks_option_labels(ModelRc::new(VecModel::from(
                letters[..n]
                    .iter()
                    .map(|l| SharedString::from(*l))
                    .collect::<Vec<_>>(),
            )));
            settle();
            let row = one(ui, "Key sheet Q07");
            let (rp, rs) = (row.absolute_position(), row.size());
            // the key-entry column ends 12 px, the row's spacing, left of the status column
            let status = row
                .query_descendants()
                .match_inherits("StatusPill")
                .find_first()
                .expect("the row's status");
            let end = status.absolute_position().x - 12.0;
            // the choices in reading order: (x, y, right, bottom)
            let chips: Vec<(String, (f32, f32, f32, f32))> = letters[..n]
                .iter()
                .map(|l| format!("answer {l}"))
                .chain(["accept A|C".to_string(), "void".to_string()])
                .map(|c| {
                    let e = one(ui, &format!("Q07 version A {c}"));
                    let (p, s) = (e.absolute_position(), e.size());
                    (c, (p.x, p.y, p.x + s.width, p.y + s.height))
                })
                .collect();
            let left = chips[0].1.0;
            for (c, (x, y, r, b)) in &chips {
                if *x < left - 0.5
                    || *r > end + 0.5
                    || *y < rp.y - 0.5
                    || *b > rp.y + rs.height + 0.5
                {
                    out.push(format!(
                        "{size}: {c:?} lies at {x}..{r} × {y}..{b}, outside the key-entry column \
                         at {left}..{end} of the row at {}..{}",
                        rp.y,
                        rp.y + rs.height
                    ));
                }
            }
            // the options on one line, 8 px apart; "Accept …" and "Void" 8 px apart on a line
            // too: the options' own, 8 px after the last, where it has room for them, else the
            // next, 8 px under it, at the first option's place
            let follows = |a: &(f32, f32, f32, f32), b: &(f32, f32, f32, f32)| {
                (b.1 - a.1).abs() < 0.5 && (b.0 - (a.2 + 8.0)).abs() < 0.5
            };
            let (options, others) = chips.split_at(n);
            for pair in options.windows(2).chain(others.windows(2)) {
                if !follows(&pair[0].1, &pair[1].1) {
                    out.push(format!(
                        "{size}: {:?} does not follow {:?} on its line",
                        pair[1].0, pair[0].0
                    ));
                }
            }
            let (last, accept, void) = (&options[n - 1].1, &others[0].1, &others[1].1);
            let room = last.2 + 8.0 + (accept.2 - accept.0) + 8.0 + (void.2 - void.0) <= end + 0.5;
            let under = (accept.0 - left).abs() < 0.5 && (accept.1 - (last.3 + 8.0)).abs() < 0.5;
            if (room && !follows(last, accept)) || (!room && !under) {
                out.push(format!(
                    "{size}: \"Accept A|C\" lies at {}..{} × {}..{}, the options' line having {} \
                     room for it and \"Void\"",
                    accept.0,
                    accept.2,
                    accept.1,
                    accept.3,
                    if room { "the" } else { "no" }
                ));
            }
            // the row's instruction, the lowest text in line with the first choice, comes under
            // every choice
            let lowest = chips.iter().map(|c| c.1.3).fold(f32::MIN, f32::max);
            let detail = row
                .query_descendants()
                .match_type_name("Text")
                .find_all()
                .into_iter()
                .filter(|t| (t.absolute_position().x - left).abs() < 0.5)
                .max_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
                .expect("the row's instruction");
            if detail.absolute_position().y < lowest - 0.5 {
                out.push(format!(
                    "{size}: the instruction starts at {}, above the lowest choice's end at \
                     {lowest}",
                    detail.absolute_position().y
                ));
            }
        }
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// The score histogram is a picture: a screen reader heard its caption, never the counts its
/// bars draw. Its description gives them, one clause a band ("0 to 5 %: 0 students · 5 to
/// 10 %: 0 · …").
#[test]
fn req_a11_the_score_histogram_gives_its_counts_in_its_description() {
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Results);
    let charts = with_prefix(ui, "Score histogram, ");
    assert_eq!(
        charts.len(),
        1,
        "{}",
        support::a11::near(ui, "Score histogram")
    );
    let said = charts[0]
        .1
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    let rs = ui.global::<ResultsVM>();
    let counts: Vec<i32> = rs.get_histogram_counts().iter().collect();
    assert_eq!(counts.len(), rs.get_histogram().row_count());
    assert!(counts.len() > 1 && counts.iter().any(|&n| n > 0));
    let clauses: Vec<&str> = said.split(" · ").collect();
    assert_eq!(clauses.len(), counts.len(), "one clause a band: {said:?}");
    // the demo's bands are 5 % wide; the first clause says what is counted
    let width = 100 / counts.len();
    for (i, (clause, n)) in clauses.iter().zip(&counts).enumerate() {
        let band = format!("{} to {} %: {n}", i * width, (i + 1) * width);
        let whole = match (i, n) {
            (0, 1) => format!("{band} student"),
            (0, _) => format!("{band} students"),
            _ => band,
        };
        assert_eq!(*clause, whole, "{said:?}");
    }
}

#[test]
fn req_a11_results_say_when_no_student_has_a_score() {
    // Results with no student scored showed a mean and a pass rate of 0.0 %, as if every
    // student had scored nothing.
    let (ui, _b, shell) = hooked(Hooked {
        unscored: true,
        ..Hooked::default()
    });
    shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    assert_eq!(
        (
            rs.get_mean().as_str(),
            rs.get_mean_caption().as_str(),
            rs.get_pass_rate().as_str()
        ),
        ("–", "no student has a score yet", "–")
    );
    one(&ui, "MEAN: – %, no student has a score yet");
    let pass = with_prefix(&ui, "PASS RATE: ");
    assert_eq!(pass.len(), 1);
    assert!(pass[0].0.starts_with("PASS RATE: – %"), "{}", pass[0].0);
}

/// With no student scored, the score histogram's caption gave a mean of 0.0 % and its marker (▲)
/// was drawn at 0, as if every student had scored nothing: the caption says no student has a
/// score yet, as the MEAN tile does, and the marker is drawn only beside a mean.
#[test]
fn req_a11_the_histogram_marks_no_mean_while_no_student_has_a_score() {
    let (ui, b, shell) = hooked(Hooked {
        unscored: true,
        ..Hooked::default()
    });
    shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let markers = || {
        settle();
        ElementHandle::find_by_element_id(&ui, "Histogram::mean-marker").count()
    };
    let caption = rs.get_histogram_caption().to_string();
    assert!(
        !caption.contains("mean 0.0") && !caption.contains('▲'),
        "{caption}"
    );
    assert!(caption.contains("no student has a score yet"), "{caption}");
    assert_eq!(markers(), 0, "no marker without a mean");
    // students scored: the mean is given and marked again
    b.borrow_mut().unscored = false;
    shell.navigate(Page::Exams);
    shell.navigate(Page::Results);
    let caption = rs.get_histogram_caption().to_string();
    assert!(caption.contains(" % (▲) · "), "{caption}");
    assert_eq!(markers(), 1, "the mean's marker");
}

/// The score histogram's pass label ("Pass 60") has a line of its own above the bars: the
/// tallest bars reached the top of the plot, the label's line, so where the bins just under the
/// pass mark were about as tall as the tallest (a hard exam, many students just failing) the
/// label was drawn over their tops. At 1280 × 800, with the 50–55 and 55–60 % bins the tallest,
/// every bar under the label starts below it.
#[test]
fn req_a11_the_histograms_pass_label_stands_above_its_bars() {
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    // 20 bins of 5 %: the two just under the pass mark the tallest, the others a fifth of them
    let bins: Vec<f32> = (0..20)
        .map(|i| if i == 10 || i == 11 { 1.0 } else { 0.2 })
        .collect();
    ui.global::<ResultsVM>()
        .set_histogram(ModelRc::new(VecModel::from(bins)));
    settle();
    let label = one(ui, "Pass 60");
    let (p, s) = (label.absolute_position(), label.size());
    let bottom = p.y + s.height;
    let under: Vec<_> = ElementHandle::find_by_element_id(ui, "Histogram::bar")
        .filter(|b| {
            let (q, z) = (b.absolute_position(), b.size());
            q.x < p.x + s.width && q.x + z.width > p.x
        })
        .collect();
    assert!(
        under.len() >= 2,
        "the bars under the label: {}",
        under.len()
    );
    for b in &under {
        let top = b.absolute_position().y;
        assert!(
            top >= bottom - 0.5,
            "a bar under the label starts at y {top}, above the label's bottom at {bottom}"
        );
    }
}

/// The grade chart's letters stand on one line: the column of the tallest band needed 2 px more
/// than the chart gave it, so its bar and letters sat 2 px below the others' (the demo's D+).
#[test]
fn req_a11_the_grade_charts_letters_stand_on_one_line() {
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Results);
    let letters: Vec<String> = ui
        .global::<ResultsVM>()
        .get_grades()
        .iter()
        .map(|g| g.letter.to_string())
        .collect();
    assert_eq!(letters.len(), 9, "{letters:?}");
    for (width, height) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        let chart = one(
            ui,
            "Grade distribution chart; the table view lists the same counts",
        );
        let texts = chart.query_descendants().match_inherits("Text").find_all();
        let ys: Vec<(&str, f32)> = letters
            .iter()
            .map(|l| {
                let t = texts
                    .iter()
                    .find(|t| t.accessible_label().as_deref() == Some(l.as_str()))
                    .unwrap_or_else(|| panic!("the chart's letter {l}"));
                (l.as_str(), t.absolute_position().y)
            })
            .collect();
        let (lo, hi) = ys.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &(_, y)| {
            (lo.min(y), hi.max(y))
        });
        assert!(
            hi - lo <= 0.5,
            "{width}x{height}: the grade letters stand at {ys:?}"
        );
    }
}

/// In Results' item analysis a proposed flag's stability tag ("41 % · proposed") ran into the
/// flag's pill beside it: the Stability column was narrower than its longest tag. At 1280 × 800
/// and 1440 × 900 the tag ends at least 8 px left of the pill, which keeps the width to say what
/// is wrong: "Probable m…", not "Proba…", and at 1440 "Too easy · little information" whole.
#[test]
fn req_a11_the_stability_tag_ends_clear_of_the_flag_pill() {
    let h = harness();
    let ui = &h.ui;
    for (w, ht, flag) in [(1280.0, 800.0, 108.0), (1440.0, 900.0, 185.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Results);
        let words = one(ui, "41 % · proposed").absolute_position();
        // the tag: the smallest one that holds its words
        let tag = ElementHandle::find_by_element_type_name(ui, "Tag")
            .filter(|t| {
                let (p, s) = (t.absolute_position(), t.size());
                (p.x..p.x + s.width).contains(&(words.x + 1.0))
                    && (p.y..p.y + s.height).contains(&(words.y + 1.0))
            })
            .min_by(|a, b| a.size().width.total_cmp(&b.size().width))
            .expect("the stability tag");
        let end = tag.absolute_position().x + tag.size().width;
        let pill = one(ui, "Top group prefers C · SCO-002 (proposed)");
        let (pill, wide) = (pill.absolute_position().x, pill.size().width);
        assert!(
            end + 8.0 <= pill + 0.5,
            "at {w} × {ht} the tag ends at {end}, less than 8 px left of the pill at {pill}"
        );
        assert!(
            wide + 0.5 >= flag,
            "at {w} × {ht} the pill is {wide} px wide: too little of the flag shows"
        );
    }
}

/// A flag in Results' item analysis showed only as much as its cell held (at 1280 × 800 every
/// flag was cut), whole in the row's label alone. The selected item's flag shows whole under the
/// table, with its stability; an item with no flag shows none.
#[test]
fn req_a11_a_selected_items_flag_shows_whole_under_the_item_table() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let label = |q: &str| {
        rs.get_items()
            .iter()
            .find(|r| r.q == q)
            .map(|r| r.label.to_string())
            .expect("the item's row")
    };
    let whole = "Q07 · Top group prefers C · SCO-002 (proposed)";
    let note = "Low confidence, proposed: fires in 41 % of 1,000 bootstrap resamples; fails at \
                the lower end of its 95 % CI";
    assert!(by_label(ui, whole).is_empty(), "no item is selected yet");
    let row = one(ui, &label("Q07"));
    let (rp, rsz) = (row.absolute_position(), row.size());
    click(ui, &row);
    let (line, under) = (one(ui, whole), one(ui, note));
    let (lp, ls) = (line.absolute_position(), line.size());
    let (up, us) = (under.absolute_position(), under.size());
    // under the list, inside the table's card: the list and the card that hold the row
    let holding = |kind: &str| {
        ElementHandle::find_by_element_type_name(ui, kind)
            .filter(|e| {
                let (p, s) = (e.absolute_position(), e.size());
                (p.x..p.x + s.width).contains(&(rp.x + rsz.width / 2.0))
                    && (p.y..p.y + s.height).contains(&(rp.y + rsz.height / 2.0))
            })
            .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
            .map(|e| (e.absolute_position(), e.size()))
            .unwrap_or_else(|| panic!("the {kind} that holds the row"))
    };
    let (list, list_size) = holding("ListView");
    let (card, card_size) = holding("Card");
    assert!(
        list.y + list_size.height <= lp.y + 0.5
            && lp.y + ls.height <= up.y + 0.5
            && up.y + us.height <= card.y + card_size.height + 0.5,
        "the flag at {} and its stability at {} lie under the list's end {} and inside its card's \
         end {}",
        lp.y,
        up.y,
        list.y + list_size.height,
        card.y + card_size.height
    );
    assert!(
        ls.height >= 13.0 && us.height >= 12.0 && lp.x >= card.x && up.x >= card.x,
        "both lines are drawn"
    );
    // the strip takes its lines' height (the flag's fits one line), the list the rest
    assert!(
        ls.height <= 22.0 && list_size.height >= 3.0 * 40.0,
        "the flag's line is {} px tall, the list {} px",
        ls.height,
        list_size.height
    );
    // another flagged item: its flag and stability replace the first
    click(ui, &one(ui, &label("Q12")));
    one(ui, "Q12 · Probable mis-key: D · SCO-001");
    one(
        ui,
        "High confidence: fires in 99 % of 1,000 bootstrap resamples; holds at both ends of its \
         95 % CI",
    );
    assert!(by_label(ui, whole).is_empty() && by_label(ui, note).is_empty());
    // a flag whose stability is not assessed: its flag alone
    click(ui, &one(ui, &label("Q03")));
    one(ui, "Q03 · Too easy · little information");
    assert!(with_prefix(ui, "High confidence").is_empty());
    // an item with no flag: nothing under the table
    rs.invoke_select_item("Q01".into());
    assert_eq!(rs.get_selected_q(), "Q01");
    assert!(with_prefix(ui, "Q03 · ").is_empty() && with_prefix(ui, "Q01 · ").is_empty());
}

/// Results' item table took no keys: a row was selected with the pointer only. A clicked row
/// gives the table the keys: ↑ and ↓ move the selection, Esc clears it, and a chord goes on to
/// the window. At 1280 × 800 and 1440 × 900 the selected row stays in view, 16 px clear of the
/// list's bottom.
#[test]
fn req_a11_the_item_table_moves_its_selection_by_key_and_keeps_it_in_view() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let row = |i: usize| rs.get_items().row_data(i).expect("a row");
    let selected = || rs.get_selected_q().to_string();
    // the selected row lies inside the item list (the list under the table's header), 16 px
    // clear of its bottom
    let in_view = |i: usize| {
        let head = one(ui, "Discrimination");
        let (hp, hs) = (head.absolute_position(), head.size());
        let (top, bottom) = ElementHandle::find_by_element_type_name(ui, "ListView")
            .map(|e| (e.absolute_position(), e.size()))
            .filter(|(p, s)| {
                (p.x..p.x + s.width).contains(&(hp.x + 1.0)) && p.y >= hp.y + hs.height - 0.5
            })
            .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
            .map(|(p, s)| (p.y, p.y + s.height))
            .expect("the item list");
        let drawn = one(ui, &row(i).label);
        let (y0, y1) = (
            drawn.absolute_position().y,
            drawn.absolute_position().y + drawn.size().height,
        );
        assert!(
            y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5,
            "row {i} lies at {y0}..{y1}, not inside the list's {top}..{bottom} and 16 px above \
             its bottom"
        );
    };
    let first = one(ui, &row(0).label);
    click(ui, &first);
    assert_eq!(selected(), row(0).q.as_str());
    special(ui, Key::DownArrow);
    assert_eq!(selected(), row(1).q.as_str());
    // the strip under the table follows the selection
    assert_eq!(with_prefix(ui, &format!("{} · ", row(1).q)).len(), 1);
    special(ui, Key::UpArrow);
    special(ui, Key::UpArrow); // stays on the first row
    assert_eq!(selected(), row(0).q.as_str());
    // a chord is not the table's
    chord(ui, Key::Control, &char::from(Key::DownArrow).to_string());
    assert_eq!(selected(), row(0).q.as_str());
    special(ui, Key::Escape);
    assert_eq!(selected(), "");
    assert!(with_prefix(ui, &format!("{} · ", row(0).q)).is_empty());
    // with none selected ↓ selects the first row; down the list the selected row stays in view
    special(ui, Key::DownArrow);
    assert_eq!(selected(), row(0).q.as_str());
    for i in 1..12 {
        special(ui, Key::DownArrow);
        assert_eq!(selected(), row(i).q.as_str());
        in_view(i);
    }
    // and back up the list in a larger window
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    settle();
    in_view(11);
    for i in (0..11).rev() {
        special(ui, Key::UpArrow);
        assert_eq!(selected(), row(i).q.as_str());
        in_view(i);
    }
}

/// Results' item table ends in 16 px of space under its last row, which makes that row taller
/// than the others, and the list places the rows it shows from their average height: once the
/// last row was among them every row lay lower than ↑ and ↓ counted (40 px a row), so the last
/// rows stopped short of the 16 px above the list's bottom, or out of view. Down to the last row
/// and back up, and ↑ with no row selected (the last row, from the list's top), at 1280 × 800 and
/// 1440 × 900, the selected row stays inside the list, 16 px clear of its bottom.
#[test]
fn req_a11_the_item_table_keeps_its_last_rows_in_view_by_key() {
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let row = |i: usize| rs.get_items().row_data(i).expect("a row");
    let cut = RefCell::new(Vec::new());
    // the item list (the list under the table's header); the selected row `i` lies inside it, 16 px
    // clear of its bottom
    let check = |size: &str, way: &str, i: usize| {
        let head = one(ui, "Discrimination");
        let (hp, hs) = (head.absolute_position(), head.size());
        let (top, bottom) = ElementHandle::find_by_element_type_name(ui, "ListView")
            .map(|e| (e.absolute_position(), e.size()))
            .filter(|(p, s)| {
                (p.x..p.x + s.width).contains(&(hp.x + 1.0)) && p.y >= hp.y + hs.height - 0.5
            })
            .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
            .map(|(p, s)| (p.y, p.y + s.height))
            .expect("the item list");
        match by_label(ui, &row(i).label).first() {
            None => cut
                .borrow_mut()
                .push(format!("{size}, {way} row {i}: not drawn")),
            Some(drawn) => {
                let y0 = drawn.absolute_position().y;
                let y1 = y0 + drawn.size().height;
                if y0 < top - 0.5 || y1 > bottom - 16.0 + 0.5 {
                    cut.borrow_mut().push(format!(
                        "{size}, {way} row {i}: at {y0}..{y1}, not inside the list's \
                         {top}..{bottom} and 16 px above its bottom"
                    ));
                }
            }
        }
        (top, bottom)
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Results);
        let n = rs.get_items().row_count();
        click(ui, &one(ui, &row(0).label));
        assert_eq!(rs.get_selected_q(), row(0).q);
        let (top, bottom) = check(&size, "the first", 0);
        assert!(
            n as f32 * 40.0 > bottom - top,
            "{size}: the list shows its {n} rows at once"
        );
        for i in 1..n {
            special(ui, Key::DownArrow);
            assert_eq!(rs.get_selected_q(), row(i).q);
            check(&size, "down to", i);
        }
        for i in (0..n - 1).rev() {
            special(ui, Key::UpArrow);
            assert_eq!(rs.get_selected_q(), row(i).q);
            check(&size, "up to", i);
        }
        // with none selected ↑ takes the last row, from the list's top; ↓ then the first
        special(ui, Key::Escape);
        assert_eq!(rs.get_selected_q(), "");
        special(ui, Key::UpArrow);
        assert_eq!(rs.get_selected_q(), row(n - 1).q);
        check(&size, "none selected, up to", n - 1);
        special(ui, Key::Escape);
        special(ui, Key::DownArrow);
        assert_eq!(rs.get_selected_q(), row(0).q);
        check(&size, "none selected, down to", 0);
    }
    let cut = cut.into_inner();
    assert!(cut.is_empty(), "{}", cut.join("\n"));
}

/// With a row of Results' item table selected, the wheel could not take the list to its end, nor
/// away from a selected last row: that row, taller by the table's end space, changes the list's
/// estimated height as it comes into view or goes, and the table brought the selected row back
/// each time. At 1280 × 800 and 1440 × 900, with the first row selected the wheel over the rows
/// takes the list to its end, the last row whole 16 px above its bottom, and with the last row
/// selected back to its top, the first row there; ↓ or ↑ then shows the selected row again.
#[test]
fn req_a11_the_item_table_stays_where_the_wheel_leaves_it() {
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let row = |i: usize| rs.get_items().row_data(i).expect("a row");
    let wrong = RefCell::new(Vec::new());
    // the item list (the list under the table's header), its top and its bottom
    let list = || {
        let head = one(ui, "Discrimination");
        let (hp, hs) = (head.absolute_position(), head.size());
        let list = ElementHandle::find_by_element_type_name(ui, "ListView")
            .filter(|e| {
                let (p, s) = (e.absolute_position(), e.size());
                (p.x..p.x + s.width).contains(&(hp.x + 1.0)) && p.y >= hp.y + hs.height - 0.5
            })
            .min_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
            .expect("the item list");
        let (p, s) = (list.absolute_position(), list.size());
        (list, p.y, p.y + s.height)
    };
    // row `i` lies inside the list, `gap` px or more above its bottom
    let shown = |size: &str, what: &str, i: usize, gap: f32| {
        let (_, top, bottom) = list();
        match by_label(ui, &row(i).label).first() {
            None => wrong
                .borrow_mut()
                .push(format!("{size}, {what}: row {i} is not drawn")),
            Some(drawn) => {
                let y0 = drawn.absolute_position().y;
                let y1 = y0 + drawn.size().height;
                if y0 < top - 0.5 || y1 > bottom - gap + 0.5 {
                    wrong.borrow_mut().push(format!(
                        "{size}, {what}: row {i} at {y0}..{y1}, not inside the list's \
                         {top}..{bottom} and {gap} px above its bottom"
                    ));
                }
            }
        }
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Results);
        let n = rs.get_items().row_count();
        // the first row selected, the wheel to the end: the last row whole over the end space
        click(ui, &one(ui, &row(0).label));
        for _ in 0..80 {
            support::a11::wheel(ui, &list().0, -40.0);
        }
        assert_eq!(rs.get_selected_q(), row(0).q);
        shown(
            &size,
            "the first row selected, wheeled to the end",
            n - 1,
            16.0,
        );
        special(ui, Key::DownArrow);
        assert_eq!(rs.get_selected_q(), row(1).q);
        shown(&size, "then ↓", 1, 16.0);
        // the last row selected, the wheel to the top: the first row there
        special(ui, Key::Escape);
        special(ui, Key::UpArrow);
        assert_eq!(rs.get_selected_q(), row(n - 1).q);
        for _ in 0..80 {
            support::a11::wheel(ui, &list().0, 40.0);
        }
        assert_eq!(rs.get_selected_q(), row(n - 1).q);
        shown(&size, "the last row selected, wheeled to the top", 0, 0.0);
        special(ui, Key::UpArrow);
        assert_eq!(rs.get_selected_q(), row(n - 2).q);
        shown(&size, "then ↑", n - 2, 16.0);
        // back to the top for the next size: ↓ with none selected takes the first row
        special(ui, Key::Escape);
        special(ui, Key::DownArrow);
        assert_eq!(rs.get_selected_q(), row(0).q);
    }
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Results' item table ends in 16 px of space under its last row, which makes that row 16 px
/// taller than the others. The outline round the selected row, while the table has the keys,
/// filled the taller row: on the last row it ran down into the end space, its bottom edge 16 px
/// below the row. At 1280 × 800, the last row clicked at the list's end, the outline lies round
/// the row's 40 px: its top and bottom edges on the row, none of it in the space under it.
#[test]
fn req_a11_the_item_tables_outline_keeps_to_its_last_row() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let n = rs.get_items().row_count();
    // the item list (the list under the table's header), wheeled to its end
    let head = one(ui, "Discrimination");
    let (hp, hs) = (head.absolute_position(), head.size());
    let list = ElementHandle::find_by_element_type_name(ui, "ListView")
        .filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            (p.x..p.x + s.width).contains(&(hp.x + 1.0)) && p.y >= hp.y + hs.height - 0.5
        })
        .min_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .expect("the item list");
    for _ in 0..80 {
        support::a11::wheel(ui, &list, -40.0);
    }
    let last = rs.get_items().row_data(n - 1).expect("a row");
    click(ui, &one(ui, &last.label));
    assert_eq!(rs.get_selected_q(), last.q);
    let row = one(ui, &last.label);
    let (p, s) = (row.absolute_position(), row.size());
    let bottom = list.absolute_position().y + list.size().height;
    let focus = support::stage::rgb(ui.global::<Theme>().get_focus());
    let f = st.frame();
    let mid = p.x + s.width / 2.0;
    assert_eq!(f.at(mid, p.y + 0.5), focus, "the outline's top edge");
    assert_eq!(
        f.at(mid, p.y + s.height - 1.5),
        focus,
        "the outline's bottom edge, on the row's 40 px"
    );
    let mut under = Vec::new();
    let mut y = p.y + s.height + 0.5;
    while y < (p.y + s.height + 16.0).min(bottom - 0.5) {
        for x in [p.x + 0.5, p.x + 1.5, mid, p.x + s.width - 1.5] {
            if f.at(x, y) == focus {
                under.push(format!("({x}, {y})"));
            }
        }
        y += 1.0;
    }
    assert!(
        under.is_empty(),
        "the outline runs into the end space under the last row, at {}",
        under.join(", ")
    );
}

/// Results' item table: the list of its rows, the table's one tab stop.
fn item_list(ui: &AppWindow) -> ElementHandle {
    settle();
    ElementQuery::from_root(ui)
        .match_descendants()
        .match_id("ResultsScreen::items-keys")
        .find_first()
        .expect("the item table")
}

/// The top and end of item row `i` as drawn, if it is.
fn item_row_drawn(ui: &AppWindow, i: usize) -> Option<(f32, f32)> {
    let label = ui
        .global::<ResultsVM>()
        .get_items()
        .row_data(i)
        .expect("the row")
        .label;
    by_label(ui, &label).first().map(|e| {
        let y = e.absolute_position().y;
        (y, y + e.size().height)
    })
}

/// Item row `i` is drawn whole inside the item table's list, its end 16 px or more above the
/// list's bottom; else where it is drawn, if it is, and where the list is.
fn item_row_clear(ui: &AppWindow, i: usize) -> Result<(), String> {
    let list = item_list(ui);
    let top = list.absolute_position().y;
    let bottom = top + list.size().height;
    match item_row_drawn(ui, i) {
        Some((y0, y1)) if y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5 => Ok(()),
        other => Err(format!(
            "row {i} at {other:?}, not whole inside the list's {top}..{bottom} and 16 px above \
             its bottom"
        )),
    }
}

/// Results' item table brought the selected row back each time the list's estimated height
/// changed, unless the wheel over the rows or a drag had moved the list: the wheel over the
/// scroll bar's lane and the scroll bar's arrows move it without telling the table, and the last
/// row, taller by the table's end space, changes that height as it comes into view or goes.
/// At 1280 × 800 and 1440 × 900: with the first row selected the wheel over the scroll bar's lane
/// takes the list to its end (the last row whole, 16 px above the list's bottom), as does the
/// scroll bar's down arrow with the second row selected; with the last row selected the wheel
/// over the lane takes it to its top, as does the up arrow with the row before it selected. ↓ or
/// ↑ then shows the selected row again, 16 px clear of the list's bottom.
#[test]
fn req_a11_the_item_table_stays_where_its_scroll_bar_leaves_it() {
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let wrong = RefCell::new(Vec::new());
    // the list's right edge, top and bottom
    let list = || {
        let l = item_list(ui);
        let (p, s) = (l.absolute_position(), l.size());
        (p.x + s.width, p.y, p.y + s.height)
    };
    // row `selected` is the row selected
    let selected_is = |size: &str, what: &str, selected: usize| {
        if rs.get_selected_index() != selected as i32 {
            wrong.borrow_mut().push(format!(
                "{size}, {what}: row {} selected, not row {selected}",
                rs.get_selected_index()
            ));
        }
    };
    // row `i` is selected and lies whole inside the list, 16 px clear of its bottom
    let shown = |size: &str, what: &str, i: usize| {
        selected_is(size, what, i);
        if let Err(e) = item_row_clear(ui, i) {
            wrong.borrow_mut().push(format!("{size}, {what}: {e}"));
        }
    };
    // row `selected` is still selected, and the list is at its end: the last row whole, its end
    // 16 px above the list's bottom (the end space under it)
    let at_end = |size: &str, what: &str, selected: usize| {
        selected_is(size, what, selected);
        let (_, top, bottom) = list();
        let last = rs.get_items().row_count() - 1;
        match item_row_drawn(ui, last) {
            Some((y0, y1)) if y0 >= top - 0.5 && (y1 - (bottom - 16.0)).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the last row at {other:?}, not at the list's end ({top}..{bottom})"
            )),
        }
    };
    // row `selected` is still selected, and the list is at its top: the first row there
    let at_top = |size: &str, what: &str, selected: usize| {
        selected_is(size, what, selected);
        let (_, top, _) = list();
        match item_row_drawn(ui, 0) {
            Some((y0, _)) if (y0 - top).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the first row at {other:?}, not at the list's top {top}"
            )),
        }
    };
    // the scroll bar's lane, the list's last 14 px: a wheel turn over its middle, a click on its
    // arrows at its ends
    let lane = || {
        let (right, top, bottom) = list();
        (right - 7.0, top, bottom)
    };
    let wheel_lane = |dy: f32| {
        let (x, top, bottom) = lane();
        support::a11::wheel_at(ui, x, (top + bottom) / 2.0, dy);
    };
    let up_arrow = || {
        let (x, top, _) = lane();
        click_at(ui, x, top + 7.0);
    };
    let down_arrow = || {
        let (x, _, bottom) = lane();
        click_at(ui, x, bottom - 7.0);
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Results);
        let n = rs.get_items().row_count();
        let first = rs.get_items().row_data(0).expect("a row").label;
        click(ui, &one(ui, &first));
        shown(&size, "the first row clicked", 0);
        // the wheel over the scroll bar's lane to the end, then ↓
        for _ in 0..80 {
            wheel_lane(-40.0);
        }
        at_end(
            &size,
            "the first row selected, the wheel over the scroll bar",
            0,
        );
        special(ui, Key::DownArrow);
        shown(&size, "then ↓", 1);
        // the scroll bar's down arrow to the end (10 px a click)
        for _ in 0..150 {
            down_arrow();
        }
        at_end(
            &size,
            "the second row selected, the scroll bar's down arrow",
            1,
        );
        // the last row selected, the wheel over the scroll bar's lane to the top, then ↑
        for _ in 1..n - 1 {
            special(ui, Key::DownArrow);
        }
        shown(&size, "↓ to the last row", n - 1);
        for _ in 0..80 {
            wheel_lane(40.0);
        }
        at_top(
            &size,
            "the last row selected, the wheel over the scroll bar",
            n - 1,
        );
        special(ui, Key::UpArrow);
        shown(&size, "then ↑", n - 2);
        // the scroll bar's up arrow to the top
        for _ in 0..150 {
            up_arrow();
        }
        at_top(
            &size,
            "the row before the last selected, the scroll bar's up arrow",
            n - 2,
        );
        // the first row selected again for the next size
        special(ui, Key::Escape);
        special(ui, Key::DownArrow);
        shown(&size, "Esc, then ↓", 0);
    }
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Results' item table showed a row it brought into view with two rows above it: each ↓ at the
/// list's bottom scrolled the list by several rows, and a click on a row at the list's bottom
/// scrolled that row from under the pointer. It scrolls the list the least.
/// At 1280 × 800 and 1440 × 900, ↓ from the first row to the last: a row that lies whole in the
/// list, 16 px clear of its bottom, stays where it is, and any other ends 16 px above the list's
/// bottom (the list moves one row a step); with nothing selected and the list at its top, a click
/// on the first row not 16 px clear of the list's bottom (one the list's bottom cuts at
/// 1280 × 800) ends that row 16 px above the list's bottom.
#[test]
fn req_a11_the_item_table_scrolls_the_least_to_show_the_selected_row() {
    let h = harness();
    let ui = &h.ui;
    let rs = ui.global::<ResultsVM>();
    let mut wrong = Vec::new();
    // the list's top and bottom
    let list = || {
        let l = item_list(ui);
        (
            l.absolute_position().y,
            l.absolute_position().y + l.size().height,
        )
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        h.shell.navigate(Page::Results);
        let n = rs.get_items().row_count();
        let first = rs.get_items().row_data(0).expect("a row").label;
        click(ui, &one(ui, &first));
        let mut scrolled = 0;
        for i in 1..n {
            let before = item_row_drawn(ui, i);
            special(ui, Key::DownArrow);
            assert_eq!(rs.get_selected_index(), i as i32);
            let (top, bottom) = list();
            let after = item_row_drawn(ui, i);
            // whole in the list, 16 px clear of its bottom (as the list is now: the strip under
            // the table, shown for a flagged row, takes some of its room)
            let whole = |r: Option<(f32, f32)>| {
                r.is_some_and(|(y0, y1)| y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5)
            };
            let least = match (before, after) {
                (Some((b, _)), Some((a, _))) if whole(before) => (a - b).abs() <= 0.5,
                (_, Some((_, y1))) => {
                    scrolled += 1;
                    (y1 - (bottom - 16.0)).abs() <= 0.5
                }
                _ => false,
            };
            if !least {
                wrong.push(format!(
                    "{size}, ↓ to row {i}: at {after:?}, before the key at {before:?}, the list \
                     {top}..{bottom}"
                ));
            }
        }
        assert!(scrolled > 0, "{size}: ↓ scrolled the list");
        // nothing selected, the list wheeled to its top: a click on the first row not 16 px
        // clear of the list's bottom
        special(ui, Key::Escape);
        for _ in 0..80 {
            support::a11::wheel(ui, &item_list(ui), 40.0);
        }
        let (_, bottom) = list();
        let cut = (0..n)
            .find(|&i| item_row_drawn(ui, i).is_some_and(|(_, y1)| y1 > bottom - 16.0 + 0.5))
            .expect("a row not 16 px clear of the list's bottom");
        let (y0, y1) = item_row_drawn(ui, cut).expect("the row drawn");
        let x = {
            let l = item_list(ui);
            l.absolute_position().x + l.size().width / 3.0
        };
        click_at(ui, x, (y0 + y1.min(bottom)) / 2.0);
        assert_eq!(
            rs.get_selected_index(),
            cut as i32,
            "{size}: the row clicked"
        );
        let (_, bottom) = list();
        match item_row_drawn(ui, cut) {
            Some((_, y1)) if (y1 - (bottom - 16.0)).abs() <= 0.5 => {}
            other => wrong.push(format!(
                "{size}, a click on row {cut}, not 16 px clear of the list's bottom: at \
                 {other:?}, the list's bottom {bottom}"
            )),
        }
        // the first row selected again for the next size
        special(ui, Key::Escape);
        special(ui, Key::DownArrow);
        assert_eq!(rs.get_selected_index(), 0);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A screen reader heard nothing as ↑ and ↓ moved the selection in Results' item table: the keys
/// go to the table, which said nothing of the row they select. The table is a list named "Item
/// analysis" whose value is the selected row's label: a click, ↓ and ↑ make it the label of the
/// row they select, and Esc empties it.
#[test]
fn req_a11_the_item_table_says_the_row_its_keys_select() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let label = |i: usize| rs.get_items().row_data(i).expect("a row").label.to_string();
    // what the table says of itself: its value
    let said = || {
        let tables: Vec<_> = by_label(ui, "Item analysis")
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::List))
            .collect();
        assert_eq!(tables.len(), 1, "one list named Item analysis");
        tables[0]
            .accessible_value()
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    assert_eq!(said(), "", "no row is selected yet");
    click(ui, &one(ui, &label(0)));
    assert_eq!(said(), label(0));
    special(ui, Key::DownArrow);
    assert_eq!(said(), label(1));
    special(ui, Key::DownArrow);
    assert_eq!(said(), label(2));
    special(ui, Key::UpArrow);
    assert_eq!(said(), label(1));
    special(ui, Key::Escape);
    assert_eq!(said(), "", "Esc cleared the selection");
}

/// A figure of Results' item analysis that the core could not compute reads "–" in its cell, and
/// the row's label, which a screen reader reads out, said the same bare dash: an item every
/// student answered right was "Q01, p 1.00, r –, –". The label says "not computed" for each such
/// figure; the cells keep the dash.
#[test]
fn req_a11_an_item_row_says_what_was_not_computed() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let backend: Rc<RefCell<dyn Backend>> =
        Rc::new(RefCell::new(ManyItems(DemoBackend::new(), 29, true)));
    let shell = Shell::bind(&ui, backend);
    ui.show().expect("show");
    let ui = &ui;
    // Q01 and Q02 come after the five items flagged, among the rows the list shows
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    settle();
    shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let item = |q: &str| {
        rs.get_items()
            .iter()
            .find(|r| r.q == q)
            .expect("the item's row")
    };
    // every student answered Q01 right: its r, and so its discrimination, was not computed
    let q01 = item("Q01");
    assert_eq!(
        q01.label,
        "Q01, p 1.00, r not computed, discrimination not computed"
    );
    assert_eq!(
        (
            q01.p.as_str(),
            q01.r.as_str(),
            q01.r_ci.as_str(),
            q01.band.as_str()
        ),
        ("1.00", "–", "–", "–")
    );
    one(ui, &q01.label);
    // no student was scored on Q02: nothing was computed
    let q02 = item("Q02");
    assert_eq!(
        q02.label,
        "Q02, p not computed, r not computed, discrimination not computed"
    );
    assert_eq!(
        (q02.p.as_str(), q02.r.as_str(), q02.band.as_str()),
        ("–", "–", "–")
    );
    one(ui, &q02.label);
    // the items computed say their figures
    let q04 = item("Q04");
    assert!(
        q04.label
            .starts_with(&format!("Q04, p {}, r {}, ", q04.p, q04.r))
            && !q04.label.contains("not computed"),
        "{}",
        q04.label
    );
}

/// One dash for an empty cell of Results' item analysis: a figure not computed read "–", while
/// a stability or a flag the item has none of read "—", a dash told from the other only by its
/// length. Every empty cell of the demo's table reads "–".
#[test]
fn req_a11_the_item_tables_empty_cells_read_one_dash() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    let texts = all_texts(ui);
    let long = texts.iter().filter(|t| *t == "—").count();
    assert_eq!(long, 0, "an empty cell reads –, never —");
    assert!(
        texts.iter().any(|t| t == "–"),
        "the demo's empty cells read –"
    );
}

/// A refresh from the backend that lists fewer item rows leaves the selected row of Results' item
/// table in view. The table brings the selected row into view before the list lays out the rows
/// the refresh left, while the list's height is still the one of the rows it held: taken for the
/// height of the rows left, it would put the row lower than it lies, and the table would scroll
/// it out of the list. Sixty item rows (`ManyItems`) at 1280 × 800 and 1440 × 900, the sixth row
/// selected with ↓ from the first: ten or thirty rows go from the end, and the selected row stays
/// whole inside the list, 16 px clear of its bottom.
#[test]
fn req_a11_a_refresh_with_fewer_items_leaves_the_selected_row_in_view() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        for left in [50, 30] {
            let ui = AppWindow::new().expect("window");
            ui.global::<Theme>().set_reduce_motion(true);
            let many = Rc::new(RefCell::new(ManyItems(DemoBackend::new(), 60, false)));
            let backend: Rc<RefCell<dyn Backend>> = many.clone();
            let shell = Shell::bind(&ui, backend);
            ui.show().expect("show");
            let ui = &ui;
            ui.window().set_size(slint::LogicalSize::new(w, ht));
            settle();
            shell.navigate(Page::Results);
            let rs = ui.global::<ResultsVM>();
            assert_eq!(rs.get_items().row_count(), 60);
            // the sixth row (the first with no flag) selected with ↓ from the first
            let first = rs.get_items().row_data(0).expect("a row").label;
            click(ui, &one(ui, &first));
            for _ in 0..5 {
                special(ui, Key::DownArrow);
            }
            assert_eq!(rs.get_selected_index(), 5);
            let what = format!("{w} × {ht}, the sixth row selected");
            if let Err(e) = item_row_clear(ui, 5) {
                wrong.push(format!("{what}: {e}"));
            }
            // the backend lists fewer rows, and the screens refresh
            many.borrow_mut().1 = left;
            shell.refresh_all();
            settle();
            assert_eq!(rs.get_items().row_count(), left);
            assert_eq!(rs.get_selected_index(), 5);
            if let Err(e) = item_row_clear(ui, 5) {
                wrong.push(format!("{what}, {} rows gone: {e}", 60 - left));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Of the rows labelled as in `rows` (in their order), those `list` draws, each once: the row's
/// index, top and end.
fn rows_drawn(list: &ElementHandle, rows: &[String]) -> Vec<(usize, f32, f32)> {
    settle();
    let index: BTreeMap<&str, usize> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.as_str(), i))
        .collect();
    let mut drawn = BTreeMap::new();
    for e in list.query_descendants().find_all() {
        let Some(i) = e
            .accessible_label()
            .and_then(|l| index.get(l.as_str()).copied())
        else {
            continue;
        };
        let y = e.absolute_position().y;
        drawn.entry(i).or_insert((y, y + e.size().height));
    }
    drawn.into_iter().map(|(i, (y0, y1))| (i, y0, y1)).collect()
}

/// The page keys move the list of the rows labelled as in `rows`, at its top, where no control
/// takes them: each PageDown takes the rows a page up, 0.9 of the list's height, or the list to
/// its end, until the last row shows; End takes the list to its end, the last row's end 16 px
/// above its bottom (the end space under it); PageUp takes the rows a page down, or the list to
/// its top; Home takes it to its top, the first row where it started. What went otherwise, for
/// `what`.
fn the_page_keys_move(ui: &AppWindow, rows: &[String], what: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    let list = list_holding(ui, &rows[0]);
    let (top, bottom) = (
        list.absolute_position().y,
        list.absolute_position().y + list.size().height,
    );
    let page = 0.9 * (bottom - top);
    let last = rows.len() - 1;
    let drawn = || rows_drawn(&list, rows);
    let start = drawn()[0].1;
    let at_end = || {
        drawn()
            .last()
            .is_some_and(|&(i, _, y1)| i == last && (y1 - (bottom - 16.0)).abs() <= 0.5)
    };
    let at_top = || {
        drawn()
            .first()
            .is_some_and(|&(i, y0, _)| i == 0 && (y0 - start).abs() <= 0.5)
    };
    // where row `i` is drawn, if it is
    let row = |i: usize| drawn().into_iter().find(|r| r.0 == i).map(|r| (r.1, r.2));
    // The rows move a page if the row drawn that the page leaves in view moves a page: the lowest
    // whose end lies more than a page below the list's top (PageDown), or the highest whose top
    // lies more than a page above its bottom (PageUp). A list's labelled lines may not fill its
    // rows: with no such row, they move.
    let moves_a_page = |down: bool| {
        let before = drawn();
        let kept = if down {
            before.iter().rev().find(|r| r.2 > top + page + 0.5)
        } else {
            before.iter().find(|r| r.1 < bottom - page - 0.5)
        }
        .copied();
        special(ui, if down { Key::PageDown } else { Key::PageUp });
        let shift = if down { -page } else { page };
        let moved = match kept {
            Some((i, y0, _)) => row(i).is_some_and(|(y, _)| (y - (y0 + shift)).abs() <= 0.5),
            None => drawn() != before,
        };
        (moved, before)
    };
    let mut presses = 0;
    while drawn().last().map(|r| r.0) != Some(last) {
        let (moved, before) = moves_a_page(true);
        presses += 1;
        if !moved && !at_end() {
            wrong.push(format!(
                "{what}: PageDown took the rows drawn at {before:?} to {:?}: not a page \
                 ({page} px) up, nor the list ({top}..{bottom}) to its end",
                drawn()
            ));
        }
        // a row can be taller than a page
        if presses == 100 {
            wrong.push(format!("{what}: PageDown never showed the last row"));
            break;
        }
    }
    special(ui, Key::End);
    if !at_end() {
        wrong.push(format!(
            "{what}: after End the last row at {:?}, not 16 px above the list's bottom {bottom}",
            row(last)
        ));
    }
    let (moved, before) = moves_a_page(false);
    if !moved && !at_top() {
        wrong.push(format!(
            "{what}: PageUp took the rows drawn at {before:?} to {:?}: not a page ({page} px) \
             down, nor the list ({top}..{bottom}) to its top",
            drawn()
        ));
    }
    special(ui, Key::Home);
    if !at_top() {
        wrong.push(format!(
            "{what}: after Home the first row at {:?}, not at {start}, where it started",
            row(0)
        ));
    }
    wrong
}

/// PageUp, PageDown, Home and End did nothing: a long list moved by the wheel, the scroll bar
/// or the selection alone. They scroll Results' item table, whose rows outrun the list at
/// 1280 × 800, and leave its selection as it is: with the first row clicked (the table has the
/// keys), each PageDown takes the rows a page up, 0.9 of the list's height, until the last row
/// shows (the press that reaches the list's end, to its end); End takes the list to its end, the
/// last row 16 px above its bottom; PageUp a page down, and Home back to its top.
#[test]
fn req_a11_the_page_keys_scroll_the_item_table() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    let rows: Vec<String> = rs.get_items().iter().map(|r| r.label.to_string()).collect();
    click(ui, &one(ui, &rows[0]));
    assert_eq!(rs.get_selected_index(), 0);
    let wrong = the_page_keys_move(ui, &rows, "the item table");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(
        rs.get_selected_index(),
        0,
        "the page keys leave the selection as it is"
    );
}

/// The page keys scroll each screen's main list, where no control takes them, as they do
/// Results' item table, at 1280 × 800: the Exams table (sixteen synthetic exams), Setup's Checks
/// (twelve synthetic findings), the parallel run's differences (sixteen synthetic ones), its
/// side list when it lists no difference (twelve identity differences and a key sheet) and
/// Outcomes' B.1 table (thirty synthetic outcomes).
#[test]
fn req_a11_the_page_keys_scroll_each_screens_main_list() {
    use shell_slint::ui::{B1Row, CmpDiff, CmpLine, RemarkVM, Tone};
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    let mut wrong = Vec::new();
    let ex = ui.global::<ExamsVM>();
    let exams: Vec<_> = ex.get_rows().iter().collect();
    ex.set_rows(ModelRc::new(VecModel::from(
        (0..16)
            .map(|i| {
                let mut r = exams[i % exams.len()].clone();
                r.id = format!("exam-{i:02}").into();
                r.label = format!("Exam {i:02}").into();
                r
            })
            .collect::<Vec<_>>(),
    )));
    let rows: Vec<String> = (0..16).map(|i| format!("Exam {i:02}")).collect();
    wrong.extend(the_page_keys_move(ui, &rows, "the Exams table"));
    h.shell.navigate(Page::Setup);
    settle();
    ui.global::<SetupVM>()
        .set_lints(ModelRc::new(VecModel::from(
            (1..=12).map(setup_finding).collect::<Vec<_>>(),
        )));
    let rows: Vec<String> = (1..=12)
        .map(|i| setup_finding(i).message.to_string())
        .collect();
    wrong.extend(the_page_keys_move(ui, &rows, "Setup's Checks"));
    h.shell.navigate(Page::Results);
    settle();
    let rm = ui.global::<RemarkVM>();
    rm.set_diffs(ModelRc::new(VecModel::from(
        (1..=16)
            .map(|q| CmpDiff {
                q: format!("Q{q:02}").into(),
                booklet: format!("Booklet {q:04}").into(),
                student: format!("•••••••{q:03}").into(),
                remark: "B".into(),
                ours: "D".into(),
                status: "settled · differs".into(),
                tone: Tone::Error,
                label: format!("Difference Q{q:02}").into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    rm.set_cmp_refused(false);
    rm.set_cmp_open(true);
    let rows: Vec<String> = (1..=16).map(|q| format!("Difference Q{q:02}")).collect();
    wrong.extend(the_page_keys_move(
        ui,
        &rows,
        "the parallel run's differences",
    ));
    // no difference: the side list takes the keys
    let line = |i: usize| CmpLine {
        title: format!("booklet {i:04} with no row in Remark").into(),
        detail: format!(
            "Booklet {i:04} (scan-{i:03}.jpg page 1) · ours •••••••{i:03} · Remark no row - no \
             Remark row with this ID, and none whose answers match"
        )
        .into(),
        tone: Tone::Warning,
    };
    rm.set_diffs(ModelRc::new(VecModel::from(Vec::<CmpDiff>::new())));
    rm.set_identity(ModelRc::new(VecModel::from(
        (1..=12).map(line).collect::<Vec<_>>(),
    )));
    rm.set_cmp_key_sheets(ModelRc::new(VecModel::from(vec![line(13)])));
    let said = |prefix: &str, l: CmpLine| format!("{prefix}{}, {}", l.title, l.detail);
    let rows: Vec<String> = (1..=12)
        .map(|i| said("Identity difference: ", line(i)))
        .chain([said("Key sheets: ", line(13))])
        .collect();
    wrong.extend(the_page_keys_move(
        ui,
        &rows,
        "the parallel run's side list, with no difference",
    ));
    rm.set_cmp_open(false);
    h.shell.navigate(Page::Outcomes);
    settle();
    ui.global::<OutcomesVM>()
        .set_b1(ModelRc::new(VecModel::from(
            (0..30)
                .map(|i| B1Row {
                    number: format!("1.{i}").into(),
                    clo: format!("Outcome {i:02}").into(),
                    plo: "K1".into(),
                    methods: "Midterm".into(),
                    targeted: "70 %".into(),
                    actual: "72 %".into(),
                    comment: "Attained".into(),
                    comment_tone: Tone::Success,
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )));
    let rows: Vec<String> = (0..30)
        .map(|i| format!("1.{i} Outcome {i:02}, actual 72 %, Attained"))
        .collect();
    wrong.extend(the_page_keys_move(ui, &rows, "Outcomes' B.1 table"));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The demo backend whose results list as many item rows as the number says: the demo's 29 items
/// and, after them, invented copies of them numbered on from Q30, with no flag. With `true`, Q01
/// is an item every student answered right and Q02 one no student was scored on: what the core
/// could not compute for them is missing.
struct ManyItems(DemoBackend, usize, bool);

impl Backend for ManyItems {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.0.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.0.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.0.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.0.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.0.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.0.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.0.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.0.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.0.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        let mut r = self.0.results(exam)?;
        let demo = r.items.clone();
        r.items = demo
            .iter()
            .cycle()
            .take(self.1)
            .enumerate()
            .map(|(i, it)| {
                let mut it = it.clone();
                if i >= demo.len() {
                    it.question = i as u32 + 1;
                    it.flags.clear();
                }
                it
            })
            .collect();
        if self.2 {
            for it in &mut r.items {
                if it.question == 1 || it.question == 2 {
                    it.p = (it.question == 1).then_some(1.0);
                    it.r_ir = None;
                    it.r_ci = None;
                    it.band = None;
                }
            }
        }
        Some(r)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.0.outcomes(exam)
    }
}

// ----------------------------------------------------------------------------- B.1 rows

/// The demo backend whose TP-154 B.1 rows are the ones a test gives it.
struct B1Texts {
    demo: DemoBackend,
    rows: Vec<shell_slint::backend::Tp154Row>,
}

impl Backend for B1Texts {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.demo.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.demo.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        let mut o = self.demo.outcomes(exam)?;
        o.tp154_b1.clone_from(&self.rows);
        Some(o)
    }
}

/// `text` cut after each place a line of it may break (a space, a hyphen, a dash, a slash), each
/// piece with the spaces that follow it.
fn break_pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        if matches!(c, ' ' | '-' | '–' | '/') && next.is_some_and(|n| n != ' ') {
            let end = i + c.len_utf8();
            pieces.push(&text[start..end]);
            start = end;
        }
    }
    pieces.push(&text[start..]);
    pieces
}

/// Pieces `i..=j` as one line: without the spaces that end it.
fn line_of(pieces: &[&str], i: usize, j: usize) -> String {
    pieces[i..=j].concat().trim_end().to_string()
}

/// The fewest lines `pieces` fill in a box `width` wide, `wide` giving the one-line width of each
/// of their lines (to the next whole pixel, so a line up to 1 px wider still fits). A piece wider
/// than the box takes a line of its own.
fn fewest_lines(pieces: &[&str], width: f32, wide: &BTreeMap<String, f32>) -> usize {
    let (mut lines, mut start) = (0, 0);
    while start < pieces.len() {
        let mut end = start;
        while end + 1 < pieces.len() && wide[&line_of(pieces, start, end + 1)] <= width + 1.0 {
            end += 1;
        }
        lines += 1;
        start = end + 1;
    }
    lines
}

/// The one-line width of each of `texts` in the font the B.1 cells use (the app's sans at
/// 12 px): a pipeline stage's name on the Scan screen, which must be shown, is drawn as wide as
/// its text, to the next whole pixel.
fn one_line_widths(
    ui: &AppWindow,
    texts: &std::collections::BTreeSet<String>,
) -> BTreeMap<String, f32> {
    use shell_slint::ui::{KV, Tone};
    use slint::{ModelRc, VecModel};
    let texts: Vec<&String> = texts.iter().collect();
    let mut widths = BTreeMap::new();
    // a few at a time, so the stages' row stays inside the window
    for some in texts.chunks(4) {
        ui.global::<ScanVM>()
            .set_stages(ModelRc::new(VecModel::from(
                some.iter()
                    .map(|t| KV {
                        label: t.as_str().into(),
                        value: "1".into(),
                        tone: Tone::Neutral,
                    })
                    .collect::<Vec<_>>(),
            )));
        for t in some {
            widths.insert((*t).clone(), one(ui, t).size().width);
        }
    }
    widths
}

/// The height of one line of each of `texts` in the same font: the Outcomes screen's summary
/// line, which must be shown, is drawn as tall as its line.
fn one_line_heights(
    ui: &AppWindow,
    texts: &std::collections::BTreeSet<String>,
) -> BTreeMap<String, f32> {
    let ov = ui.global::<OutcomesVM>();
    texts
        .iter()
        .map(|t| {
            ov.set_attained_summary(t.as_str().into());
            (t.clone(), one(ui, t).size().height)
        })
        .collect()
}

/// Outcomes' B.1 rows were as tall as a count of their characters made them (a line for every 24
/// to 48, four at most): a cell whose text wrapped to more lines than counted ended in an
/// ellipsis, its last lines cut off, as the core's longest Actual level ("Pooled result blocked:
/// …", five lines in the narrowest columns) was after four. That text and the demo's widest
/// English and Arabic texts, each in every wrapping cell of a row, show whole at 1280 × 800 and
/// 1440 × 900: each cell's text box is as tall as the lines its text wraps to at its width
/// (measured in the app's font), and lies inside its row.
#[test]
fn req_a11_outcomes_b1_rows_are_as_tall_as_their_wrapped_texts() {
    use shell_slint::backend::{NqfDomain, Tp154Row};
    use std::collections::BTreeSet;
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let demo = DemoBackend::new();
    let setup = demo.exam_setup(&cs211()).expect("the demo's exam");
    let b1 = demo
        .outcomes(&cs211())
        .expect("the demo's outcomes")
        .tp154_b1;
    let backend = Rc::new(RefCell::new(B1Texts {
        demo,
        rows: b1.clone(),
    }));
    let dynamic: Rc<RefCell<dyn Backend>> = backend.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    // the demo's texts: its CLO statements, English and Arabic, and its B.1 cells
    let english: BTreeSet<String> = setup
        .clos
        .iter()
        .map(|c| c.title.clone())
        .chain(b1.iter().flat_map(|r| {
            [&r.clo, &r.methods, &r.targeted, &r.actual, &r.comment].map(String::clone)
        }))
        .collect();
    let arabic: BTreeSet<String> = setup.clos.iter().map(|c| c.title_ar.clone()).collect();
    shell.navigate(Page::Scan);
    let widest = |texts: &BTreeSet<String>| {
        one_line_widths(&ui, texts)
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a text")
            .0
    };
    // and the longest Actual level the core writes: a pooled result it withholds
    let texts = [
        widest(&english),
        widest(&arabic),
        "Pooled result blocked: sections on different key or policy versions (SCO-030); see the \
         per-section results"
            .to_string(),
    ];
    let pieces = texts.each_ref().map(|t| break_pieces(t));
    // every line each can wrap to, and how wide it is
    let lines: BTreeSet<String> = pieces
        .iter()
        .flat_map(|p| (0..p.len()).flat_map(move |i| (i..p.len()).map(move |j| line_of(p, i, j))))
        .collect();
    let wide = one_line_widths(&ui, &lines);
    // a line is taller than its lowest piece alone, less the pixel it is rounded up to
    shell.navigate(Page::Outcomes);
    let alone: BTreeSet<String> = pieces
        .iter()
        .flatten()
        .map(|p| p.trim_end().to_string())
        .collect();
    let tall = one_line_heights(&ui, &alone);
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        for (text, p) in texts.iter().zip(&pieces) {
            // a row of its own, every wrapping cell carrying it
            backend.borrow_mut().rows = vec![Tp154Row {
                domain: NqfDomain::Knowledge,
                number: "1.1".into(),
                clo: text.clone(),
                plo: "K1".into(),
                methods: text.clone(),
                targeted: text.clone(),
                actual: text.clone(),
                comment: text.clone(),
            }];
            shell.navigate(Page::Outcomes);
            let line = p
                .iter()
                .map(|q| tall[q.trim_end()] - 1.0)
                .fold(f32::INFINITY, f32::min);
            let r = one(&ui, &format!("1.1 {text}, actual {text}, {text}"));
            let (rp, rs) = (r.absolute_position(), r.size());
            let cells: Vec<_> = by_label(&ui, text)
                .into_iter()
                .filter(|c| {
                    let (q, s) = (c.absolute_position(), c.size());
                    let (cx, cy) = (q.x + s.width / 2.0, q.y + s.height / 2.0);
                    (rp.x..rp.x + rs.width).contains(&cx) && (rp.y..rp.y + rs.height).contains(&cy)
                })
                .collect();
            assert_eq!(
                cells.len(),
                5,
                "at {w} × {ht} the wrapping cells of {text:?}"
            );
            for c in cells {
                let (q, s) = (c.absolute_position(), c.size());
                let n = fewest_lines(p, s.width, &wide);
                assert!(
                    s.height >= n as f32 * line,
                    "at {w} × {ht} {text:?} wraps to {n} lines, each over {line} px, in a {} × \
                     {} box",
                    s.width,
                    s.height
                );
                assert!(
                    q.y >= rp.y - 0.5 && q.y + s.height <= rp.y + rs.height + 0.5,
                    "at {w} × {ht} {text:?} lies at {}..{}, outside its row {}..{}",
                    q.y,
                    q.y + s.height,
                    rp.y,
                    rp.y + rs.height
                );
            }
        }
    }
}

/// A CLO's mapping note of 94 characters: a CLO measured by scattered questions, while answers
/// wait in Review.
const LONG_CLO_NOTE: &str = "Q1, Q4, Q7, Q10, Q13, Q16, Q19, Q22, Q25, Q28, Q31, Q34 · 12 items · \
                             weight 11.5 · provisional";

/// Outcomes' CLO rows were 54 px whatever their mapping note: a CLO measured by scattered
/// questions has a long one, and while answers wait in Review it ends in " · provisional", so it
/// wrapped to a third line that ran out of its row, over the row below. At 1280 × 800, a CLO's
/// note of 94 characters, provisional, shows whole: its row grows to hold every text it draws,
/// the other rows stay 54 px, each row starts where the one above it ends, and the list still
/// shows the five rows whole, as it showed five rows of 54 px.
#[test]
fn req_a11_outcomes_clo_rows_grow_to_hold_a_long_note() {
    use shell_slint::ui::CloRow;
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Outcomes);
    let ov = ui.global::<OutcomesVM>();
    let mut rows: Vec<CloRow> = ov.get_clos().iter().collect();
    assert_eq!(rows.len(), 5, "the demo's CLOs");
    let note = LONG_CLO_NOTE;
    assert_eq!(note.chars().count(), 94);
    rows[1].note = note.into();
    ov.set_clos(ModelRc::new(VecModel::from(rows.clone())));
    // the list: the innermost scroll view that holds the first row
    let first = one(ui, &rows[0].label).absolute_position();
    let list = ElementHandle::find_by_element_type_name(ui, "ScrollView")
        .filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            (p.x..p.x + s.width).contains(&(first.x + 1.0))
                && (p.y..p.y + s.height).contains(&(first.y + 1.0))
        })
        .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
        .expect("the CLO list");
    let (lp, ls) = (list.absolute_position(), list.size());
    let mut top = lp.y;
    for r in &rows {
        let row = one(ui, &r.label);
        let (p, s) = (row.absolute_position(), row.size());
        assert!(
            (p.y - top).abs() <= 0.5,
            "{}'s row starts at {}, not where the row above it ends, {top}",
            r.code,
            p.y
        );
        top = p.y + s.height;
        for t in row.query_descendants().match_inherits("Text").find_all() {
            let (q, z) = (t.absolute_position(), t.size());
            assert!(
                lies_inside(&t, &row),
                "{}: a text at {}..{} leaves its row at {}..{}",
                r.code,
                q.y,
                q.y + z.height,
                p.y,
                p.y + s.height
            );
        }
        if r.note == note {
            assert!(s.height > 54.5, "{}'s row stays {} px", r.code, s.height);
        } else {
            assert!(
                (s.height - 54.0).abs() <= 0.5,
                "{}'s row is {} px, not 54",
                r.code,
                s.height
            );
        }
    }
    assert!(
        top <= lp.y + ls.height + 0.5,
        "the rows end at {top}, below the list's bottom at {}",
        lp.y + ls.height
    );
}

/// While answers wait in Review, each CLO's note and each Actual level of B.1 ends in the word
/// provisional. At 1440 × 900 it wrapped: under each note a third line, and in B.1 a second in
/// every row, so the demo's last row was cut through its letters. Drawn in the app's fonts, four
/// notes stay on one line (the fifth, thin evidence, takes two) and the last row shows whole.
#[test]
fn req_a11_outcomes_hold_the_word_provisional_at_1440() {
    use shell_slint::screenshot::{HEIGHT, WIDTH};
    let st = support::stage::stage(WIDTH, HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Outcomes);
    st.frame();
    let clos: Vec<_> = ui.global::<OutcomesVM>().get_clos().iter().collect();
    let notes: Vec<f32> = clos
        .iter()
        .map(|c| {
            assert!(c.note.ends_with("provisional"), "{}", c.note);
            // the note: the lowest of the row's texts furthest right
            let row = one(ui, &c.label);
            let texts = row.query_descendants().match_inherits("Text").find_all();
            texts
                .iter()
                .map(|t| (t.absolute_position(), t.size().height))
                .max_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)))
                .expect("the note")
                .1
        })
        .collect();
    assert!(
        notes[..4].iter().all(|h| *h < 20.0) && notes[4] < 34.0,
        "the notes are {notes:?} px tall"
    );
    let last = one(ui, "π 79 % · μ 75 % (provisional)");
    let (end, tall) = (
        last.absolute_position().y + last.size().height,
        last.size().height,
    );
    let foot = with_prefix(ui, "Footnote: ")[0].1.absolute_position().y;
    assert!(
        tall < 20.0 && end <= foot,
        "the last row's Actual level is {tall} px tall and ends at {end}, the footnote at {foot}"
    );
}

/// However many CLO notes wrap to a third line, the CLO list grows by two lines of a note at most
/// before it scrolls, so the B.1 table below keeps its least height, three rows, and the screen
/// ends in the window, its status bar whole: at 1280 × 800 with five CLOs and at 1280 × 880 with
/// seven, the most the list shows before it scrolls, each CLO with a note of 94 characters.
#[test]
fn req_a11_outcomes_long_notes_leave_the_b1_table_its_least_height() {
    use shell_slint::ui::CloRow;
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Outcomes);
    let ov = ui.global::<OutcomesVM>();
    let demo: Vec<CloRow> = ov.get_clos().iter().collect();
    let b1 = ov.get_b1().iter().find(|r| !r.header).expect("a B.1 row");
    let b1_label = format!(
        "{} {}, actual {}, {}",
        b1.number, b1.clo, b1.actual, b1.comment
    );
    for (height, n) in [(800.0, 5), (880.0, 7)] {
        ui.window()
            .set_size(slint::LogicalSize::new(1280.0, height));
        ov.set_clos(ModelRc::new(VecModel::from(
            (0..n)
                .map(|i| {
                    let mut r = demo[i % demo.len()].clone();
                    r.code = format!("CLO{}", i + 1).into();
                    r.label = format!("CLO{} {}", i + 1, r.label).into();
                    r.note = LONG_CLO_NOTE.into();
                    r
                })
                .collect::<Vec<_>>(),
        )));
        let first = one(ui, &b1_label).absolute_position();
        let list = ElementHandle::find_by_element_type_name(ui, "ScrollView")
            .filter(|e| {
                let (p, s) = (e.absolute_position(), e.size());
                (p.x..p.x + s.width).contains(&(first.x + 1.0))
                    && (p.y..p.y + s.height).contains(&(first.y + 1.0))
            })
            .min_by(|a, b| a.size().height.total_cmp(&b.size().height))
            .expect("the B.1 table");
        assert!(
            list.size().height >= 3.0 * 34.0 - 0.5,
            "at 1280 × {height} with {n} CLOs the B.1 table is {} px, under three rows",
            list.size().height
        );
        let bar = ElementHandle::find_by_element_type_name(ui, "StatusBar")
            .next()
            .expect("the status bar");
        let end = bar.absolute_position().y + bar.size().height;
        assert!(
            end <= height + 0.5,
            "at 1280 × {height} with {n} CLOs the status bar ends at {end}, out of the window"
        );
    }
}

/// Outcomes' CLO list scrolls once its rows are taller than it: with more CLOs than it shows (five
/// in a window under 880 px tall, seven from 880 px), or with as many whose notes wrap past the two
/// lines it grows by. Scrolled to its end, its last row lay on the list's bottom edge, where the
/// tables end with 16 px of space under their last row, and a screen reader heard only "list".
/// One list is named "CLO attainment", after its card. At 1280 × 800 and 1440 × 900, scrolled to
/// its end by the mouse wheel, its last row ends 16 px above its bottom: with eight CLOs (synthetic
/// copies of the demo's), the list as tall as the rows it shows and 8 px, and with as many CLOs as
/// it shows, each with a note of 90 characters. The demo's five CLOs fit: the list does not scroll,
/// and it is as tall as its rows and 8 px under them.
#[test]
fn req_a11_outcomes_clo_list_ends_with_its_last_row_whole() {
    use shell_slint::ui::CloRow;
    use slint::{ModelRc, VecModel};
    let h = harness();
    let ui = &h.ui;
    h.shell.navigate(Page::Outcomes);
    let ov = ui.global::<OutcomesVM>();
    let demo: Vec<CloRow> = ov.get_clos().iter().collect();
    assert_eq!(demo.len(), 5, "the demo's CLOs");
    // `n` copies of the demo's CLOs, each named for its place, with the demo's notes or `note`
    let copies = |n: usize, note: Option<&str>| -> Vec<CloRow> {
        (0..n)
            .map(|i| {
                let mut r = demo[i % demo.len()].clone();
                r.code = format!("CLO{}", i + 1).into();
                r.label = format!("CLO{} {}", i + 1, r.label).into();
                if let Some(note) = note {
                    r.note = note.into();
                }
                r
            })
            .collect()
    };
    // the list holding `rows`, wheeled to its top and then to its end: whether it scrolled, how
    // far above the list's bottom its last row ends, and the list's height
    let at_end = |rows: &[CloRow]| -> (bool, f32, f32) {
        ov.set_clos(ModelRc::new(VecModel::from(rows.to_vec())));
        // the card's title is a text of the same words
        let lists: Vec<_> = by_label(ui, "CLO attainment")
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::List))
            .collect();
        assert_eq!(lists.len(), 1, "one list named CLO attainment");
        let list = &lists[0];
        let (top, height) = (list.absolute_position().y, list.size().height);
        // where the first row starts: none once it is scrolled wholly out of view
        let first = || {
            by_label(ui, &rows[0].label)
                .first()
                .map(|e| e.absolute_position().y)
        };
        for _ in 0..20 {
            support::a11::wheel(ui, list, 40.0);
        }
        assert!(
            first().is_some_and(|y| (y - top).abs() <= 0.5),
            "at its top the list's first row starts at {:?}, not at the list's top {top}",
            first()
        );
        for _ in 0..20 {
            support::a11::wheel(ui, list, -40.0);
        }
        let last = one(ui, &rows[rows.len() - 1].label);
        let end = last.absolute_position().y + last.size().height;
        (
            first().is_none_or(|y| y < top - 0.5),
            top + height - end,
            height,
        )
    };
    for (w, ht, shown) in [(1280.0, 800.0, 5_usize), (1440.0, 900.0, 7)] {
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        let (scrolled, gap, _) = at_end(&demo);
        assert!(
            !scrolled,
            "at {w} × {ht} the list of the demo's CLOs scrolls"
        );
        assert!(
            (gap - 8.0).abs() <= 0.5,
            "at {w} × {ht} the list of the demo's CLOs ends {gap} px under its last row, not 8"
        );
        let (scrolled, gap, height) = at_end(&copies(8, None));
        assert!(
            scrolled,
            "at {w} × {ht} the list of eight CLOs does not scroll"
        );
        assert!(
            (height - (shown as f32 * 54.0 + 8.0)).abs() <= 0.5,
            "at {w} × {ht} the list of eight CLOs is {height} px, not {shown} rows of 54 px and 8"
        );
        assert!(
            (gap - 16.0).abs() <= 0.5,
            "at {w} × {ht} with eight CLOs, scrolled to its end, the list's last row ends {gap} px \
             above its bottom, not 16"
        );
        let (scrolled, gap, _) = at_end(&copies(shown, Some(LONG_CLO_NOTE)));
        assert!(
            scrolled,
            "at {w} × {ht} the list of {shown} CLOs with long notes does not scroll"
        );
        assert!(
            (gap - 16.0).abs() <= 0.5,
            "at {w} × {ht} with {shown} CLOs whose notes are long, scrolled to its end, the list's \
             last row ends {gap} px above its bottom, not 16"
        );
    }
}

/// Resolves every open item of `exam` through the demo backend: the first option, "not on
/// roster" or an acknowledgement, whichever the item takes.
fn resolve_every_open_item(demo: &RefCell<DemoBackend>, exam: &ExamId) {
    use shell_slint::backend::ReviewKind;
    for lane in Lane::ALL {
        let open: Vec<_> = demo
            .borrow()
            .review_queue(exam, lane)
            .groups
            .iter()
            .flat_map(|g| &g.items)
            .map(|i| (i.id, i.kind))
            .collect();
        for (id, kind) in open {
            let decision = match kind {
                ReviewKind::Identity => Decision::NotOnRoster,
                ReviewKind::Notice => Decision::Acknowledge,
                ReviewKind::Mark | ReviewKind::BlindVerify | ReviewKind::Form => {
                    Decision::Option(0)
                }
            };
            demo.borrow_mut()
                .apply(
                    exam,
                    id,
                    ReviewAction::Resolve {
                        decision,
                        accepted_suggestion: false,
                        note: String::new(),
                    },
                )
                .expect("the item resolved");
        }
    }
    let open: u32 = demo
        .borrow()
        .review_queue(exam, Lane::Marks)
        .lanes
        .iter()
        .map(|l| l.open)
        .sum();
    assert_eq!(open, 0, "every item resolved");
}

/// The demo's CLO notes and its B.1 summary said its verdicts were provisional while answers wait
/// in Review, but its B.1 Actual level cells did not, as the core's do with "(provisional)" after
/// the figures. While answers wait, each B.1 row's Actual level ends in " (provisional)", shown
/// in the first row's cell; once every item is resolved, none says provisional, and neither does
/// a CLO's note.
#[test]
fn req_a11_the_demo_b1_says_provisional_while_answers_wait_in_review() {
    let h = harness();
    let ui = &h.ui;
    let shown = || {
        h.shell.navigate(Page::Outcomes);
        let ov = ui.global::<OutcomesVM>();
        let actual: Vec<String> = ov
            .get_b1()
            .iter()
            .filter(|r| !r.header)
            .map(|r| r.actual.to_string())
            .collect();
        let notes: Vec<String> = ov.get_clos().iter().map(|c| c.note.to_string()).collect();
        (actual, notes)
    };
    let (actual, notes) = shown();
    assert_eq!(actual.len(), 5, "the demo's B.1 rows");
    assert!(
        notes.iter().all(|n| n.ends_with(" · provisional")),
        "{notes:?}"
    );
    for a in &actual {
        assert!(a.ends_with(" (provisional)"), "a B.1 Actual level: {a:?}");
    }
    one(ui, &actual[0]);
    resolve_every_open_item(&h.demo, &cs211());
    let (actual, notes) = shown();
    for t in actual.iter().chain(&notes) {
        assert!(!t.contains("provisional"), "{t:?}, every item resolved");
    }
}

// ------------------------------------------------------------------------------------ about

/// Whether `e` lies wholly inside `outer` (half a pixel either way).
fn lies_inside(e: &ElementHandle, outer: &ElementHandle) -> bool {
    let (p, s) = (e.absolute_position(), e.size());
    let (q, t) = (outer.absolute_position(), outer.size());
    p.x >= q.x - 0.5
        && p.y >= q.y - 0.5
        && p.x + s.width <= q.x + t.width + 0.5
        && p.y + s.height <= q.y + t.height + 0.5
}

#[test]
fn req_a11_about_mizan_opens_a_card_that_escape_closes() {
    // Settings showed no About Mizan: not the toolkit's badge, which its licence asks the app to
    // show, nor the typeface's licence, nor the folder of Mizan's own data. About Mizan… in the
    // top bar opens a card with them, its close button has the keyboard, and Escape or the close
    // button closes it with the keyboard back on About Mizan….
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    assert!(by_label(ui, "About Mizan").is_empty(), "no card at first");
    click(ui, &one(ui, "About Mizan…"));
    let card = one(ui, "About Mizan");
    assert_eq!(card.accessible_role(), Some(AccessibleRole::Groupbox));
    let close = "Close About Mizan (Esc)";
    assert_eq!(
        one(ui, close).accessible_role(),
        Some(AccessibleRole::Button)
    );
    let build = ui.global::<App>().get_build().to_string();
    assert!(!build.is_empty(), "the window knows its build");
    for text in [
        close,
        "Version",
        build.as_str(),
        "#MadeWithSlint",
        "Typeface: IBM Plex, under the SIL Open Font License.",
        "Mizan's own data",
        "Holds your settings and this computer's signing key.",
    ] {
        let on_card = by_label(ui, text)
            .into_iter()
            .filter(|e| lies_inside(e, &card))
            .count();
        assert_eq!(on_card, 1, "{text:?} on the card");
    }
    // the close button has the keyboard: Escape closes the card
    special(ui, Key::Escape);
    assert!(by_label(ui, "About Mizan").is_empty(), "Escape closes it");
    // About Mizan… has the keyboard back: Return opens the card again
    special(ui, Key::Return);
    one(ui, "About Mizan");
    click(ui, &one(ui, close));
    assert!(
        by_label(ui, "About Mizan").is_empty(),
        "the close button closes it"
    );
    special(ui, Key::Return);
    one(ui, "About Mizan");
}

/// The fewest pixels of a focus ring a frame shows where a control has the keyboard: the ring is
/// 2 px wide all round the control, hundreds of pixels round the smallest.
const RING: usize = 40;

/// How many pixels of `frame` are drawn in a focus ring's colour: `Theme.focus`, or
/// `Theme.nav-focus` in the navigation rail.
fn ring_pixels(ui: &AppWindow, frame: &support::stage::Frame) -> usize {
    let theme = ui.global::<Theme>();
    let rings = [
        support::stage::rgb(theme.get_focus()),
        support::stage::rgb(theme.get_nav_focus()),
    ];
    (0..frame.height)
        .flat_map(|y| (0..frame.width).map(move |x| (x, y)))
        .filter(|&(x, y)| rings.contains(&frame.at(x as f32, y as f32)))
        .count()
}

#[test]
fn req_a11_shift_tab_out_of_about_mizan_shows_where_the_keyboard_went() {
    // Shift+Tab from the card's close button, its first control, took the keyboard to the
    // card's own Escape scope, which draws no ring: nothing on screen showed where it was. It
    // goes on to the control before the card, whose ring shows.
    let st = support::stage::stage(1280, 800, false);
    let ui = &st.ui;
    click(ui, &tab(ui, "Settings"));
    click(ui, &one(ui, "About Mizan…"));
    settle();
    let rings = ring_pixels(ui, &st.frame());
    assert!(rings >= RING, "the close button's ring: {rings} pixels");
    shift_tab(ui);
    settle();
    let rings = ring_pixels(ui, &st.frame());
    assert!(
        rings >= RING,
        "Shift+Tab from the close button: {rings} pixels of a ring"
    );
}

#[test]
fn req_a11_about_mizan_shows_the_toolkits_badge_whole() {
    // The toolkit's badge needs about 106 px, more than the Settings cards have to spare in the
    // smallest window. In it and in the nominal one the card floats between the top bar and the
    // status bar, with the badge inside it, as tall as the toolkit draws it.
    use shell_slint::screenshot::{HEIGHT, MIN_HEIGHT, MIN_WIDTH, WIDTH};
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    for (w, hgt) in [(MIN_WIDTH, MIN_HEIGHT), (WIDTH, HEIGHT)] {
        ui.window().set_size(slint::PhysicalSize::new(w, hgt));
        let what = format!("at {w} × {hgt}");
        click(ui, &one(ui, "About Mizan…"));
        let card = one(ui, "About Mizan");
        let badge = one(ui, "#MadeWithSlint");
        let bar = ElementHandle::find_by_element_type_name(ui, "StatusBar")
            .next()
            .unwrap_or_else(|| panic!("{what}: no status bar"));
        let (p, s) = (card.absolute_position(), card.size());
        assert!(
            p.x >= 0.0 && p.y >= 0.0 && p.x + s.width <= w as f32 + 0.5,
            "{what}: the card at ({}, {}) size {}x{} is outside the window",
            p.x,
            p.y,
            s.width,
            s.height
        );
        assert!(
            p.y + s.height <= bar.absolute_position().y + 0.5,
            "{what}: the card ends at y {}, below the status bar's top",
            p.y + s.height
        );
        assert!(
            lies_inside(&badge, &card),
            "{what}: the badge is in the card"
        );
        assert!(
            badge.size().height >= 48.0,
            "{what}: the badge is {} px tall",
            badge.size().height
        );
        special(ui, Key::Escape);
        assert!(by_label(ui, "About Mizan").is_empty(), "{what}: closed");
    }
}

#[test]
fn req_a11_about_mizan_shows_the_folder_of_mizans_own_data() {
    // Nothing in the window named the folder that holds Mizan's own data, the settings and this
    // computer's signing key. The card names it as the window writes paths, and with a file
    // manager its button shows it there; the button's name says whose folder it shows, apart
    // from the exams folder's button.
    use shell_slint::host::Prefs;
    use support::harness::FakeHost;
    support::synthetic_exam::private_key_dir();
    let data = omr_app::keys::key_dir().expect("a folder for Mizan's own data");
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    click(ui, &one(ui, "About Mizan…"));
    let card = one(ui, "About Mizan");
    let path = one(ui, &shell_slint::bind::home_path(&data));
    assert!(lies_inside(&path, &card), "the folder is named on the card");
    let label = format!(
        "{} (Mizan's own data)",
        ui.global::<App>().get_reveal_label()
    );
    assert!(
        by_label(ui, &label).is_empty(),
        "no file manager, no button"
    );
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    let button = one(ui, &label);
    assert_eq!(button.accessible_role(), Some(AccessibleRole::Button));
    assert!(lies_inside(&button, &card), "the button is on the card");
    click(ui, &button);
    assert_eq!(*host.revealed.borrow(), vec![data]);
}

#[test]
fn req_a11_the_exam_folder_button_says_it_keeps_a_copy_of_the_scans() {
    // The drawer's button said the exam's folder holds its exports, and not that it keeps a copy
    // of the exam's scans.
    use shell_slint::host::Prefs;
    use support::harness::FakeHost;
    let h = harness();
    let ui = &h.ui;
    let host = FakeHost::new();
    h.shell.set_host(host.host(Prefs::default()));
    assert_eq!(
        one(ui, "Open exam folder")
            .accessible_description()
            .as_deref(),
        Some(
            "Shows the folder of this exam, with its exports and its copy of the scans, in the \
             file manager"
        )
    );
}

#[test]
fn req_a11_about_mizan_says_when_its_data_has_no_folder() {
    // A backend that names no folder for Mizan's own data (the refusal tests' names none, as an
    // account with no data folder has none): the card's button shows nothing in the file
    // manager and says why on the status line, not that an exam is being graded.
    use shell_slint::host::Prefs;
    use support::harness::FakeHost;
    let (ui, shell) = refusing();
    let host = FakeHost::new();
    shell.set_host(host.host(Prefs::default()));
    click(&ui, &tab(&ui, "Settings"));
    click(&ui, &one(&ui, "About Mizan…"));
    let label = format!(
        "{} (Mizan's own data)",
        ui.global::<App>().get_reveal_label()
    );
    click(&ui, &one(&ui, &label));
    assert!(host.revealed.borrow().is_empty(), "nothing is shown");
    assert_eq!(
        ui.global::<App>().get_message(),
        "This account has no folder for Mizan's own data"
    );
}

/// The demo backend with the exams folder and the folder of Mizan's own data a test gives it:
/// the exams folder written as the status bar writes it, and Mizan's own (`None`: this account
/// has none).
struct Folders {
    demo: DemoBackend,
    exams: String,
    data: Option<std::path::PathBuf>,
}

impl Backend for Folders {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        let mut d = self.demo.dashboard();
        d.workspace.clone_from(&self.exams);
        d
    }
    fn workspace_dir(&self) -> Option<std::path::PathBuf> {
        Some(std::path::PathBuf::from(&self.exams))
    }
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        self.data.clone()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.demo.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.demo.outcomes(exam)
    }
}

/// Settings in a window of `w` × `h` on [`Folders`], with the file dialogs and the file manager
/// the desktop app has, so the exams folder's row has Change… and the file manager's button under
/// it. The test installs the testing platform first, once for all its windows.
fn settings_with_folders(
    exams: &str,
    data: Option<&str>,
    w: u32,
    h: u32,
) -> (AppWindow, Rc<Shell>) {
    use shell_slint::host::Prefs;
    use support::harness::FakeHost;
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let backend = Rc::new(RefCell::new(Folders {
        demo: DemoBackend::new(),
        exams: exams.into(),
        data: data.map(std::path::PathBuf::from),
    }));
    let dynamic: Rc<RefCell<dyn Backend>> = backend;
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    shell.set_host(FakeHost::new().host(Prefs::default()));
    ui.window().set_size(slint::PhysicalSize::new(w, h));
    click(&ui, &tab(&ui, "Settings"));
    (ui, shell)
}

/// A folder redirected to a network share as Windows writes it, 120 characters long and with no
/// space: the toolkit breaks no line between its names, a backslash before a letter being no
/// place to break at.
const LONG_FOLDER: &str = concat!(
    r"\\fileserver\RedirectedUserProfiles",
    r"\CollegeOfComputerScienceAndInformationTechnology",
    r"\FacultyAndStaff\AppData\Roaming\omr",
);

/// The top and the bottom of the window's status bar, settled.
fn status_bar_edges(ui: &AppWindow) -> (f32, f32) {
    settle();
    let bar = ElementHandle::find_by_element_type_name(ui, "StatusBar")
        .next()
        .expect("a status bar");
    let y = bar.absolute_position().y;
    (y, y + bar.size().height)
}

#[test]
fn req_a11_about_mizan_wraps_a_long_folder_inside_its_card() {
    // A folder of Mizan's own data with no space in it, as one redirected to a network share is:
    // its row broke the path nowhere inside its names, so at 1280 × 800 it ran out of the 440 px
    // card and past the window's edge. It wraps inside the card, onto as many lines as it needs,
    // and the card holds them above the status bar.
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    assert_eq!(LONG_FOLDER.chars().count(), 120);
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _shell) =
        settings_with_folders(r"~\OMR Exams", Some(LONG_FOLDER), MIN_WIDTH, MIN_HEIGHT);
    let ui = &ui;
    click(ui, &one(ui, "About Mizan…"));
    let card = one(ui, "About Mizan");
    let path = one(ui, LONG_FOLDER);
    let (p, s) = (path.absolute_position(), path.size());
    let (q, t) = (card.absolute_position(), card.size());
    assert!(
        lies_inside(&path, &card),
        "the folder at x {}..{}, y {}..{} leaves the card at x {}..{}, y {}..{}",
        p.x,
        p.x + s.width,
        p.y,
        p.y + s.height,
        q.x,
        q.x + t.width,
        q.y,
        q.y + t.height
    );
    // a line of the card's own size of text: its version's label
    let version = by_label(ui, "Version")
        .into_iter()
        .find(|v| lies_inside(v, &card))
        .expect("the card's version");
    let line = version.size().height;
    assert!(
        s.height >= 2.0 * line - 0.5,
        "the folder on one line of {line} px: {} px tall, {} px wide",
        s.height,
        s.width
    );
    assert!(
        q.y + t.height <= status_bar_edges(ui).0 + 0.5,
        "the card ends at y {}, below the status bar's top",
        q.y + t.height
    );
}

#[test]
fn req_a11_a_long_exams_folder_leaves_the_switches_their_text() {
    // An exams folder whose path takes two lines in Settings' About card, in a 1280 × 800 window
    // with the folder's buttons under it, as the desktop app shows them: the cards had no room for
    // the second line, so the Review card's switches were squeezed below their text, each
    // description running into what follows it. Given with no space in it, the path wrapped no
    // narrower than its longest part and ran out of its card toward the Grading card. The path
    // wraps inside its card, every switch keeps the height its label and description need, the
    // cards scrolling instead, and the status bar stays at the window's foot.
    use shell_slint::screenshot::{HEIGHT, MIN_HEIGHT, MIN_WIDTH, WIDTH};
    i_slint_backend_testing::init_no_event_loop();
    for exams in [
        r"…\Department of Computer Science\OMR Exams",
        r"D:\ComputerScienceDepartment\OMRExamsSpring2026",
    ] {
        for (w, h) in [(MIN_WIDTH, MIN_HEIGHT), (WIDTH, HEIGHT)] {
            let (ui, _shell) = settings_with_folders(exams, None, w, h);
            let ui = &ui;
            let what = format!("{exams:?} at {w} × {h}");
            let label = one(ui, "Exams folder");
            let card = ElementHandle::find_by_element_type_name(ui, "Card")
                .find(|c| lies_inside(&label, c))
                .unwrap_or_else(|| panic!("{what}: no card holds the exams folder"));
            let path = one(ui, exams);
            let (p, s) = (path.absolute_position(), path.size());
            let (q, t) = (card.absolute_position(), card.size());
            assert!(
                lies_inside(&path, &card),
                "{what}: the folder at x {}..{}, y {}..{} leaves its card at x {}..{}, y {}..{}",
                p.x,
                p.x + s.width,
                p.y,
                p.y + s.height,
                q.x,
                q.x + t.width,
                q.y,
                q.y + t.height
            );
            let switches: Vec<_> = ElementHandle::find_by_element_type_name(ui, "Switch").collect();
            assert!(switches.len() >= 4, "{what}: Settings' switches");
            for switch in switches {
                let name = switch.accessible_label().unwrap_or_default();
                let (q, t) = (switch.absolute_position(), switch.size());
                for text in switch.query_descendants().match_inherits("Text").find_all() {
                    let (p, s) = (text.absolute_position(), text.size());
                    assert!(
                        lies_inside(&text, &switch),
                        "{what}: a text of {name:?} at y {}..{} leaves the switch at y {}..{}",
                        p.y,
                        p.y + s.height,
                        q.y,
                        q.y + t.height
                    );
                }
            }
            let end = status_bar_edges(ui).1;
            assert!(
                (end - h as f32).abs() <= 0.5,
                "{what}: the status bar ends at y {end}, not at the window's foot"
            );
        }
    }
}

#[test]
fn req_a11_about_mizan_says_this_account_has_no_data_folder() {
    // With no folder for Mizan's own data (an account with no APPDATA, or no HOME), its row in
    // About Mizan was left empty, as though the card had forgotten it. The row says there is
    // none.
    use shell_slint::screenshot::{HEIGHT, WIDTH};
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _shell) = settings_with_folders(r"~\OMR Exams", None, WIDTH, HEIGHT);
    let ui = &ui;
    click(ui, &one(ui, "About Mizan…"));
    let card = one(ui, "About Mizan");
    let none = one(ui, "No folder for this account");
    assert!(lies_inside(&none, &card), "the row is on the card");
    let label = one(ui, "Mizan's own data");
    assert!(
        (none.absolute_position().y - label.absolute_position().y).abs() <= 0.5,
        "said beside \"Mizan's own data\""
    );
}

/// What the top bar shows right of the rail, settled: each labelled text and control by its
/// label, with its left edge and its width (a label met again keeps its first place).
fn top_bar(ui: &AppWindow) -> BTreeMap<String, (f32, f32)> {
    settle();
    let theme = ui.global::<Theme>();
    let (rail, bar) = (theme.get_nav_rail_width(), theme.get_top_bar_height());
    let mut shown = BTreeMap::new();
    for e in ElementQuery::from_root(ui).match_descendants().find_all() {
        let Some(label) = e.accessible_label().filter(|l| !l.is_empty()) else {
            continue;
        };
        let (p, s) = (e.absolute_position(), e.size());
        if e.computed_opacity() > 0.0 && s.width > 0.0 && p.x >= rail && p.y + s.height / 2.0 < bar
        {
            shown.entry(label.to_string()).or_insert((p.x, s.width));
        }
    }
    shown
}

#[test]
fn req_a11_a_long_course_or_exam_name_gives_way_first_in_the_top_bar() {
    // A course or an exam named at length (synthetic names) kept its whole width in the top
    // bar's trail, so at 1280 × 800 the bar's buttons were squeezed or pushed out of the window
    // instead. The first part shown, the course or else the exam, gives way first: it ends in
    // "…", down to 72 px and no further, and every other text and control of the bar keeps its
    // width, inside the window. A long exam under a long course still pushed the controls out,
    // as only the first part gave way: the second part shown gives way next, down to 72 px too.
    let h = harness();
    let ui = &h.ui;
    let app = ui.global::<App>();
    let (own_course, own_exam) = (app.get_course(), app.get_assessment());
    let course = "BIO 330 Introduction to Biostatistics and Research Methods for Students of the \
                  Health and Life Sciences";
    let exam = "Second Midterm Examination of the First Term, Sections 1 to 4, with the Make-up \
                Session";
    let pages = [
        Page::Setup,
        Page::Scan,
        Page::Review,
        Page::Results,
        Page::Outcomes,
    ];
    for page in pages {
        // the course named at length; an exam with no course code, named at length
        for (shown_course, shown_exam, long) in [(course, None, course), ("", Some(exam), exam)] {
            let what = format!("{page:?}, {long}");
            ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
            app.set_course(own_course.clone());
            app.set_assessment(own_exam.clone());
            h.shell.navigate(page);
            let before = top_bar(ui);
            app.set_course(shown_course.into());
            if let Some(e) = shown_exam {
                app.set_assessment(e.into());
            }
            let after = top_bar(ui);
            let Some(&(_, w)) = after.get(long) else {
                panic!("{what}: the name is not in the top bar: {after:?}");
            };
            assert!(w >= 72.0 - 0.5, "{what}: the name is {w} px wide");
            for (label, &(x1, w1)) in &after {
                assert!(
                    x1 + w1 <= 1280.5,
                    "{what}: {label} ends at x {} past the window",
                    x1 + w1
                );
                if let Some(&(_, w0)) = before.get(label)
                    && label != long
                {
                    assert!(
                        (w1 - w0).abs() <= 0.5,
                        "{what}: {label} is {w1} px wide, was {w0}"
                    );
                }
            }
            // in a window wide enough for the whole name it is wider: here it was cut
            ui.window().set_size(slint::LogicalSize::new(3200.0, 800.0));
            let whole = top_bar(ui)[long].1;
            assert!(w < whole - 1.0, "{what}: {w} px of its {whole}");
        }
    }
    // a course and an exam both named at length, 120 characters each: the course is cut to 72 px
    // and no further, then the exam gives way next, down to 72 px, and every other text and
    // control of the bar keeps its width, inside the window
    let long_course = "BIO 330 Introduction to Biostatistics and Research Methods for Students of \
                       the Health and Life Sciences, Honours Section";
    let long_exam = "Second Midterm Examination of the First Term, Sections 1 to 4, with the \
                     Make-up Session and the Deferred Sittings in May";
    for page in pages {
        let what = format!("{page:?}, both named at length");
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        app.set_course(own_course.clone());
        app.set_assessment(own_exam.clone());
        h.shell.navigate(page);
        let before = top_bar(ui);
        app.set_course(long_course.into());
        app.set_assessment(long_exam.into());
        let after = top_bar(ui);
        // a name cut to nothing is not in the bar at all
        let w = after.get(long_course).map_or(0.0, |&(_, w)| w);
        assert!((w - 72.0).abs() <= 0.5, "{what}: the course is {w} px wide");
        let w = after.get(long_exam).map_or(0.0, |&(_, w)| w);
        assert!(w >= 72.0 - 0.5, "{what}: the exam is {w} px wide");
        for (label, &(x1, w1)) in &after {
            assert!(
                x1 + w1 <= 1280.5,
                "{what}: {label} ends at x {} past the window",
                x1 + w1
            );
            if let Some(&(_, w0)) = before.get(label)
                && label != long_course
                && label != long_exam
            {
                assert!(
                    (w1 - w0).abs() <= 0.5,
                    "{what}: {label} is {w1} px wide, was {w0}"
                );
            }
        }
        // in a window wide enough for the whole exam it is wider: here it was cut
        ui.window().set_size(slint::LogicalSize::new(3200.0, 800.0));
        let whole = top_bar(ui)[long_exam].1;
        assert!(w < whole - 1.0, "{what}: the exam is {w} px of its {whole}");
    }
}

#[test]
fn req_a11_an_exam_with_no_course_code_starts_its_trail_where_a_course_would() {
    // An exam with no course code leaves the trail's first part empty, and that part still took
    // about 17 px (its "/" separator, the gap before it and the empty text), so the exam's name
    // began right of where a course code begins. A part left out takes no room: on Setup, Scan,
    // Review, Results and Outcomes the exam's name starts where the course code does.
    let h = harness();
    let ui = &h.ui;
    let app = ui.global::<App>();
    let (course, exam) = (app.get_course(), app.get_assessment());
    for page in [
        Page::Setup,
        Page::Scan,
        Page::Review,
        Page::Results,
        Page::Outcomes,
    ] {
        app.set_course(course.clone());
        app.set_assessment(exam.clone());
        h.shell.navigate(page);
        let Some(&(at_course, _)) = top_bar(ui).get(course.as_str()) else {
            panic!("{page:?}: the course is not in the top bar");
        };
        app.set_course("".into());
        let Some(&(at_exam, _)) = top_bar(ui).get(exam.as_str()) else {
            panic!("{page:?}: the exam is not in the top bar");
        };
        assert!(
            (at_exam - at_course).abs() <= 0.5,
            "{page:?}: the exam starts at x {at_exam}, the course at x {at_course}"
        );
    }
}

// ------------------------------------------------------------------------------------ exams keys

/// The Exams table's row of the exam with the course code `code`.
fn exam_row(ui: &AppWindow, code: &str) -> ElementHandle {
    let rows: Vec<ElementHandle> = with_prefix(ui, &format!("{code} "))
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .collect();
    assert_eq!(rows.len(), 1, "one row of {code} in the Exams table");
    rows.into_iter().next().unwrap()
}

/// The Exams table's list: the one tab stop of its rows.
fn exams_list(ui: &AppWindow) -> ElementHandle {
    settle();
    ElementQuery::from_root(ui)
        .match_descendants()
        .match_id("ExamsScreen::table-keys")
        .find_first()
        .expect("the Exams table")
}

/// The focus outlines the Exams table draws, each once, by their height.
fn exams_focus_heights(ui: &AppWindow) -> Vec<f32> {
    settle();
    let mut seen = BTreeMap::new();
    for e in ElementQuery::from_root(ui)
        .match_descendants()
        .match_type_name("RowFocus")
        .find_all()
    {
        let (p, s) = (e.absolute_position(), e.size());
        seen.insert(((p.x * 4.0) as i64, (p.y * 4.0) as i64), s.height);
    }
    seen.into_values().collect()
}

/// The course of the exam selected (the one the other screens show).
fn course(ui: &AppWindow) -> String {
    ui.global::<App>().get_course().to_string()
}

/// Close details, clicked, goes with the drawer it closes, and the table takes the keyboard:
/// Enter opens the details again. With the exam hidden by a status chip, nothing is selected
/// then: the focus outline goes round the whole list until ↓ selects the first row.
#[test]
fn req_a11_the_table_takes_the_keys_from_close_details() {
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_drawer_open());
    click(ui, &one(ui, "Close details (Esc)"));
    assert!(!ex.get_drawer_open());
    special(ui, Key::Return);
    assert!(ex.get_drawer_open(), "Enter opens the details again");
    // Setup lists ENGL 102 alone: CS 211, still in the drawer, has no row
    click(ui, &one(ui, "Setup, 1"));
    assert_eq!(ex.get_selected(), -1);
    click(ui, &one(ui, "Close details (Esc)"));
    let list = exams_list(ui).size().height;
    assert_eq!(
        exams_focus_heights(ui),
        [list],
        "the outline round the list"
    );
    special(ui, Key::DownArrow);
    assert!(course(ui).starts_with("ENGL 102"), "{}", course(ui));
    assert_eq!(
        exams_focus_heights(ui),
        [56.0],
        "the outline round ENGL 102's row"
    );
}

/// Escape in the drawer closes it, and the table takes the keyboard back from the drawer's
/// button that had it: Tab from the table reaches Close details, Escape closes the drawer, and ↓
/// still moves the selection.
#[test]
fn req_a11_the_table_takes_the_keys_from_escape_in_the_drawer() {
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    click(ui, &exam_row(ui, "CS 211"));
    special(ui, Key::Tab);
    special(ui, Key::Escape);
    assert!(!ex.get_drawer_open(), "Escape closes the drawer");
    special(ui, Key::DownArrow);
    assert!(course(ui).starts_with("MATH 101"), "{}", course(ui));
}

/// Show all exams goes with the empty table it fills, and the table takes the keyboard: ↓
/// moves the selection.
#[test]
fn req_a11_the_table_takes_the_keys_from_show_all_exams() {
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    click(ui, &one(ui, "Search exams and courses"));
    type_text(ui, "zzz");
    special(ui, Key::Return);
    assert_eq!(ex.get_rows().row_count(), 0);
    click(ui, &one(ui, "Show all exams"));
    assert_eq!(ex.get_rows().row_count(), 8);
    special(ui, Key::DownArrow);
    assert!(course(ui).starts_with("MATH 101"), "{}", course(ui));
}

/// The selected exam stays in view, clear of the list's last 16 px (the table's end space,
/// under its last row). At 1280 × 800 the table shows fewer rows than the demo's eight; ↓ from
/// CS 211 to ISLM 101, the last, scrolls the list until that row is whole inside it, its end at
/// least 16 px above the list's bottom, as is each row on the way.
#[test]
fn req_a11_the_selected_exam_stays_in_view() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::PhysicalSize::new(1280, 800));
    let list = exams_list(ui);
    assert!(
        list.size().height < 8.0 * 56.0,
        "the list holds the eight rows: {}",
        list.size().height
    );
    let ex = ui.global::<ExamsVM>();
    click(ui, &exam_row(ui, "CS 211"));
    for _ in 0..7 {
        special(ui, Key::DownArrow);
        let code = ex
            .get_rows()
            .row_data(ex.get_selected() as usize)
            .expect("the selected exam's row")
            .code;
        let row = exam_row(ui, &code);
        assert_eq!(row.accessible_item_selected(), Some(true));
        settle();
        let top = list.absolute_position().y;
        let bottom = top + list.size().height;
        let y = row.absolute_position().y;
        let end = y + row.size().height;
        assert!(
            y >= top - 0.5 && end <= bottom - 16.0 + 0.5,
            "{code}'s row from y {y} to {end}, the list from {top} to {bottom}: not whole inside \
             it, 16 px clear of its bottom"
        );
    }
    assert!(course(ui).starts_with("ISLM 101"), "{}", course(ui));
}

/// The demo's eight exams and as many invented copies of them after them as the number says (new
/// IDs, course codes TEST 108 on, the demo's exams over again past eight): an Exams table that
/// scrolls in a window of any size.
struct ManyExams(DemoBackend, usize);

impl Backend for ManyExams {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        let mut d = self.0.dashboard();
        let copies: Vec<_> = d
            .exams
            .iter()
            .cycle()
            .take(self.1)
            .enumerate()
            .map(|(i, e)| {
                let mut e = e.clone();
                e.id = ExamId(format!("exam-{}", 108 + i));
                e.course_code = format!("TEST {}", 108 + i);
                e
            })
            .collect();
        d.exams.extend(copies);
        d
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.0.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.0.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.0.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.0.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.0.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        self.0.review_item(exam, item)
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.0.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.0.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.0.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.0.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.0.outcomes(exam)
    }
}

/// The Exams table scrolls freely with an exam selected. The table brought the selected
/// exam back each time the list's estimated height changed, and it changes as the last row,
/// taller by the table's end space, comes into view or goes: the list could not be scrolled to
/// its end, nor away from it. Sixteen exams (`ManyExams`), at 1280 × 800 and 1440 × 900, the
/// drawer closed: with the first or the second exam selected the wheel over the rows, a drag of
/// the scroll bar's thumb and its down arrow each take the list to its end (the last row whole,
/// 16 px above the list's bottom); with the last exam or the one before it selected, the wheel
/// over the scroll bar's lane and its up arrow take it to its top. ↓ or ↑ then shows the selected
/// exam again, 16 px clear of the list's bottom, also when the list is wheeled 60 px back from
/// its end, where the row before the last ends 12 px above the list's bottom, and ↓ selects it.
#[test]
fn req_a11_the_exams_table_stays_where_the_scroll_leaves_it() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let backend: Rc<RefCell<dyn Backend>> = Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 8)));
    let _shell = Shell::bind(&ui, backend);
    ui.show().expect("show");
    let ui = &ui;
    let ex = ui.global::<ExamsVM>();
    let n = ex.get_rows().row_count();
    assert_eq!(n, 16, "the demo's exams and their copies");
    let wrong = RefCell::new(Vec::new());
    // the list's left and right edges, top and bottom
    let list = || {
        let l = exams_list(ui);
        let (p, s) = (l.absolute_position(), l.size());
        (p.x, p.x + s.width, p.y, p.y + s.height)
    };
    // the top and end of row `i` as drawn, if it is
    let drawn = |i: usize| {
        let label = ex.get_rows().row_data(i).expect("a row").label;
        by_label(ui, &label)
            .into_iter()
            .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
            .map(|e| {
                let y = e.absolute_position().y;
                (y, y + e.size().height)
            })
    };
    // row `i` is selected and lies whole inside the list, 16 px clear of its bottom
    let shown = |size: &str, what: &str, i: usize| {
        let (.., top, bottom) = list();
        if ex.get_selected() != i as i32 {
            wrong.borrow_mut().push(format!(
                "{size}, {what}: row {} selected, not row {i}",
                ex.get_selected()
            ));
        }
        match drawn(i) {
            Some((y0, y1)) if y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5 => {}
            Some((y0, y1)) => wrong.borrow_mut().push(format!(
                "{size}, {what}: row {i} at {y0}..{y1}, not inside the list's {top}..{bottom} \
                 and 16 px above its bottom"
            )),
            None => wrong
                .borrow_mut()
                .push(format!("{size}, {what}: row {i} is not drawn")),
        }
    };
    // row `selected` is still selected, and the list is at its end: the last row whole, its end
    // 16 px above the list's bottom (the end space under it)
    let at_end = |size: &str, what: &str, selected: usize| {
        let (.., top, bottom) = list();
        if ex.get_selected() != selected as i32 {
            wrong.borrow_mut().push(format!(
                "{size}, {what}: row {} selected, not row {selected}",
                ex.get_selected()
            ));
        }
        match drawn(n - 1) {
            Some((y0, y1)) if y0 >= top - 0.5 && (y1 - (bottom - 16.0)).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the last row at {other:?}, not at the list's end ({top}..{bottom})"
            )),
        }
    };
    // row `selected` is still selected, and the list is at its top: the first row there
    let at_top = |size: &str, what: &str, selected: usize| {
        let (.., top, _) = list();
        if ex.get_selected() != selected as i32 {
            wrong.borrow_mut().push(format!(
                "{size}, {what}: row {} selected, not row {selected}",
                ex.get_selected()
            ));
        }
        match drawn(0) {
            Some((y0, _)) if (y0 - top).abs() <= 0.5 => {}
            other => wrong.borrow_mut().push(format!(
                "{size}, {what}: the first row at {other:?}, not at the list's top {top}"
            )),
        }
    };
    // the scroll bar's lane, the list's last 14 px, and its two arrows at its ends
    let lane = || {
        let (_, right, top, bottom) = list();
        (right - 7.0, top, bottom)
    };
    let up_arrow = || {
        let (x, top, _) = lane();
        click_at(ui, x, top + 7.0);
    };
    let down_arrow = || {
        let (x, _, bottom) = lane();
        click_at(ui, x, bottom - 7.0);
    };
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        let size = format!("{w} × {ht}");
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        // the first exam selected; its details closed, the table keeps the keys and the scroll
        // bar is clear of the drawer
        click(ui, &exam_row(ui, "CS 211"));
        click(ui, &one(ui, "Close details (Esc)"));
        assert!(!ex.get_drawer_open());
        shown(&size, "the first exam clicked", 0);
        // the wheel over the rows to the end, then ↓
        for _ in 0..40 {
            support::a11::wheel(ui, &exams_list(ui), -40.0);
        }
        at_end(&size, "the first exam selected, the wheel over the rows", 0);
        special(ui, Key::DownArrow);
        shown(&size, "then ↓", 1);
        // the scroll bar's down arrow to the end
        for _ in 0..80 {
            down_arrow();
        }
        at_end(
            &size,
            "the second exam selected, the scroll bar's down arrow",
            1,
        );
        // the last exam selected, the wheel over the scroll bar's lane to the top, then ↑
        for _ in 1..n - 1 {
            special(ui, Key::DownArrow);
        }
        shown(&size, "↓ to the last exam", n - 1);
        for _ in 0..40 {
            let (x, top, bottom) = lane();
            support::a11::wheel_at(ui, x, (top + bottom) / 2.0, 40.0);
        }
        at_top(
            &size,
            "the last exam selected, the wheel over the scroll bar",
            n - 1,
        );
        special(ui, Key::UpArrow);
        shown(&size, "then ↑", n - 2);
        // the scroll bar's up arrow to the top
        for _ in 0..80 {
            up_arrow();
        }
        at_top(
            &size,
            "the exam before the last selected, the up arrow",
            n - 2,
        );
        // the first exam selected, the list at its top: the scroll bar's thumb, at the top of its
        // lane, dragged down to the window's bottom edge
        for _ in 0..n - 2 {
            special(ui, Key::UpArrow);
        }
        shown(&size, "↑ to the first exam", 0);
        let (x, top, _) = lane();
        support::a11::drag_at(ui, (x, top + 24.0), (x, ht - 1.0));
        at_end(
            &size,
            "the first exam selected, a drag of the scroll bar's thumb",
            0,
        );
        // ↓ to the third exam from the end, the list wheeled to its end and 60 px back: the row
        // before the last ends 12 px above the list's bottom, in its last 16 px; ↓ onto it shows
        // it 16 px clear
        for _ in 0..n - 3 {
            special(ui, Key::DownArrow);
        }
        shown(&size, "↓ to the third exam from the end", n - 3);
        for _ in 0..40 {
            support::a11::wheel(ui, &exams_list(ui), -40.0);
        }
        support::a11::wheel(ui, &exams_list(ui), 60.0);
        let (.., bottom) = list();
        let end = drawn(n - 2).map(|(_, y1)| y1);
        assert!(
            end.is_some_and(|y1| y1 > bottom - 16.0 + 0.5 && y1 <= bottom),
            "{size}: the row before the last ends at {end:?}, not in the list's last 16 px \
             (bottom {bottom})"
        );
        special(ui, Key::DownArrow);
        shown(&size, "then ↓ onto the row before the last", n - 2);
        // back to the first exam for the next size
        for _ in 0..n {
            special(ui, Key::UpArrow);
        }
        shown(&size, "↑ back to the first exam", 0);
    }
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The selected exam is in view when the Exams table fills again: Show all exams after a
/// search that found nothing, and All after a status chip that hid the exam, give the list its
/// rows back with the exam selected, and its row lies whole inside the list, 16 px clear of its
/// bottom. Sixteen exams (`ManyExams`) at 1280 × 800 and 1440 × 900, with the first, the second
/// or the eighth selected. The table placed the rows as the list had laid out the rows it had
/// before, but the list lays out the new rows first: it scrolled the exam's row out of the list,
/// or cut it at the top.
#[test]
fn req_a11_the_selected_exam_is_in_view_when_the_table_fills_again() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        for pick in ["CS 211", "MATH 101", "ISLM 101"] {
            for refill in ["Show all exams", "All"] {
                let ui = AppWindow::new().expect("window");
                ui.global::<Theme>().set_reduce_motion(true);
                let backend: Rc<RefCell<dyn Backend>> =
                    Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 8)));
                let _shell = Shell::bind(&ui, backend);
                ui.show().expect("show");
                let ui = &ui;
                ui.window().set_size(slint::LogicalSize::new(w, ht));
                settle();
                let ex = ui.global::<ExamsVM>();
                let n = ex.get_rows().row_count();
                assert_eq!(n, 16, "the demo's exams and their copies");
                // `pick` selected with ↓ from the first exam, its details closed
                click(ui, &exam_row(ui, "CS 211"));
                click(ui, &one(ui, "Close details (Esc)"));
                while !course(ui).starts_with(pick) {
                    special(ui, Key::DownArrow);
                }
                let selected = ex.get_selected();
                if refill == "Show all exams" {
                    click(ui, &one(ui, "Search exams and courses"));
                    type_text(ui, "zzz");
                    special(ui, Key::Return);
                    assert_eq!(ex.get_rows().row_count(), 0);
                    click(ui, &one(ui, "Show all exams"));
                } else {
                    // Setup lists ENGL 102 and its copy alone
                    click(ui, &one(ui, "Setup, 2"));
                    assert_eq!(ex.get_selected(), -1);
                    click(ui, &one(ui, &format!("All, {n}")));
                }
                assert_eq!(ex.get_rows().row_count(), n);
                assert_eq!(ex.get_selected(), selected, "{pick} selected again");
                if let Err(e) = exam_row_clear(ui, selected as usize) {
                    wrong.push(format!("{w} × {ht}, {pick} selected, then {refill}: {e}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A refresh from the backend that lists fewer exams leaves the selected exam in view. The
/// table brings the selected exam into view before the list lays out the rows the refresh left,
/// while the list's height is still the one of the rows it held: taken for the height of the rows
/// left, it put the exam's row lower than it lies, and the table scrolled it out of the list.
/// Forty copies of the demo's exams (`ManyExams`) at 1280 × 800 and 1440 × 900, the seventh or the
/// eighth exam selected near the list's bottom: three or ten copies go, and its row stays whole
/// inside the list, 16 px clear of its bottom.
#[test]
fn req_a11_a_refresh_with_fewer_exams_leaves_the_selected_exam_in_view() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for (w, ht, selected, left) in [
        (1280.0, 800.0, 6, 37),
        (1280.0, 800.0, 6, 30),
        (1440.0, 900.0, 7, 37),
    ] {
        let ui = AppWindow::new().expect("window");
        ui.global::<Theme>().set_reduce_motion(true);
        let many = Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 40)));
        let backend: Rc<RefCell<dyn Backend>> = many.clone();
        let shell = Shell::bind(&ui, backend);
        ui.show().expect("show");
        let ui = &ui;
        ui.window().set_size(slint::LogicalSize::new(w, ht));
        settle();
        let ex = ui.global::<ExamsVM>();
        // the exam selected with ↓ from the first, its details closed
        click(ui, &exam_row(ui, "CS 211"));
        click(ui, &one(ui, "Close details (Esc)"));
        for _ in 0..selected {
            special(ui, Key::DownArrow);
        }
        assert_eq!(ex.get_selected(), selected as i32);
        let what = format!("{w} × {ht}, the exam in row {selected} selected");
        if let Err(e) = exam_row_clear(ui, selected) {
            wrong.push(format!("{what}: {e}"));
        }
        // the backend lists fewer copies, and the screens refresh
        many.borrow_mut().1 = left;
        shell.refresh_all();
        settle();
        assert_eq!(ex.get_rows().row_count(), 8 + left);
        assert_eq!(ex.get_selected(), selected as i32);
        if let Err(e) = exam_row_clear(ui, selected) {
            wrong.push(format!("{what}, {} copies gone: {e}", 40 - left));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Row `i` of the Exams table is drawn whole inside the list, its end 16 px or more above the
/// list's bottom; else where it is drawn, if it is, and where the list is.
fn exam_row_clear(ui: &AppWindow, i: usize) -> Result<(), String> {
    let list = exams_list(ui);
    let top = list.absolute_position().y;
    let bottom = top + list.size().height;
    let label = ui
        .global::<ExamsVM>()
        .get_rows()
        .row_data(i)
        .expect("the row")
        .label;
    let row = by_label(ui, &label)
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .map(|e| {
            let y = e.absolute_position().y;
            (y, y + e.size().height)
        });
    match row {
        Some((y0, y1)) if y0 >= top - 0.5 && y1 <= bottom - 16.0 + 0.5 => Ok(()),
        other => Err(format!(
            "row {i} at {other:?}, not whole inside the list's {top}..{bottom} and 16 px above \
             its bottom"
        )),
    }
}

/// A new window size leaves the selected exam in view, wherever the list was scrolled: its
/// row lies whole inside the list, 16 px clear of its bottom. 108 exams (`ManyExams`), the first,
/// the sixth, the twenty-first, the fifty-fifth or the last selected, the list wheeled to its top
/// or to its end, and the window taken from 1280 × 800 to 1440 × 900, back again, or 60 px
/// shorter. The list goes to rows far from the ones it shows by its estimate of a row's height,
/// which the last row, taller by the table's end space, raises while it is shown: the table aimed
/// at the exam's row as the rows it showed lay, and the list put the row out of the list or cut
/// it. Nor does the list scroll further than 56 px a row before it shows the last row: the last
/// exam, brought in from the list's top, ended at the list's bottom.
#[test]
fn req_a11_a_new_window_size_leaves_the_selected_exam_in_view() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for (from, to) in [
        ((1280.0, 800.0), (1440.0, 900.0)),
        ((1440.0, 900.0), (1280.0, 800.0)),
        ((1440.0, 900.0), (1440.0, 840.0)),
    ] {
        for selected in [0, 5, 20, 54, 107] {
            for to_end in [false, true] {
                let ui = AppWindow::new().expect("window");
                ui.global::<Theme>().set_reduce_motion(true);
                let backend: Rc<RefCell<dyn Backend>> =
                    Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 100)));
                let _shell = Shell::bind(&ui, backend);
                ui.show().expect("show");
                let ui = &ui;
                ui.window()
                    .set_size(slint::LogicalSize::new(from.0, from.1));
                settle();
                let ex = ui.global::<ExamsVM>();
                let n = ex.get_rows().row_count();
                assert_eq!(n, 108, "the demo's exams and their copies");
                // the exam selected with ↓ from the first, its details closed
                click(ui, &exam_row(ui, "CS 211"));
                click(ui, &one(ui, "Close details (Esc)"));
                for _ in 0..selected {
                    special(ui, Key::DownArrow);
                }
                assert_eq!(ex.get_selected(), selected as i32);
                // the wheel over the rows takes the list to its top or to its end
                for _ in 0..20 {
                    let dy = if to_end { -1000.0 } else { 1000.0 };
                    support::a11::wheel(ui, &exams_list(ui), dy);
                }
                let what = format!(
                    "{} × {} to {} × {}, row {selected} selected, the list at its {}",
                    from.0,
                    from.1,
                    to.0,
                    to.1,
                    if to_end { "end" } else { "top" }
                );
                let list = exams_list(ui);
                let (top, bottom) = (
                    list.absolute_position().y,
                    list.absolute_position().y + list.size().height,
                );
                let edge = if to_end { n - 1 } else { 0 };
                let label = ex.get_rows().row_data(edge).expect("a row").label;
                let at_edge = by_label(ui, &label)
                    .into_iter()
                    .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
                    .is_some_and(|e| {
                        let y = e.absolute_position().y;
                        if to_end {
                            (y + e.size().height - (bottom - 16.0)).abs() <= 0.5
                        } else {
                            (y - top).abs() <= 0.5
                        }
                    });
                assert!(at_edge, "{what}: the wheel did not take the list there");
                ui.window().set_size(slint::LogicalSize::new(to.0, to.1));
                settle();
                if let Err(e) = exam_row_clear(ui, selected) {
                    wrong.push(format!("{what}: {e}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// ↓ and ↑ bring the exam they select into view from far away: its row lies whole inside
/// the list, 16 px clear of its bottom. 108 exams (`ManyExams`) at 1280 × 800 and 1440 × 900: the
/// list wheeled to its end, far below the selected exam, then ↓ or ↑; or wheeled to its top, then
/// ↑, or ↓ onto the last exam, which ends 16 px above the list's bottom, its end space under it.
/// From the list's end the table aimed at the exam's row as the rows the list showed lay, and the
/// list, going there by its estimate of a row's height, which the last row raises, put the row
/// out of the list or cut it.
#[test]
fn req_a11_the_arrow_keys_bring_the_selected_exam_from_far_away() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for (w, ht) in [(1280.0, 800.0), (1440.0, 900.0)] {
        // the exam selected first, whether the wheel takes the list to its end, and the key
        for (selected, to_end, k) in [
            (0, true, Key::DownArrow),
            (5, true, Key::DownArrow),
            (20, true, Key::DownArrow),
            (54, true, Key::DownArrow),
            (6, true, Key::UpArrow),
            (21, true, Key::UpArrow),
            (55, true, Key::UpArrow),
            (107, false, Key::UpArrow),
            (55, false, Key::UpArrow),
            (106, false, Key::DownArrow),
        ] {
            let ui = AppWindow::new().expect("window");
            ui.global::<Theme>().set_reduce_motion(true);
            let backend: Rc<RefCell<dyn Backend>> =
                Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 100)));
            let _shell = Shell::bind(&ui, backend);
            ui.show().expect("show");
            let ui = &ui;
            ui.window().set_size(slint::LogicalSize::new(w, ht));
            settle();
            let ex = ui.global::<ExamsVM>();
            assert_eq!(ex.get_rows().row_count(), 108);
            // the exam selected with ↓ from the first, its details closed
            click(ui, &exam_row(ui, "CS 211"));
            click(ui, &one(ui, "Close details (Esc)"));
            for _ in 0..selected {
                special(ui, Key::DownArrow);
            }
            for _ in 0..20 {
                let dy = if to_end { -1000.0 } else { 1000.0 };
                support::a11::wheel(ui, &exams_list(ui), dy);
            }
            let next = if k == Key::DownArrow {
                selected + 1
            } else {
                selected - 1
            };
            let what = format!(
                "{w} × {ht}, row {selected} selected, the list wheeled to its {}, then {}",
                if to_end { "end" } else { "top" },
                if k == Key::DownArrow { "↓" } else { "↑" }
            );
            assert!(
                exam_row_clear(ui, next).is_err(),
                "{what}: row {next} was in view before the key"
            );
            special(ui, k);
            assert_eq!(ex.get_selected(), next as i32);
            if let Err(e) = exam_row_clear(ui, next) {
                wrong.push(format!("{what}: {e}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A page key leaves the list where it put it. The tables bring the selected row back into
/// view whenever the list's height changes: after a page key had taken it out of view, a new
/// window size would pull the list back to it. At 1280 × 800, the first item row of Results'
/// item table clicked, then PageDown twice, and the first of sixteen exams (`ManyExams`) clicked,
/// then PageDown: the selected row is out of view, and at 1440 × 900 the rows the list shows lie
/// where they lay below its top, the selected row still out of view. Then ↓ selects the second
/// row, which comes into view, and once the wheel has taken the list to its end, 1280 × 800
/// brings that row back into view, as a new height did before the page key.
#[test]
fn req_a11_a_page_key_leaves_the_list_where_it_put_it() {
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for table in ["the item table", "the Exams table"] {
        let ui = AppWindow::new().expect("window");
        ui.global::<Theme>().set_reduce_motion(true);
        let backend: Rc<RefCell<dyn Backend>> = if table == "the item table" {
            Rc::new(RefCell::new(DemoBackend::new()))
        } else {
            Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 8)))
        };
        let shell = Shell::bind(&ui, backend);
        ui.show().expect("show");
        let ui = &ui;
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        settle();
        let (rows, list): (Vec<String>, fn(&AppWindow) -> ElementHandle) = if table
            == "the item table"
        {
            shell.navigate(Page::Results);
            let rs = ui.global::<ResultsVM>();
            let rows: Vec<String> = rs.get_items().iter().map(|r| r.label.to_string()).collect();
            click(ui, &one(ui, &rows[0]));
            assert_eq!(rs.get_selected_index(), 0);
            special(ui, Key::PageDown);
            special(ui, Key::PageDown);
            (rows, item_list)
        } else {
            let ex = ui.global::<ExamsVM>();
            let rows: Vec<String> = ex.get_rows().iter().map(|r| r.label.to_string()).collect();
            assert_eq!(rows.len(), 16);
            click(ui, &exam_row(ui, "CS 211"));
            click(ui, &one(ui, "Close details (Esc)"));
            assert_eq!(ex.get_selected(), 0);
            special(ui, Key::PageDown);
            (rows, exams_list)
        };
        // the rows the list shows, each with its top below the list's top
        let shown = || {
            let l = list(ui);
            let top = l.absolute_position().y;
            rows_drawn(&l, &rows)
                .into_iter()
                .map(|(i, y0, _)| (i, y0 - top))
                .collect::<Vec<_>>()
        };
        let before = shown();
        if before.first().is_none_or(|r| r.0 == 0) {
            wrong.push(format!(
                "{table}: PageDown left the selected row in view: {before:?}"
            ));
            continue;
        }
        ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
        settle();
        let after = shown();
        let moved: Vec<_> = before
            .iter()
            .filter(|(i, y)| {
                after
                    .iter()
                    .find(|r| r.0 == *i)
                    .is_none_or(|r| (r.1 - y).abs() > 0.5)
            })
            .collect();
        if !moved.is_empty() || after.first().is_none_or(|r| r.0 == 0) {
            wrong.push(format!(
                "{table}: at 1440 × 900 the rows below the list's top at {after:?}, at \
                 1280 × 800 at {before:?}"
            ));
        }
        // ↓ selects the next row, which comes into view; once the wheel has taken the list away
        // from it, a new height brings it back, as before the page key
        special(ui, Key::DownArrow);
        let item_table = table == "the item table";
        let selected = if item_table {
            ui.global::<ResultsVM>().get_selected_index()
        } else {
            ui.global::<ExamsVM>().get_selected()
        };
        let clear = if item_table {
            item_row_clear
        } else {
            exam_row_clear
        };
        if selected != 1 {
            wrong.push(format!("{table}: ↓ selected row {selected}, not row 1"));
            continue;
        }
        if let Err(e) = clear(ui, 1) {
            wrong.push(format!("{table}: ↓ after PageDown: {e}"));
        }
        for _ in 0..20 {
            support::a11::wheel(ui, &list(ui), -1000.0);
        }
        if clear(ui, 1).is_ok() {
            wrong.push(format!("{table}: the wheel left row 1 in view"));
            continue;
        }
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        settle();
        if let Err(e) = clear(ui, 1) {
            wrong.push(format!(
                "{table}: the list wheeled away from row 1, which ↓ selected, then 1280 × 800: {e}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A text field keeps Home and End, and the page keys are the list's elsewhere. At 1280 × 800
/// the Exams table wheeled to its end: in the search field, Home and End move the caret (x typed
/// after Home comes first, y after End last) and the list stays where it is; with the keyboard
/// in the table (its last exam clicked), Home takes the list to its top and End back to its end.
#[test]
fn req_a11_home_in_the_exams_search_moves_the_caret_not_the_list() {
    let h = harness();
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    let ex = ui.global::<ExamsVM>();
    let rows: Vec<String> = ex.get_rows().iter().map(|r| r.label.to_string()).collect();
    let (top, bottom) = {
        let l = exams_list(ui);
        (
            l.absolute_position().y,
            l.absolute_position().y + l.size().height,
        )
    };
    let shown = || rows_drawn(&exams_list(ui), &rows);
    // the rows the list shows are those of `then`, where they were
    let same = |then: &[(usize, f32, f32)]| {
        let now = shown();
        now.len() == then.len()
            && now
                .iter()
                .zip(then)
                .all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() <= 0.5)
    };
    for _ in 0..20 {
        support::a11::wheel(ui, &exams_list(ui), -1000.0);
    }
    let at_end = shown();
    assert!(
        at_end
            .last()
            .is_some_and(|&(i, _, y1)| i == rows.len() - 1 && (y1 - (bottom - 16.0)).abs() <= 0.5),
        "the wheel takes the list to its end: {at_end:?}"
    );
    // On a Mac a text field leaves Home and End to the window, as Slint's text input does there:
    // they scroll the list, as a Mac's do.
    if cfg!(not(target_os = "macos")) {
        click(ui, &one(ui, "Search exams and courses"));
        type_text(ui, "abc");
        special(ui, Key::Home);
        type_text(ui, "x");
        special(ui, Key::End);
        type_text(ui, "y");
        assert_eq!(
            one(ui, "Search exams and courses")
                .accessible_value()
                .map(|v| v.to_string()),
            Some("xabcy".into()),
            "Home and End move the search's caret"
        );
        assert!(same(&at_end), "the list stays where it is: {:?}", shown());
    }
    click(ui, &exam_row(ui, "ISLM 101"));
    assert!(
        same(&at_end),
        "the click leaves the list where it is: {:?}",
        shown()
    );
    special(ui, Key::Home);
    assert!(
        shown()
            .first()
            .is_some_and(|&(i, y0, _)| i == 0 && (y0 - top).abs() <= 0.5),
        "Home in the table takes the list to its top: {:?}",
        shown()
    );
    special(ui, Key::End);
    assert!(same(&at_end), "End takes it back to its end: {:?}", shown());
}

#[test]
fn req_a11_every_tab_stop_on_exams_shows_its_ring() {
    // The window's key scope, which holds every screen, was a Tab stop of its own that draws no
    // ring: once a lap, Tab took the keyboard there and nothing on screen showed it. At
    // 1440 × 900, each of sixty presses of Tab from the start, more than a lap of Exams, leaves
    // a frame with a focus ring in it.
    let st = support::stage::stage(1440, 900, false);
    let ui = &st.ui;
    assert_eq!(ui.global::<App>().get_page(), Page::Exams);
    let mut ringless = Vec::new();
    for press in 1..=60 {
        special(ui, Key::Tab);
        settle();
        if ring_pixels(ui, &st.frame()) < RING {
            ringless.push(press);
        }
    }
    assert!(
        ringless.is_empty(),
        "no ring on screen after these presses of Tab: {ringless:?}"
    );
}

#[test]
fn req_a11_the_page_keys_leave_the_exams_table_under_the_new_exam_card() {
    // With a button of the New-exam card, or of its Remark import panel, holding the keyboard,
    // End and PageDown went past the card to the window, which scrolled the Exams table under
    // it: End brought the ninth of sixteen exams to its top. The card keeps them and does
    // nothing with them, and stays open.
    i_slint_backend_testing::init_no_event_loop();
    let mut wrong = Vec::new();
    for surface in ["the New-exam card", "the Remark import panel"] {
        let ui = AppWindow::new().expect("window");
        ui.global::<Theme>().set_reduce_motion(true);
        let backend: Rc<RefCell<dyn Backend>> =
            Rc::new(RefCell::new(ManyExams(DemoBackend::new(), 8)));
        let _shell = Shell::bind(&ui, backend);
        ui.show().expect("show");
        let ui = &ui;
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        settle();
        let ex = ui.global::<ExamsVM>();
        let rm = ui.global::<shell_slint::ui::RemarkVM>();
        let rows: Vec<String> = ex.get_rows().iter().map(|r| r.label.to_string()).collect();
        assert_eq!(rows.len(), 16);
        let first = || rows_drawn(&exams_list(ui), &rows).first().map(|r| r.0);
        assert_eq!(first(), Some(0), "{surface}: the table at its top");
        let panel = surface == "the Remark import panel";
        ex.set_new_open(true);
        rm.set_new_panel(panel);
        slint::platform::update_timers_and_animations();
        let open = || {
            if panel {
                rm.get_new_panel()
            } else {
                ex.get_new_open()
            }
        };
        assert!(open(), "{surface} opens");
        // a button of it has the keyboard: the card's Advanced options, clicked, or the panel's
        // Back to the form, two presses of Tab from its workbooks field (past its points field;
        // Read export waits for a workbook)
        if panel {
            special(ui, Key::Tab);
            settle();
            special(ui, Key::Tab);
            settle();
        } else {
            click(ui, &one(ui, "Advanced options"));
            assert!(ex.get_new_advanced(), "Advanced options clicked");
        }
        for (name, k) in [("End", Key::End), ("PageDown", Key::PageDown)] {
            special(ui, k);
            if first() != Some(0) {
                wrong.push(format!(
                    "{surface}: {name} scrolled the table under it to row {:?}",
                    first()
                ));
            }
            if !open() {
                wrong.push(format!("{surface}: {name} closed it"));
            }
        }
        // the button kept the keyboard: Return presses it
        special(ui, Key::Return);
        let pressed = if panel {
            !rm.get_new_panel()
        } else {
            !ex.get_new_advanced()
        };
        if !pressed {
            wrong.push(format!("{surface}: its button no longer had the keyboard"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn req_a11_the_exams_table_says_the_exam_its_keys_select() {
    // The table's one tab stop had no role, name or value: a screen reader heard nothing as ↓
    // and ↑ moved the selection. It is a list named "Exams" whose value is the selected exam's
    // label, empty while no exam is selected; the navigation rail's Exams stays a tab.
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    let label = |i: usize| ex.get_rows().row_data(i).expect("a row").label.to_string();
    let said = || {
        let tables: Vec<_> = by_label(ui, "Exams")
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::List))
            .collect();
        assert_eq!(tables.len(), 1, "one list named Exams");
        tables[0]
            .accessible_value()
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    tab(ui, "Exams");
    assert_eq!(ex.get_selected(), 0);
    assert_eq!(said(), label(0));
    click(ui, &exam_row(ui, "CS 211"));
    special(ui, Key::DownArrow);
    assert_eq!(said(), label(1));
    special(ui, Key::DownArrow);
    assert_eq!(said(), label(2));
    special(ui, Key::UpArrow);
    assert_eq!(said(), label(1));
    // Setup lists ENGL 102 alone: the exam selected has no row
    click(ui, &one(ui, "Setup, 1"));
    assert_eq!(ex.get_selected(), -1);
    assert_eq!(said(), "", "no exam is selected");
}

/// The Exams search finds an Arabic title however its hamza, ى and ة were typed, and a course
/// number typed in Arabic-Indic digits: الاحصاء and مقدمه فى find STAT 201 (مقدمة في الإحصاء),
/// الاسلاميه finds ISLM 101 (الثقافة الإسلامية) and ٢١١ finds CS 211; cs211 still finds CS 211.
#[test]
fn req_a11_the_exams_search_folds_arabic_spellings_and_digits() {
    let h = harness();
    let ui = &h.ui;
    let ex = ui.global::<ExamsVM>();
    let search = |typed: &str| -> Vec<String> {
        let field = one(ui, "Search exams and courses");
        field.set_accessible_value("");
        click(ui, &field);
        type_text(ui, typed);
        special(ui, Key::Return);
        ex.get_rows().iter().map(|r| r.code.to_string()).collect()
    };
    assert_eq!(search("الاحصاء"), ["STAT 201"]);
    assert_eq!(search("مقدمه فى"), ["STAT 201"]);
    assert_eq!(search("الاسلاميه"), ["ISLM 101"]);
    assert_eq!(search("٢١١"), ["CS 211"]);
    assert_eq!(search("cs211"), ["CS 211"]);
}

/// The demo explains itself. An exam it lists without its screens says so on each of them,
/// naming the two exams it shows whole (Review too, never that a lane is clear); and the window
/// offers no second demo from inside it, even with the host's way to start one.
#[test]
fn req_a11_the_demo_explains_itself() {
    let h = harness();
    let ui = &h.ui;
    h.shell.set_host(shell_slint::host::Host {
        demo: Some(Rc::new(|| Ok(shell_slint::host::DemoStart::Opened))),
        ..Default::default()
    });
    assert!(
        !ui.global::<App>().get_can_demo(),
        "no demo inside the demo"
    );
    let only = "The demo shows this exam in the list only. Open CS 211 Midterm 1 or MATH 101 \
                Midterm 1 to see every screen.";
    click(ui, &exam_row(ui, "PHYS 110"));
    for screen in ["Setup", "Scan", "Review", "Results", "Outcomes"] {
        click(ui, &tab(ui, screen));
        one(ui, only);
        if screen == "Review" {
            one(ui, "No review queue");
            assert!(by_label(ui, "Lane clear").is_empty());
        }
    }
    // MATH 101, shown whole, says what its outcomes wait for
    h.shell.select_exam(&ExamId(MATH101.into()));
    assert_eq!(ui.global::<App>().get_page(), Page::Outcomes);
    assert!(by_label(ui, only).is_empty());
}

/// Settings' key list says each key to a screen reader, on its action's line. A keycap is
/// hidden from assistive technology (on a control, the control's description says the key), so
/// in the list the line says it: one text per key, where the key is drawn.
#[test]
fn req_a11_settings_says_each_key_beside_its_action() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Settings"));
    let middle = |e: &ElementHandle| e.absolute_position().y + e.size().height / 2.0;
    for (action, keys) in [
        ("Blank", "Backspace"),
        ("Accept suggestion / commit", "Enter"),
        ("Overlay · Original", "Space · F2"),
    ] {
        let said: Vec<ElementHandle> = by_label(ui, keys)
            .into_iter()
            .filter(|e| e.accessible_role() == Some(AccessibleRole::Text))
            .collect();
        assert_eq!(said.len(), 1, "{keys:?} said once, for {action:?}");
        let line = one(ui, action);
        assert!(
            (middle(&said[0]) - middle(&line)).abs() < 1.0,
            "{keys:?} on the line of {action:?}"
        );
    }
}

/// The demo saves no preferences, even with the host's way to save them: often a second window
/// beside Mizan on exams (See a demo), it would save its copy of them, read as it started, over
/// what that window has changed since (the exams folder to open next, the name in the audit
/// trail). A setting changed in the demo applies until it is closed.
#[test]
fn req_a11_the_demo_saves_no_preferences() {
    let h = harness();
    let ui = &h.ui;
    let saves = Rc::new(std::cell::Cell::new(0));
    let counted = saves.clone();
    h.shell.set_host(shell_slint::host::Host {
        save_prefs: Some(Rc::new(move |_: &shell_slint::host::Prefs| {
            counted.set(counted.get() + 1);
            Ok(())
        })),
        ..Default::default()
    });
    let theme = ui.global::<Theme>();
    click(ui, &tab(ui, "Settings"));
    click(ui, &one(ui, "Dark theme setting"));
    assert!(theme.get_dark(), "the theme applies");
    click(ui, &one(ui, "Reduce motion"));
    assert!(!theme.get_reduce_motion(), "so does reduced motion");
    assert_eq!(saves.get(), 0, "nothing saved");
}

// --------------------------------------------------------------------------- the decision pane

const NOTE: &str = "Reviewer note (personal data, PDPL)";

/// The demo backend whose items offer the override reasons a real exam's items offer, the core's
/// lists: a decision other than the suggestion asks for one, and "Solo self approval" and "Other"
/// ask for a note saying why as well. `more` synthetic reasons follow them, for a column longer
/// than the pane shows.
struct Reasons {
    demo: DemoBackend,
    more: usize,
}

impl Backend for Reasons {
    fn dashboard(&self) -> shell_slint::backend::Dashboard {
        self.demo.dashboard()
    }
    fn default_exam(&self) -> Option<ExamId> {
        self.demo.default_exam()
    }
    fn exam_setup(&self, exam: &ExamId) -> Option<shell_slint::backend::ExamSetup> {
        self.demo.exam_setup(exam)
    }
    fn set_key(
        &mut self,
        exam: &ExamId,
        version: usize,
        question: u32,
        answer: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_key(exam, version, question, answer)
    }
    fn set_mapping_weight(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        weight: Option<f64>,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_weight(exam, question, clo, weight)
    }
    fn set_mapping_note(
        &mut self,
        exam: &ExamId,
        question: u32,
        clo: usize,
        note: &str,
    ) -> Result<(), shell_slint::backend::BackendError> {
        self.demo.set_mapping_note(exam, question, clo, note)
    }
    fn batch_progress(&self, exam: &ExamId) -> Option<shell_slint::backend::BatchProgress> {
        self.demo.batch_progress(exam)
    }
    fn review_queue(&self, exam: &ExamId, lane: Lane) -> shell_slint::backend::ReviewQueue {
        self.demo.review_queue(exam, lane)
    }
    fn review_item(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
    ) -> Option<shell_slint::backend::ReviewItem> {
        let mut it = self.demo.review_item(exam, item)?;
        let (kind, lane) = if it.kind == shell_slint::backend::ReviewKind::Identity {
            (omr_app::ItemKind::Identity, omr_app::Lane::Identity)
        } else {
            (omr_app::ItemKind::Mark, omr_app::Lane::Marks)
        };
        let core = omr_app::review::reasons_for(kind, lane);
        it.reasons_needing_note = core
            .iter()
            .filter(|r| omr_app::review::ReviewReason::code(r).validate().is_err())
            .map(|r| r.to_string())
            .collect();
        it.reasons = core
            .iter()
            .map(|r| r.to_string())
            .chain((1..=self.more).map(|n| format!("SYNTHETIC_{n:02}")))
            .collect();
        Some(it)
    }
    fn needs_reason(
        &self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        decision: Decision,
    ) -> bool {
        self.demo
            .review_item(exam, item)
            .is_some_and(|it| it.suggestion.map(|s| s.decision) != Some(decision))
    }
    // the demo records a duplicate: an identity item keeps its Duplicate chip
    fn records_duplicates(&self) -> bool {
        self.demo.records_duplicates()
    }
    fn apply(
        &mut self,
        exam: &ExamId,
        item: shell_slint::backend::ItemId,
        action: ReviewAction,
    ) -> Result<shell_slint::backend::ApplyOutcome, shell_slint::backend::BackendError> {
        self.demo.apply(exam, item, action)
    }
    fn undo(
        &mut self,
        exam: &ExamId,
    ) -> Result<Option<shell_slint::backend::ItemId>, shell_slint::backend::BackendError> {
        self.demo.undo(exam)
    }
    fn review_history(&self, exam: &ExamId) -> Vec<shell_slint::backend::DecisionRecord> {
        self.demo.review_history(exam)
    }
    fn results(&self, exam: &ExamId) -> Option<shell_slint::backend::Results> {
        self.demo.results(exam)
    }
    fn outcomes(&self, exam: &ExamId) -> Option<shell_slint::backend::Outcomes> {
        self.demo.outcomes(exam)
    }
}

/// The shell over [`Reasons`] with `more` synthetic reasons, on the testing backend in the
/// smallest window (1280 × 800), on Review.
fn with_reasons(more: usize) -> (AppWindow, Rc<Shell>) {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(true);
    let backend: Rc<RefCell<dyn Backend>> = Rc::new(RefCell::new(Reasons {
        demo: DemoBackend::new(),
        more,
    }));
    let shell = Shell::bind(&ui, backend);
    ui.show().expect("show");
    ui.window()
        .set_size(slint::LogicalSize::new(MIN_WIDTH as f32, MIN_HEIGHT as f32));
    shell.navigate(Page::Review);
    (ui, shell)
}

/// The decision pane's column: the scroll view that fills the pane.
fn decision_column(ui: &AppWindow) -> ElementHandle {
    settle();
    let x = ElementHandle::find_by_element_type_name(ui, "DecisionPane")
        .next()
        .expect("the decision pane")
        .absolute_position()
        .x;
    ElementHandle::find_by_element_type_name(ui, "ScrollView")
        .find(|l| (l.absolute_position().x - x).abs() < 0.5)
        .expect("the decision pane's column")
}

/// The top and bottom edges of an element.
fn edges(e: &ElementHandle) -> (f32, f32) {
    let y = e.absolute_position().y;
    (y, y + e.size().height)
}

/// The top and bottom edges of the element labelled `label` that the decision pane shows, if it
/// shows one.
fn in_pane(ui: &AppWindow, label: &str) -> Option<(f32, f32)> {
    decision_column(ui)
        .query_descendants()
        .match_accessible_label(label)
        .find_first()
        .map(|e| edges(&e))
}

/// At 1280 × 800 an identity's decision pane is shorter than its column, which ended in a line
/// cut through wherever the pane's height ran out: the note, at the edge of the status bar. Its
/// last 16 px fade into the pane, the lowest 4 wholly, the pane's border and the scroll bar's lane
/// aside: wherever it is scrolled no cut line shows in its last rows, and at its end the note
/// ends above the fade. A mark's column, which the pane holds whole, does not scroll, and the
/// fade hides none of it.
#[test]
fn req_a11_the_decision_pane_ends_its_column_in_a_fade() {
    use shell_slint::screenshot::{MIN_HEIGHT, MIN_WIDTH};
    let st = support::stage::stage(MIN_WIDTH, MIN_HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Review);
    let pane = decision_column(ui);
    let (_, bottom) = edges(&pane);
    let note = in_pane(ui, NOTE).expect("the note");
    support::a11::wheel(ui, &pane, -40.0);
    assert_eq!(
        in_pane(ui, NOTE),
        Some(note),
        "a mark's column does not scroll"
    );
    let (top, end) = lowest_in(&pane);
    assert!(
        end <= bottom - 16.0 + 0.5,
        "a mark's last line lies at {top}..{end}, under the fade over the pane's last 16 px to \
         {bottom}"
    );
    click(ui, &one(ui, "Identity, 5"));
    let pane = decision_column(ui);
    let surface = support::stage::rgb(ui.global::<Theme>().get_surface());
    ends_in_a_fade(&st, &pane, surface, 1.0);
}

/// A mark's answer chips and an identity's "Not on roster" took the keyboard without coming into
/// view: back from the note of a column at its end, Shift+Tab left the chip above the pane (the
/// toolkit's own reveal glides, whatever the motion setting, and stops at the chip's edge, its
/// focus ring cut off). Each chip the keyboard reaches comes into view at once, whole, with the
/// 4 px of its ring; and Tab on to the note brings the note into view clear of the fade at the
/// pane's foot. Synthetic reasons make the column long.
#[test]
fn req_a11_a_chip_the_keyboard_reaches_comes_into_view_with_its_ring() {
    let (ui, shell) = with_reasons(20);
    let ui = &ui;
    let rv = ui.global::<ReviewVM>();
    let theme = ui.global::<Theme>();
    let ring = theme.get_focus_width() + theme.get_focus_offset();
    let cases: [(Option<&str>, &str, &[&str], Decision); 2] = [
        (
            None,
            "d",
            &[
                "Unreadable",
                "Multi",
                "Blank",
                "E",
                "D",
                "C",
                "B, suggested",
                "A",
            ],
            Decision::Option(0),
        ),
        (
            Some("Identity, 5"),
            "2",
            &["Duplicate", "Not on roster"],
            Decision::NotOnRoster,
        ),
    ];
    for (lane, choice, chips, pressed) in cases {
        if let Some(lane) = lane {
            click(ui, &one(ui, lane));
        }
        key(ui, choice);
        // every reason listed, and the column at its end
        let switch = rv.get_reasons().iter().last().expect("the switch").label;
        click(ui, &one(ui, &switch));
        let pane = decision_column(ui);
        for _ in 0..60 {
            support::a11::wheel(ui, &pane, -40.0);
        }
        let (top, bottom) = edges(&pane);
        // back from the note past the buttons (Accept waits for a reason and takes no keyboard)
        // and the reasons, then on through the chips
        click(ui, &one(ui, NOTE));
        let group = rv.get_kind() == 0 && rv.get_group_enabled();
        let buttons = 2 + usize::from(rv.get_has_scan()) + usize::from(group);
        let between = buttons + rv.get_reasons().row_count();
        for _ in 0..between {
            chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
        }
        for chip in chips {
            chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
            let (from, to) = in_pane(ui, chip).unwrap_or_else(|| {
                panic!("the keyboard went to {chip:?}, which the pane from {top} to {bottom} does not show")
            });
            assert!(
                from - ring >= top - 0.5 && to + ring <= bottom + 0.5,
                "{chip:?} took the keyboard from {from} to {to}: its ring, {ring} px around it,                  is not whole in the pane from {top} to {bottom}"
            );
            // the chosen answer's badge stands 6 px above its row, which shares one top: it is
            // whole in the pane whichever chip of the row has the keyboard
            let answer = rv
                .get_options()
                .iter()
                .any(|o| chip.split(", ").next() == Some(o.label.as_str()));
            if lane.is_none() && answer {
                let badges: Vec<_> =
                    ElementHandle::find_by_element_id(ui, "OptionChip::badge").collect();
                assert_eq!(badges.len(), 1, "the badge of the chosen answer, D");
                let (from, to) = edges(&badges[0]);
                assert!(
                    from >= top - 0.5 && to <= bottom + 0.5,
                    "with {chip:?} on the keyboard D's badge lies from {from} to {to}, not whole \
                     in the pane from {top} to {bottom}"
                );
            }
        }
        // on again to the note, which comes into view clear of the fade, and back
        for _ in 0..chips.len() + between {
            special(ui, Key::Tab);
        }
        let (from, to) = in_pane(ui, NOTE).expect("the note in the pane");
        assert!(
            to <= bottom - 16.0 + 0.5,
            "the note took the keyboard from {from} to {to}, in the fade over the last 16 px of the              pane from {top} to {bottom}"
        );
        type_text(ui, "x");
        assert_eq!(rv.get_note(), "x", "the keyboard is on the note");
        for _ in 0..chips.len() + between {
            chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
        }
        key(ui, " ");
        assert_eq!(
            shell.pending(),
            Some(pressed),
            "the keyboard is on {:?}",
            chips.last()
        );
    }
}

/// At 1280 × 800, with an identity's column scrolled to its top by hand, the switch that lists
/// every reason grew the list where it is and left "Fewer reasons", at the list's end, under the
/// pane's edge. Once the list has grown the column moves the least that shows it whole, clear of
/// the fade.
#[test]
fn req_a11_the_reasons_switch_opens_the_list_with_its_end_in_view() {
    let (ui, _shell) = with_reasons(0);
    let ui = &ui;
    let rv = ui.global::<ReviewVM>();
    click(ui, &one(ui, "Identity, 5"));
    key(ui, "2");
    let pane = decision_column(ui);
    for _ in 0..60 {
        support::a11::wheel(ui, &pane, 40.0);
    }
    let (top, bottom) = edges(&pane);
    let switch = rv.get_reasons().iter().last().expect("the switch").label;
    click(ui, &one(ui, &switch));
    let (from, to) = in_pane(ui, "Fewer reasons").unwrap_or_else(|| {
        panic!("every reason listed, 'Fewer reasons' lies outside the pane from {top} to {bottom}")
    });
    assert!(
        from >= top - 0.5 && (to - (bottom - 16.0)).abs() <= 0.5,
        "'Fewer reasons' lies at {from}..{to}: it ends 16 px above the bottom of the pane from \
         {top} to {bottom}, no further"
    );
}

/// A reason that needs a note, chosen by key, gave the keyboard back to the review canvas: what
/// the reviewer typed next went to the canvas, where a letter chooses an answer, and the warning
/// that the reason needs a note stayed on the status line while the note was typed. The note
/// takes the keyboard, and the warning goes once the note says why.
#[test]
fn req_a11_a_reason_that_needs_a_note_hands_the_keyboard_to_the_note() {
    let (ui, shell) = with_reasons(0);
    let ui = &ui;
    let rv = ui.global::<ReviewVM>();
    let app = ui.global::<App>();
    key(ui, "d");
    assert_eq!(shell.pending(), Some(Decision::Option(3)));
    // back from the note past the buttons (Accept waits for a reason) and the switch to "Other"
    click(ui, &one(ui, NOTE));
    let buttons = 2 + usize::from(rv.get_has_scan()) + usize::from(rv.get_group_enabled());
    for _ in 0..buttons + 2 {
        chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
    }
    key(ui, " ");
    // a commit tried before the note is written says what it waits for
    rv.invoke_accept();
    assert_eq!(
        app.get_message(),
        "The reason \"Other\" needs a note: write why in the note field"
    );
    let note = "Torn corner, read from the second page";
    type_text(ui, note);
    assert_eq!(rv.get_note(), note, "typed after the reason");
    assert_eq!(shell.pending(), Some(Decision::Option(3)));
    assert_eq!(app.get_message(), "", "the note says why");
}

/// Enter in the note did nothing: a reviewer who chose a reason by key and wrote the note had to
/// Tab on to Accept. Enter there does what it does on the canvas: it commits the item, and the
/// keyboard goes back to the canvas, or it says what the item still waits for (the note, or a
/// reason), and the keyboard stays in the note, so what is typed next still goes into it.
#[test]
fn req_a11_enter_in_the_note_commits_the_item() {
    let (ui, shell) = with_reasons(0);
    let ui = &ui;
    let rv = ui.global::<ReviewVM>();
    let app = ui.global::<App>();
    let resolved = rv.get_resolved();
    key(ui, "d");
    assert_eq!(shell.pending(), Some(Decision::Option(3)));
    // back from the note past the buttons (Accept waits for a reason) and the switch to "Other",
    // chosen by key: the note takes the keyboard
    click(ui, &one(ui, NOTE));
    let buttons = 2 + usize::from(rv.get_has_scan()) + usize::from(rv.get_group_enabled());
    for _ in 0..buttons + 2 {
        chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
    }
    key(ui, " ");
    // Enter with the note empty commits nothing and says what the item waits for
    special(ui, Key::Return);
    assert_eq!(rv.get_resolved(), resolved, "committed with no note");
    assert_eq!(
        app.get_message(),
        "The reason \"Other\" needs a note: write why in the note field"
    );
    type_text(ui, "Torn corner");
    assert_eq!(rv.get_note(), "Torn corner", "typed after Enter");
    special(ui, Key::Return);
    assert_eq!(rv.get_resolved(), resolved + 1, "Enter in the note commits");
    // the keyboard is on the canvas again: a letter chooses an answer for the next item
    key(ui, "c");
    assert_eq!(shell.pending(), Some(Decision::Option(2)));
    assert_eq!(rv.get_note(), "", "the letter went into the note");
    // an answer that needs a reason, none chosen yet: Enter in the note asks for one, and the
    // keyboard stays in the note
    assert!(rv.get_reason_needed());
    click(ui, &one(ui, NOTE));
    type_text(ui, "Smudge");
    special(ui, Key::Return);
    assert_eq!(rv.get_resolved(), resolved + 1, "committed with no reason");
    assert_eq!(
        app.get_message(),
        "This overrides the engine's suggestion: choose a reason first"
    );
    type_text(ui, " on the left");
    assert_eq!(rv.get_note(), "Smudge on the left", "typed after Enter");
    assert_eq!(shell.pending(), Some(Decision::Option(2)));
}

/// A text field takes Enter with any key held for its own Enter. In the note Enter is the
/// canvas's: Shift+Enter applies the decision to the group, as *Apply to group* says, never to
/// the item on screen alone, and Enter with Alt or the Mac's Control (Meta) does nothing.
#[test]
fn req_a11_shift_enter_in_the_note_applies_to_the_group() {
    let h = harness();
    let ui = &h.ui;
    click(ui, &tab(ui, "Review, 30 open"));
    assert_eq!(
        selected_queue_row(ui),
        "Q17 Version B, booklet 0412, MRK-001"
    );
    let rv = ui.global::<ReviewVM>();
    assert!(
        rv.get_group_enabled(),
        "booklet 0412's group can be decided at once"
    );
    let enter = char::from(Key::Return).to_string();
    let n = decisions(&h);
    click(ui, &one(ui, NOTE));
    for (held, name) in [(Key::Alt, "Alt"), (Key::Meta, "Meta")] {
        chord(ui, held, &enter);
        assert_eq!(decisions(&h), n, "{name}+Enter in the note");
    }
    chord(ui, Key::Shift, &enter);
    assert_eq!(decisions(&h), n + 1, "Shift+Enter in the note");
    let (action, serial, _) = last_action(&h);
    assert!(
        matches!(action, ReviewAction::ApplyToGroup { .. }),
        "{action:?}"
    );
    assert_eq!(serial, "0412");
    // the group decided, the canvas has the keyboard: a letter chooses an answer
    key(ui, "d");
    assert_eq!(h.shell.pending(), Some(Decision::Option(3)));
    assert_eq!(rv.get_note(), "", "the letter went into the note");
}

/// The note's own edge colour replaced the text field's, which turns `primary` while the field has
/// the keyboard: the note was the one text field whose edge never showed it. Drawn at 1440 × 900,
/// the note's edge is `border-strong` without the keyboard and `primary` with it, in both themes.
#[test]
fn req_a11_the_notes_edge_shows_it_has_the_keyboard() {
    let st = support::stage::stage(screenshot::WIDTH, screenshot::HEIGHT, false);
    let ui = &st.ui;
    st.shell.navigate(Page::Review);
    let note = one(ui, NOTE);
    let (p, s) = (note.absolute_position(), note.size());
    assert!(
        p.x >= 0.0
            && p.y >= 0.0
            && p.x + s.width <= screenshot::WIDTH as f32
            && p.y + s.height <= screenshot::HEIGHT as f32,
        "the note at ({}, {}), {} × {}, lies outside the window",
        p.x,
        p.y,
        s.width,
        s.height
    );
    let theme = ui.global::<Theme>();
    let colours = || {
        (
            support::stage::rgb(theme.get_primary()),
            support::stage::rgb(theme.get_border_strong()),
        )
    };
    // the sum of the channel differences between two colours
    let off = |a: support::stage::Rgb, b: support::stage::Rgb| {
        u32::from(a.0.abs_diff(b.0)) + u32::from(a.1.abs_diff(b.1)) + u32::from(a.2.abs_diff(b.2))
    };
    // the 1 px edge at mid-height (the focus ring lies 2 px outside it)
    let (primary, strong) = colours();
    let edge = st.frame().inset(&note, 0.5);
    assert!(
        off(edge, strong) < off(edge, primary),
        "without the keyboard the note's edge is {edge:?}, not border-strong {strong:?}"
    );
    click(ui, &note);
    settle();
    for dark in [false, true] {
        theme.set_dark(dark);
        let (primary, strong) = colours();
        let edge = st.frame().inset(&note, 0.5);
        assert!(
            off(edge, primary) < off(edge, strong),
            "with the keyboard (dark {dark}) the note's edge is {edge:?}, not primary {primary:?}"
        );
    }
}

/// A reason longer than its chip lost its end to an ellipsis ("Accommodation transc…"): it
/// wraps, and its chip grows to hold it, while a reason of one line keeps its 28 px, also where
/// the pane has height to spare. The sheet's student number is its ID, in capitals: the reason
/// chip said "Id correction", and the queue row and the suggestion's tag of an ambiguous one "id
/// ambiguous".
#[test]
fn req_a11_a_long_reason_shows_whole_and_an_id_is_said_in_capitals() {
    let (ui, _shell) = with_reasons(0);
    let ui = &ui;
    let rv = ui.global::<ReviewVM>();
    key(ui, "d");
    for (width, height) in [(1280.0, 800.0), (1600.0, 1100.0)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        for r in ["Reason: Ambiguous mark", "Reason: Other"] {
            let tall = one(ui, r).size().height;
            assert!(
                (tall - 28.0).abs() < 0.5,
                "{width}x{height}: {r:?} is {tall} px tall"
            );
        }
    }
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let switch = rv.get_reasons().iter().last().expect("the switch").label;
    assert!(switch.ends_with(" more reasons…"), "{switch}");
    click(ui, &one(ui, &switch));
    settle();
    let long = one(ui, "Reason: Accommodation transcription");
    let tall = long.size().height;
    assert!(tall > 28.0, "the long reason's chip is {tall} px tall");
    // the identity lane
    click(ui, &one(ui, "Identity, 5"));
    click(ui, &one(ui, "Booklet 0533, ID ambiguous, IDN-004"));
    assert_eq!(rv.get_suggestion_tag(), "IDN-004 · ID ambiguous");
    key(ui, "2");
    one(ui, "Reason: ID correction");
}
