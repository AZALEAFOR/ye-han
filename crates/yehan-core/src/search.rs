//! Case-insensitive channel/profile search with pinyin initials and aliases. OWNER: A04.

use crate::contract::*;

/// Return providers matching `query` (trimmed, case-insensitive; matches display
/// name, aliases, initials). Empty query returns all, in catalog order.
pub fn search_providers<'a>(providers: &'a [ProviderInfo], query: &str) -> Vec<&'a ProviderInfo> {
    let _ = (providers, query);
    unimplemented!("A04")
}
