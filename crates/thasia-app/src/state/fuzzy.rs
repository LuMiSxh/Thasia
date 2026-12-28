const TIER_WIDTH: i32 = 100_000;

#[derive(Clone, Copy)]
enum Tier {
    Typo = 1,
    Subsequence = 2,
    Substring = 3,
    WordStart = 4,
    Prefix = 5,
    Exact = 6,
}

/// Scores how well `candidate` matches `query`: `None` is no match, higher is better.
///
/// Case, whitespace and punctuation are ignored on both sides. Tiers, best first: exact,
/// prefix, start of a word (including camelCase), contiguous substring, in-order
/// subsequence spanning at most three times the query, and one typo (queries of four or
/// more characters) at the start of the name or of a word.
pub(crate) fn score(query: &str, candidate: &str) -> Option<i32> {
    let query: Vec<char> = query
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let name = Name::new(candidate);
    contiguous(&name, &query)
        .or_else(|| subsequence(&name, &query))
        .or_else(|| typo(&name, &query))
}

/// A candidate reduced to its lowercased alphanumerics, with a flag per char marking where
/// a word starts: after a separator, or at a lower-to-upper camelCase change.
struct Name {
    chars: Vec<char>,
    word_starts: Vec<bool>,
}

impl Name {
    fn new(candidate: &str) -> Self {
        let mut name = Self {
            chars: Vec::new(),
            word_starts: Vec::new(),
        };
        let mut prev: Option<char> = None;
        for ch in candidate.chars() {
            let starts_word = prev
                .is_none_or(|p| !p.is_alphanumeric() || (p.is_lowercase() && ch.is_uppercase()));
            prev = Some(ch);
            if !ch.is_alphanumeric() {
                continue;
            }
            for lower in ch.to_lowercase() {
                name.chars.push(lower);
                name.word_starts.push(starts_word);
            }
        }
        name
    }
}

fn contiguous(name: &Name, query: &[char]) -> Option<i32> {
    let mut first_hit = None;
    let mut word_hit = None;
    for (start, window) in name.chars.windows(query.len()).enumerate() {
        if window != query {
            continue;
        }
        if name.word_starts[start] {
            word_hit = Some(start);
            break;
        }
        first_hit.get_or_insert(start);
    }
    match word_hit {
        Some(0) if name.chars.len() == query.len() => Some(tiered(Tier::Exact, 0)),
        Some(0) => Some(tiered(Tier::Prefix, name.chars.len())),
        Some(start) => Some(tiered(Tier::WordStart, name.chars.len() + start)),
        None => first_hit.map(|start| tiered(Tier::Substring, name.chars.len() + start)),
    }
}

/// Uses the tightest in-order match over all starting chars, so a sparse match is only
/// accepted when some alignment of the query fits in three times its length.
fn subsequence(name: &Name, query: &[char]) -> Option<i32> {
    let span = name
        .chars
        .iter()
        .enumerate()
        .filter(|(_, ch)| **ch == query[0])
        .filter_map(|(start, _)| {
            let mut matched = 0;
            name.chars[start..]
                .iter()
                .position(|ch| {
                    if *ch == query[matched] {
                        matched += 1;
                    }
                    matched == query.len()
                })
                .map(|offset| offset + 1)
        })
        .min()?;
    (span <= query.len() * 3).then(|| tiered(Tier::Subsequence, name.chars.len() + span))
}

fn typo(name: &Name, query: &[char]) -> Option<i32> {
    let len = query.len();
    if len < 4 {
        return None;
    }
    (0..name.chars.len())
        .filter(|&start| name.word_starts[start])
        .flat_map(|start| (len - 1..=len + 1).map(move |window| (start, window)))
        .filter(|&(start, window)| start + window <= name.chars.len())
        .find(|&(start, window)| within_one_edit(query, &name.chars[start..start + window]))
        .map(|(start, _)| tiered(Tier::Typo, name.chars.len() + start))
}

