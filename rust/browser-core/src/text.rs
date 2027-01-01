//! Fitting text into fixed-width cells.

/// `text` cut to `cells` characters; a text that does not fit ends in `...`.
pub fn fit(text: &str, cells: usize) -> String {
    if text.chars().count() <= cells {
        return text.to_owned();
    }
    let dots = cells.min(3);
    text.chars()
        .take(cells - dots)
        .chain("...".chars().take(dots))
        .collect()
}

/// A page's title as the start of a file name the system takes: no slashes, controls, leading dots or double
/// spaces, at most 100 bytes.
pub fn file_stem(title: &str) -> String {
    let plain: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut name = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_start_matches('.').replace("..", ".");
    let mut end = name.len().min(100);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.truncate(end);
    let name = name.trim();
    if name.is_empty() { "page" } else { name }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{file_stem, fit};

    #[test]
    fn a_title_becomes_a_file_name() {
        assert_eq!(file_stem("a/b  ..c"), "a b .c");
        assert_eq!(file_stem(".."), "page");
    }

    #[test]
    fn cuts_by_characters() {
        assert_eq!(fit("abc", 3), "abc");
        assert_eq!(fit("abcdef", 5), "ab...");
        assert_eq!(fit("ééééé", 4), "é...");
        assert_eq!(fit("abc", 2), "..");
        assert_eq!(fit("ab", 0), "");
    }
}
