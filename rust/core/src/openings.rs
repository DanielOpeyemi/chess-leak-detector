//! Groups openings into families so the statistics have real sample sizes.
//! Chess.com names every game by its exact line; counting by that would
//! split 40 Italian games into 25 buckets of one or two.

const FAMILY_END: [&str; 7] = ["Defense", "Defence", "Opening", "Game", "Gambit", "Attack", "System"];
const KEEP_NEXT: [&str; 3] = ["Accepted", "Declined", "Refused"];
const POSSESSIVE: [(&str, &str); 9] = [
    ("Queens", "Queen's"), ("Kings", "King's"), ("Bishops", "Bishop's"), ("Petrovs", "Petrov's"),
    ("Alekhines", "Alekhine's"), ("Owens", "Owen's"), ("Birds", "Bird's"), ("Larsens", "Larsen's"),
    ("Philidors", "Philidor's"),
];
const HYPHENATED: [(&str, &str); 6] = [
    ("Caro Kann", "Caro-Kann"), ("Nimzo Indian", "Nimzo-Indian"), ("Semi Slav", "Semi-Slav"),
    ("Nimzowitsch Larsen", "Nimzowitsch-Larsen"), ("Blackmar Diemer", "Blackmar-Diemer"),
    ("Bogo Indian", "Bogo-Indian"),
];
pub const UNKNOWN: &str = "Unknown opening";

fn pretty(words: &[&str]) -> String {
    let text = words.iter()
        .map(|w| POSSESSIVE.iter().find(|(plain, _)| plain == w).map_or(*w, |(_, nice)| nice))
        .collect::<Vec<_>>().join(" ");
    HYPHENATED.iter().fold(text, |t, (plain, nice)| t.replace(plain, nice))
}

/// ".../Italian-Game-Two-Knights-4...h6" becomes "Italian Game".
pub fn from_chesscom_url(url: &str) -> String {
    let slug = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    // Move notation ("4...h6", "e4") marks the end of the name.
    let words: Vec<&str> = slug.split('-')
        .take_while(|t| !t.is_empty() && !t.contains('.') && !t.chars().any(char::is_numeric)).collect();
    if words.is_empty() {
        return UNKNOWN.into();
    }
    match words.iter().position(|w| FAMILY_END.contains(w)) {
        None => pretty(&words[..words.len().min(3)]),
        Some(end) => {
            let keep = words.get(end + 1).is_some_and(|w| KEEP_NEXT.contains(w));
            pretty(&words[..=end + usize::from(keep)])
        }
    }
}

/// Lichess already writes "Sicilian Defense: Closed".
pub fn from_lichess_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() || name == "?" {
        return UNKNOWN.into();
    }
    name.split([':', ',']).next().unwrap_or(name).trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        let f = |s: &str| from_chesscom_url(&format!("https://www.chess.com/openings/{s}"));
        assert_eq!(f("Italian-Game-Two-Knights-Modern-Bishops-Opening-4...h6-5.c3"), "Italian Game");
        assert_eq!(f("Queens-Gambit-Declined-3.Nc3"), "Queen's Gambit Declined");
        assert_eq!(f("Caro-Kann-Defense-Advance-Variation"), "Caro-Kann Defense");
        assert_eq!(f("1...e5"), UNKNOWN);
        assert_eq!(from_lichess_name("Sicilian Defense: Closed"), "Sicilian Defense");
    }
}