/// True when `a` and `b` differ by one substituted, inserted, deleted or adjacently
/// swapped char.
fn within_one_edit(a: &[char], b: &[char]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if long.len() - short.len() > 1 {
        return false;
    }
    let split = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    let (short_rest, long_rest) = (&short[split..], &long[split..]);
    if short.len() == long.len() {
        short_rest.is_empty()
            || short_rest[1..] == long_rest[1..]
            || (short_rest.len() >= 2
                && short_rest[0] == long_rest[1]
                && short_rest[1] == long_rest[0]
                && short_rest[2..] == long_rest[2..])
    } else {
        short_rest == &long_rest[1..]
    }
}

/// Higher tiers always outrank lower ones; within a tier a smaller `penalty` scores higher.
fn tiered(tier: Tier, penalty: usize) -> i32 {
    let penalty = i32::try_from(penalty)
        .unwrap_or(TIER_WIDTH - 1)
        .min(TIER_WIDTH - 1);
    tier as i32 * TIER_WIDTH - penalty
}

#[cfg(test)]
mod tests {
    use super::score;

    fn scored(query: &str, candidate: &str) -> i32 {
        score(query, candidate).expect("expected a match")
    }

    #[test]
    fn query_matches_ignoring_case_whitespace_and_punctuation() {
        assert!(score("manga dex", "MangaDex").is_some());
        assert!(score("asurascans", "Asura Scans").is_some());
        assert!(score("MANGADEX", "mangadex").is_some());
    }

    #[test]
    fn empty_query_scores_zero() {
        assert_eq!(score("", "MangaDex"), Some(0));
        assert_eq!(score("  -", "MangaDex"), Some(0));
    }

    #[test]
    fn unrelated_name_does_not_match() {
        assert_eq!(score("mangadex", "Bato"), None);
    }

    #[test]
    fn word_starts_include_camel_case_and_separators() {
        assert!(score("dex", "MangaDex").is_some());
        assert!(score("scans", "Asura Scans").is_some());
    }

    #[test]
    fn subsequence_matches_with_gaps_within_span_limit() {
        assert!(score("mgdx", "MangaDex").is_some());
        assert!(score("abc", "a1b2c").is_some());
        assert!(score("abc", "axxxxxxxxxbxxxxxxxxc").is_none());
    }

    #[test]
    fn one_typo_matches_queries_of_four_or_more_chars() {
        assert!(score("mangadec", "MangaDex").is_some());
        assert!(score("magnadex", "MangaDex").is_some());
        assert!(score("mangadexs", "MangaDex").is_some());
        assert!(score("mangadx", "MangaDex").is_some());
        assert!(score("scens", "Asura Scans").is_some());
        assert!(score("mang", "Asura").is_none());
    }

    #[test]
    fn tiers_rank_exact_prefix_word_substring_subsequence_typo() {
        let exact = scored("mangadex", "MangaDex");
        let prefix = scored("mangadex", "MangaDex Plus");
        assert!(exact > prefix);

        let prefix = scored("dex", "Dexter");
        let word = scored("dex", "MangaDex");
        let substring = scored("dex", "Mandexa");
        let subsequence = scored("dex", "Dodo Ex");
        assert!(prefix > word);
        assert!(word > substring);
        assert!(substring > subsequence);

        assert!(scored("mangadec", "Manga Dex Cosmic") > scored("mangadec", "MangaDex"));
    }

    #[test]
    fn shorter_candidate_ranks_higher_within_a_tier() {
        assert!(scored("dex", "Dexter") > scored("dex", "Dexterity Scans"));
    }

    #[test]
    fn non_ascii_names_match_by_char() {
        assert!(score("éclair", "Éclair Comics").is_some());
        assert!(score("ōkami", "Ōkami—Scans").is_some());
        assert!(score("scans", "Ōkami—Scans").is_some());
    }
}
