pub mod catalog;
pub mod cli;
pub mod folders;
pub mod library;
pub mod matching;
pub mod player;
pub mod provider;
#[cfg(windows)]
pub mod tray;

fn unsafe_display(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Keep untrusted filenames and provider fields on one line without terminal or bidi controls.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !unsafe_display(*c)).collect()
}
