//! Turns lines of text into screen rows of a fixed width.
//!
//! Text is wrapped, never truncated: what the signer asks the user to
//! read must be visible in full.

/// Wrap each line into rows of at most `cols` characters.
pub fn wrap_lines(lines: &[&str], cols: usize) -> Vec<String> {
    lines.iter().flat_map(|line| chunks(line, cols)).collect()
}

/// Wrap a message into rows of at most `cols` characters, breaking at
/// spaces where possible and preserving explicit screen rows.
pub fn wrap_message(text: &str, cols: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split_whitespace() {
            for piece in chunks(word, cols) {
                let needed = current.chars().count() + 1 + piece.chars().count();
                if current.is_empty() {
                    current = piece;
                } else if needed <= cols {
                    current.push(' ');
                    current.push_str(&piece);
                } else {
                    rows.push(std::mem::replace(&mut current, piece));
                }
            }
        }
        rows.push(current);
    }
    rows
}

/// Split `text` into pieces of at most `width` characters (at least one
/// piece, even for empty text).
fn chunks(text: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(width.max(1))
        .map(|c| c.iter().collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_line_is_one_row() {
        assert_eq!(wrap_lines(&["fee: 170000"], 15), vec!["fee: 170000"]);
    }

    #[test]
    fn long_line_wraps_without_losing_characters() {
        let addr = "addr1qxy2kgdygjrsqtzq2n0yrf2493p83kkfjhx0wlh";
        let rows = wrap_lines(&[addr], 15);
        assert!(rows.iter().all(|r| r.chars().count() <= 15));
        assert_eq!(rows.concat(), addr);
    }

    #[test]
    fn an_empty_line_keeps_its_row() {
        assert_eq!(wrap_lines(&["a", "", "b"], 15), vec!["a", "", "b"]);
    }

    #[test]
    fn message_breaks_at_spaces() {
        assert_eq!(
            wrap_message("Insert USB stick", 10),
            vec!["Insert USB", "stick"]
        );
    }

    #[test]
    fn bluetooth_actions_keep_their_own_rows() {
        assert_eq!(
            wrap_message("Bluetooth ready\n\n#5 Pair laptop\n#6 Keys", 22),
            ["Bluetooth ready", "", "#5 Pair laptop", "#6 Keys"]
        );
    }

    #[test]
    fn message_splits_overlong_words() {
        assert_eq!(wrap_message("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }
}
