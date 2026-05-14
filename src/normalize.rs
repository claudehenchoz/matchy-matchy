//! Fold text into a canonical form for comparison.
//!
//! Two stages:
//!  1. `deunicode` — transliterates everything to ASCII (café→cafe, ñ→n,
//!     東京→Dong Jing). Chosen over `unicode-normalization` because we want a
//!     single comparison alphabet (lowercase ASCII) regardless of source
//!     script, so Damerau-Levenshtein scores are commensurable.
//!  2. Lowercase + whitespace collapse + trim. After this point exact-match
//!     and fuzzy-match operate on the same canonical strings.

/// Normalize `s` to lowercase ASCII with collapsed whitespace.
pub fn normalize(s: &str) -> String {
    let de = deunicode::deunicode(s);
    let mut out = String::with_capacity(de.len());
    let mut prev_space = true; // suppresses leading whitespace
    for c in de.chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diacritics_stripped() {
        assert_eq!(normalize("Café"), "cafe");
        assert_eq!(normalize("naïve"), "naive");
        assert_eq!(normalize("Müller"), "muller");
        assert_eq!(normalize("Çelik"), "celik");
        assert_eq!(normalize("François"), "francois");
    }

    #[test]
    fn whitespace_collapsed() {
        assert_eq!(normalize("  Smith ,  Jr.  "), "smith , jr.");
        assert_eq!(normalize("a\tb\nc"), "a b c");
    }

    #[test]
    fn empty_and_only_whitespace() {
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("   "), "");
    }

    #[test]
    fn non_latin_transliterated() {
        // We don't pin the exact deunicode output — just that something
        // ASCII comes out, lowercased.
        let out = normalize("東京");
        assert!(out.chars().all(|c| c.is_ascii()));
        assert_eq!(out, out.to_lowercase());
    }
}
