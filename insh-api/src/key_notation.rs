//! Keys written out as text, the way vim writes them.

use crate::editor::EditorKey;

/// Keys written out as text, the way vim writes them.
///
/// Every character is the key which types it, apart from the special keys, which are written
/// between angle brackets: `<Esc>`, `<CR>`, `<Tab>`, `<BS>`, `<Space>`, `<Up>`, `<Down>`,
/// `<Left>`, `<Right>`, `<C-x>` for a letter held with control, and `<lt>` for a `<`. A newline is
/// the enter key and a tab is the tab key.
pub struct KeyNotation;

/// One key written out as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    /// A character.
    Char(char),
    /// A character held with control.
    Control(char),
    /// The escape key.
    Escape,
    /// The enter key.
    Enter,
    /// The tab key.
    Tab,
    /// The backspace key.
    Backspace,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
    /// The left arrow.
    Left,
    /// The right arrow.
    Right,
}

impl KeyNotation {
    /// Return the keys the text says to press in the editor.
    ///
    /// NOTE: The editor has no arrow keys, so those are left out.
    pub fn editor_keys(text: &str) -> Vec<EditorKey> {
        return Self::written(text)
            .into_iter()
            .filter_map(|written| match written {
                Written::Char(character) => Some(EditorKey::Char(character)),
                Written::Control(character) => Some(EditorKey::Control(character)),
                Written::Escape => Some(EditorKey::Escape),
                Written::Enter => Some(EditorKey::Enter),
                Written::Tab => Some(EditorKey::Tab),
                Written::Backspace => Some(EditorKey::Backspace),
                Written::Up | Written::Down | Written::Left | Written::Right => None,
            })
            .collect();
    }

    /// Return the bytes a terminal sends for the keys the text says to press.
    pub fn terminal_bytes(text: &str) -> Vec<u8> {
        let mut bytes: Vec<u8> = Vec::new();
        for written in Self::written(text) {
            match written {
                Written::Char(character) => {
                    let mut buffer: [u8; 4] = [0; 4];
                    bytes.extend(character.encode_utf8(&mut buffer).as_bytes());
                }
                // NOTE: A letter held with control sends the letter's place in the alphabet.
                Written::Control(character) => {
                    bytes.push((character.to_ascii_lowercase() as u8) & 0x1f)
                }
                Written::Escape => bytes.push(0x1b),
                Written::Enter => bytes.push(b'\r'),
                Written::Tab => bytes.push(b'\t'),
                Written::Backspace => bytes.push(0x7f),
                Written::Up => bytes.extend(b"\x1b[A"),
                Written::Down => bytes.extend(b"\x1b[B"),
                Written::Right => bytes.extend(b"\x1b[C"),
                Written::Left => bytes.extend(b"\x1b[D"),
            }
        }
        return bytes;
    }

    /// Return the keys the text is written as.
    fn written(text: &str) -> Vec<Written> {
        let mut keys: Vec<Written> = Vec::new();
        let mut rest: &str = text;

        while let Some(character) = rest.chars().next() {
            if character == '<' {
                if let Some((key, length)) = Self::special(rest) {
                    keys.push(key);
                    rest = &rest[length..];
                    continue;
                }
            }

            keys.push(match character {
                '\n' => Written::Enter,
                '\t' => Written::Tab,
                character => Written::Char(character),
            });
            rest = &rest[character.len_utf8()..];
        }

        return keys;
    }

    /// Return the special key the text starts with, along with how many bytes it is written in.
    ///
    /// NOTE: A `<` which does not start a special key is just a `<`, the same as in vim.
    fn special(text: &str) -> Option<(Written, usize)> {
        let end: usize = text.find('>')?;
        let name: &str = &text[1..end];

        let key: Written = match name.to_lowercase().as_str() {
            "esc" => Written::Escape,
            "cr" | "enter" | "return" => Written::Enter,
            "tab" => Written::Tab,
            "bs" | "backspace" => Written::Backspace,
            "lt" => Written::Char('<'),
            "space" => Written::Char(' '),
            "up" => Written::Up,
            "down" => Written::Down,
            "left" => Written::Left,
            "right" => Written::Right,
            lowered => {
                let letter: &str = lowered.strip_prefix("c-")?;
                let mut letters = letter.chars();
                match (letters.next(), letters.next()) {
                    (Some(letter), None) => Written::Control(letter),
                    _ => return None,
                }
            }
        };

        return Some((key, end + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use test_case::test_case;

    #[test_case("ix", vec![EditorKey::Char('i'), EditorKey::Char('x')]; "characters")]
    #[test_case("i<Esc>", vec![EditorKey::Char('i'), EditorKey::Escape]; "escape")]
    #[test_case(":w<CR>", vec![EditorKey::Char(':'), EditorKey::Char('w'), EditorKey::Enter]; "enter")]
    #[test_case("<C-r><c-V>", vec![EditorKey::Control('r'), EditorKey::Control('v')]; "control")]
    #[test_case("<lt>a>", vec![EditorKey::Char('<'), EditorKey::Char('a'), EditorKey::Char('>')]; "a written less than")]
    #[test_case("a<b", vec![EditorKey::Char('a'), EditorKey::Char('<'), EditorKey::Char('b')]; "a less than on its own")]
    #[test_case("<nope>", "<nope>".chars().map(EditorKey::Char).collect(); "a less than which starts no special key")]
    #[test_case("a\nb\t", vec![EditorKey::Char('a'), EditorKey::Enter, EditorKey::Char('b'), EditorKey::Tab]; "a newline and a tab")]
    #[test_case("é<BS>", vec![EditorKey::Char('é'), EditorKey::Backspace]; "a character of more than a byte")]
    #[test_case("<Up>x", vec![EditorKey::Char('x')]; "an arrow, which the editor has none of")]
    fn test_editor_keys(text: &str, expected: Vec<EditorKey>) {
        assert_eq!(KeyNotation::editor_keys(text), expected);
    }

    #[test_case("ls<CR>", b"ls\r"; "a command")]
    #[test_case("<C-c>", b"\x03"; "control and a letter")]
    #[test_case("<Esc><Up>", b"\x1b\x1b[A"; "escape and an arrow")]
    #[test_case("<BS><Tab>", b"\x7f\t"; "backspace and tab")]
    fn test_terminal_bytes(text: &str, expected: &[u8]) {
        assert_eq!(KeyNotation::terminal_bytes(text), expected);
    }
}
