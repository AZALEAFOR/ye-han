//! Case-insensitive channel/profile search with pinyin initials and aliases. OWNER: A04.
//!
//! Normalisation (applied to both the query and every candidate string):
//! - full-width ASCII forms (U+FF01..=U+FF5E, e.g. `ＢＩＬＩ`, `４３９９`, `（`) → half-width;
//! - ideographic space (U+3000) and all other whitespace are removed, so `b 站` == `b站`;
//! - ASCII letters are lower-cased (Chinese is unaffected).
//!
//! Pinyin initials are not computed from Chinese characters (that would need a
//! dictionary); they are listed explicitly in each provider's `aliases` (e.g. `blbl`,
//! `xm`, `lx`). In addition, for multi-word candidate strings the initials of the words
//! are matched (e.g. a remark `Night Owl` matches `no`).

use crate::contract::*;

/// Normalise one string for matching (see module docs).
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            let c = match c as u32 {
                0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                0x3000 => ' ',
                _ => c,
            };
            if c.is_whitespace() {
                None
            } else {
                Some(c.to_ascii_lowercase())
            }
        })
        .collect()
}

/// Initials of the whitespace/`-`/`_`-separated words of `s`, normalised. Single-word
/// strings return `None` (their initial alone would match far too much).
fn word_initials(s: &str) -> Option<String> {
    let words: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '\u{3000}')
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() < 2 {
        return None;
    }
    Some(normalize(
        &words
            .iter()
            .filter_map(|w| w.chars().next())
            .collect::<String>(),
    ))
}

/// True when the already-normalised `query` matches `candidate` by substring or word initials.
fn matches_normalized(candidate: &str, query: &str) -> bool {
    if normalize(candidate).contains(query) {
        return true;
    }
    word_initials(candidate).is_some_and(|i| i.starts_with(query))
}

/// True when `query` (raw user input) matches any of `candidates`. Empty query matches.
pub fn matches_query<'s>(candidates: impl IntoIterator<Item = &'s str>, query: &str) -> bool {
    let q = normalize(query);
    if q.is_empty() {
        return true;
    }
    candidates.into_iter().any(|c| matches_normalized(c, &q))
}

/// Return providers matching `query` (trimmed, case-insensitive; matches display
/// name, aliases, initials). Empty query returns all, in catalog order.
pub fn search_providers<'a>(providers: &'a [ProviderInfo], query: &str) -> Vec<&'a ProviderInfo> {
    providers
        .iter()
        .filter(|p| {
            matches_query(
                std::iter::once(p.display_name.as_str())
                    .chain(std::iter::once(p.id.as_str()))
                    .chain(p.aliases.iter().map(String::as_str)),
                query,
            )
        })
        .collect()
}

/// Return profiles whose remark or note matches `query`, or whose provider (official /
/// channel) matches it by name or alias. Soft-deleted profiles are never returned.
/// Empty query returns all live profiles, in the given order.
pub fn search_profiles<'a>(
    profiles: &'a [Profile],
    providers: &[ProviderInfo],
    query: &str,
) -> Vec<&'a Profile> {
    profiles
        .iter()
        .filter(|p| p.deleted_at.is_none())
        .filter(|p| {
            let own = std::iter::once(p.remark.as_str()).chain(p.note.as_deref());
            if matches_query(own, query) {
                return true;
            }
            let Some(provider) = p.provider() else {
                return false;
            };
            providers
                .iter()
                .filter(|info| info.provider == provider)
                .any(|info| {
                    matches_query(
                        std::iter::once(info.display_name.as_str())
                            .chain(info.aliases.iter().map(String::as_str)),
                        query,
                    )
                })
        })
        .collect()
}
