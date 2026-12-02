//! What the window says the way the system it runs on says it: the keys of a shortcut, and the
//! name of the file manager.
//!
//! Slint gives a Mac's Command key as Ctrl and its Control key as Meta (see [`crate::keymap`]),
//! so the window's Ctrl shortcuts are Command shortcuts there, and the window writes them as a
//! Mac does: "⌘D" where Windows and Linux read "Ctrl+D". Every function takes the system, so the
//! words of each are checked on any system the tests run on.

/// The systems told apart; `omr_app` tells them apart for its data folders as well.
pub use omr_app::keys::Platform;

/// A modifier key, as Slint reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    /// Ctrl; the Command key on a Mac.
    Ctrl,
    /// Alt; the Option key on a Mac.
    Alt,
    Shift,
    /// The Windows key, Super on Linux; the Control key on a Mac.
    Meta,
}

/// The key a shortcut presses after its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutKey {
    /// The key of a letter or a digit, written as a capital: 'd' and 'D' are the D key.
    Char(char),
    /// The comma key.
    Comma,
    Space,
    /// Enter, as every keycap of the window names it (the return key of a Mac keyboard).
    Enter,
}

/// The label of the button that shows a folder in the file manager.
pub const fn reveal_label(platform: Platform) -> &'static str {
    match platform {
        Platform::Windows => "Show in Explorer",
        Platform::MacOs => "Show in Finder",
        // the file manager varies
        Platform::Linux => "Show folder",
    }
}

/// What `platform` calls a modifier key: "Ctrl", "Shift"; on a Mac, Apple's symbol ("⌘", "⇧").
pub const fn modifier(platform: Platform, m: Modifier) -> &'static str {
    match (platform, m) {
        (Platform::MacOs, Modifier::Ctrl) => "⌘",
        (Platform::MacOs, Modifier::Alt) => "⌥",
        (Platform::MacOs, Modifier::Shift) => "⇧",
        (Platform::MacOs, Modifier::Meta) => "⌃",
        (_, Modifier::Ctrl) => "Ctrl",
        (_, Modifier::Alt) => "Alt",
        (_, Modifier::Shift) => "Shift",
        (Platform::Windows, Modifier::Meta) => "Win",
        (Platform::Linux, Modifier::Meta) => "Super",
    }
}

/// The keys of a shortcut, `key` with the modifiers `held`, as `platform` writes them. Windows
/// and Linux name the modifiers before the key, joined by "+" and in the order Slint writes
/// them: "Ctrl+D", "Shift+Enter", "Win+Ctrl+Alt+Shift+K". A Mac writes Apple's symbols in
/// Apple's order (Control, Option, Shift, Command) with nothing between them: "⌘D", "⇧Enter",
/// "⌃⌥⇧⌘K".
pub fn shortcut(platform: Platform, held: &[Modifier], key: ShortcutKey) -> String {
    use Modifier::{Alt, Ctrl, Meta, Shift};
    let (order, join) = match platform {
        Platform::MacOs => ([Meta, Alt, Shift, Ctrl], ""),
        Platform::Windows | Platform::Linux => ([Meta, Ctrl, Alt, Shift], "+"),
    };
    let mut parts: Vec<String> = order
        .into_iter()
        .filter(|m| held.contains(m))
        .map(|m| modifier(platform, m).to_string())
        .collect();
    parts.push(match key {
        ShortcutKey::Char(c) => c.to_uppercase().collect(),
        // Windows and Linux spell it out, as "Ctrl+," reads as punctuation in a sentence; a Mac
        // writes the key itself, as its menus do ("⌘," opens the settings of a Mac app)
        ShortcutKey::Comma => match platform {
            Platform::MacOs => ",".to_string(),
            Platform::Windows | Platform::Linux => "comma".to_string(),
        },
        ShortcutKey::Space => "Space".to_string(),
        ShortcutKey::Enter => "Enter".to_string(),
    });
    parts.join(join)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Modifier::{Alt, Ctrl, Meta, Shift};
    use ShortcutKey::{Char, Comma, Enter, Space};

    /// Windows and Linux keep the window's words: "Ctrl+D", "Shift+Enter", "Ctrl+comma".
    #[test]
    fn windows_and_linux_name_each_modifier_and_join_them_with_plus() {
        for p in [Platform::Windows, Platform::Linux] {
            assert_eq!(shortcut(p, &[Ctrl], Char('D')), "Ctrl+D");
            assert_eq!(shortcut(p, &[Ctrl], Char('z')), "Ctrl+Z");
            assert_eq!(shortcut(p, &[Ctrl], Char('4')), "Ctrl+4");
            assert_eq!(shortcut(p, &[Ctrl], Space), "Ctrl+Space");
            assert_eq!(shortcut(p, &[Ctrl], Comma), "Ctrl+comma");
            assert_eq!(shortcut(p, &[Shift], Enter), "Shift+Enter");
            assert_eq!(shortcut(p, &[], Enter), "Enter");
            assert_eq!(modifier(p, Ctrl), "Ctrl");
        }
        // every modifier, whatever order they are given in, in the order Slint writes them
        let all = [Shift, Alt, Ctrl, Meta];
        assert_eq!(
            shortcut(Platform::Windows, &all, Char('k')),
            "Win+Ctrl+Alt+Shift+K"
        );
        assert_eq!(
            shortcut(Platform::Linux, &all, Char('k')),
            "Super+Ctrl+Alt+Shift+K"
        );
    }

    /// A Mac's Command key reaches the window as Ctrl: its shortcuts read "⌘D", never "Ctrl+D",
    /// which a Mac user would take for the Control key.
    #[test]
    fn a_mac_writes_apples_symbols_in_apples_order() {
        let mac = Platform::MacOs;
        assert_eq!(shortcut(mac, &[Ctrl], Char('D')), "⌘D");
        assert_eq!(shortcut(mac, &[Ctrl], Char('z')), "⌘Z");
        assert_eq!(shortcut(mac, &[Ctrl], Char('4')), "⌘4");
        assert_eq!(shortcut(mac, &[Ctrl], Space), "⌘Space");
        assert_eq!(shortcut(mac, &[Ctrl], Comma), "⌘,");
        assert_eq!(shortcut(mac, &[Shift], Enter), "⇧Enter");
        assert_eq!(shortcut(mac, &[], Enter), "Enter");
        assert_eq!(modifier(mac, Ctrl), "⌘");
        // Control, Option, Shift, Command, whatever order they are given in
        assert_eq!(shortcut(mac, &[Ctrl, Shift, Alt, Meta], Char('k')), "⌃⌥⇧⌘K");
        assert_eq!(shortcut(mac, &[Ctrl, Shift], Char('z')), "⇧⌘Z");
        assert_eq!(shortcut(mac, &[Ctrl, Meta], Char('f')), "⌃⌘F");
    }

    /// The file manager by its name where every system has the same one.
    #[test]
    fn the_folder_button_names_the_file_manager() {
        assert_eq!(reveal_label(Platform::Windows), "Show in Explorer");
        assert_eq!(reveal_label(Platform::MacOs), "Show in Finder");
        assert_eq!(reveal_label(Platform::Linux), "Show folder");
    }
}
