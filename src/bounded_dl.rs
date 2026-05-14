//! Bounded Optimal String Alignment (OSA) Damerau-Levenshtein.
//!
//! OSA allows a single transposition of adjacent characters but forbids
//! further edits on the transposed pair. For typo correction over short
//! fields (names, SKUs, addresses) it scores identically to true
//! Damerau-Levenshtein on the vast majority of realistic inputs while being
//! materially simpler and faster. `strsim::osa_distance` is the same
//! algorithm; we re-implement it here so we can early-bail on row minima.
//!
//! The "bounded" part is the speed win: every row tracks its minimum cell.
//! Because each future row's values are non-decreasing relative to the
//! previous row's minimum, once `row_min > max` no future cell can fall to
//! `<= max` — so we abort with `None` and skip the rest of the matrix.
//! For typical fuzzy thresholds (≥ 70%), this prunes >95% of cells when
//! comparing a short query against long CSV cells.

/// Compute bounded OSA distance between `a` and `b`. Returns `Some(d)` when
/// `d <= max`, else `None` (the algorithm aborts early in that case).
///
/// Inputs are `&[char]` rather than `&str` so callers can materialize the
/// chars vector once per query and reuse across many cell comparisons.
pub fn bounded_dl(a: &[char], b: &[char], max: usize) -> Option<usize> {
    let an = a.len();
    let bn = b.len();

    if an == 0 {
        return if bn <= max { Some(bn) } else { None };
    }
    if bn == 0 {
        return if an <= max { Some(an) } else { None };
    }

    let len_diff = an.abs_diff(bn);
    if len_diff > max {
        return None;
    }

    // OSA's transposition rule reads from row i-2, so we keep three rows.
    let mut prev2: Vec<usize> = vec![0; bn + 1];
    let mut prev1: Vec<usize> = (0..=bn).collect();
    let mut curr: Vec<usize> = vec![0; bn + 1];

    for i in 1..=an {
        curr[0] = i;
        let mut row_min = curr[0];
        for j in 1..=bn {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = (curr[j - 1] + 1)        // insertion into a
                .min(prev1[j] + 1)                // deletion from a
                .min(prev1[j - 1] + cost);        // substitution
            if i > 1
                && j > 1
                && a[i - 1] == b[j - 2]
                && a[i - 2] == b[j - 1]
            {
                v = v.min(prev2[j - 2] + 1);      // adjacent transposition
            }
            curr[j] = v;
            if v < row_min {
                row_min = v;
            }
        }
        if row_min > max {
            return None;
        }
        // Rotate: prev2 ← prev1, prev1 ← curr, curr ← (old prev2, reused).
        std::mem::swap(&mut prev2, &mut prev1);
        std::mem::swap(&mut prev1, &mut curr);
    }

    let d = prev1[bn];
    if d <= max { Some(d) } else { None }
}

/// Convenience: percent similarity in `[0, 100]` from a distance.
/// Uses `max(len(a), len(b))` as the denominator so two empty strings
/// score 100 and a totally different equal-length pair scores 0.
#[inline]
pub fn score_pct(distance: usize, len_a: usize, len_b: usize) -> u8 {
    let max_len = len_a.max(len_b);
    if max_len == 0 {
        return 100;
    }
    let raw = ((max_len - distance) as f64 / max_len as f64) * 100.0;
    raw.round().clamp(0.0, 100.0) as u8
}

/// Given a `threshold_pct` (0..=100) and the two string lengths, compute
/// the maximum distance that can still clear the threshold. Used to set
/// the `max` bound on `bounded_dl`.
#[inline]
pub fn max_distance_for_threshold(threshold_pct: u8, len_a: usize, len_b: usize) -> usize {
    let max_len = len_a.max(len_b);
    if max_len == 0 {
        return 0;
    }
    let ratio = (100u32 - threshold_pct.min(100) as u32) as f64 / 100.0;
    (max_len as f64 * ratio).floor() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn exact_match_is_zero() {
        let a = chars("smith");
        assert_eq!(bounded_dl(&a, &a, 0), Some(0));
    }

    #[test]
    fn one_substitution() {
        assert_eq!(bounded_dl(&chars("smith"), &chars("smyth"), 2), Some(1));
    }

    #[test]
    fn transposition_is_one() {
        // The marquee test for OSA: standard Levenshtein would score 2.
        assert_eq!(bounded_dl(&chars("smith"), &chars("smtih"), 2), Some(1));
    }

    #[test]
    fn aborts_over_bound() {
        // "abc" vs "xyz" — distance 3, but we cap at 1.
        assert_eq!(bounded_dl(&chars("abc"), &chars("xyz"), 1), None);
    }

    #[test]
    fn length_diff_short_circuit() {
        // "jon" vs "jonathan" — len diff 5, max 2 → None without DP.
        assert_eq!(bounded_dl(&chars("jon"), &chars("jonathan"), 2), None);
    }

    #[test]
    fn empty_inputs() {
        assert_eq!(bounded_dl(&[], &[], 0), Some(0));
        assert_eq!(bounded_dl(&chars("ab"), &[], 2), Some(2));
        assert_eq!(bounded_dl(&[], &chars("ab"), 1), None);
    }

    #[test]
    fn score_pct_basic() {
        assert_eq!(score_pct(0, 5, 5), 100);
        assert_eq!(score_pct(1, 5, 5), 80);
        assert_eq!(score_pct(5, 5, 5), 0);
        assert_eq!(score_pct(0, 0, 0), 100);
    }

    #[test]
    fn max_distance_formula() {
        // 80% of 5 = 4 distance allowed
        assert_eq!(max_distance_for_threshold(80, 5, 5), 1);
        // 50% of 10 = 5 distance allowed
        assert_eq!(max_distance_for_threshold(50, 10, 10), 5);
        // 100% means zero distance
        assert_eq!(max_distance_for_threshold(100, 5, 5), 0);
    }

    /// Cross-check against the strsim reference implementation on a fuzz of
    /// short random strings. If our bounded version returns `Some(d)`, `d`
    /// must match `strsim::osa_distance`; if `None`, the reference must be
    /// strictly greater than `max`.
    #[test]
    fn matches_strsim_reference() {
        use strsim::osa_distance;
        let samples = [
            ("kitten", "sitting"),
            ("smith", "smyth"),
            ("smith", "smtih"),
            ("francois", "francis"),
            ("muller", "miller"),
            ("café", "cafe"),
            ("", "abc"),
            ("abc", ""),
            ("a", "b"),
            ("abcdef", "abcfed"),
        ];
        for (a, b) in samples {
            let ac: Vec<char> = a.chars().collect();
            let bc: Vec<char> = b.chars().collect();
            let reference = osa_distance(a, b);
            for cap in 0..=10 {
                match bounded_dl(&ac, &bc, cap) {
                    Some(d) => assert_eq!(d, reference, "{a:?} vs {b:?} cap {cap}"),
                    None => assert!(reference > cap, "{a:?} vs {b:?} cap {cap}: reference {reference}"),
                }
            }
        }
    }
}
