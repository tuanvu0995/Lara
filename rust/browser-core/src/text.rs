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

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn cuts_by_characters() {
        assert_eq!(fit("abc", 3), "abc");
        assert_eq!(fit("abcdef", 5), "ab...");
        assert_eq!(fit("ééééé", 4), "é...");
        assert_eq!(fit("abc", 2), "..");
        assert_eq!(fit("ab", 0), "");
    }
}
