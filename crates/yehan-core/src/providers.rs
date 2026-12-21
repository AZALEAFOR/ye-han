//! Provider catalog (官服 + 14 channel candidates). OWNER: A04, evidence text from A01.
//!
//! Each entry declares the six capabilities with evidence. Nothing here may claim
//! `Direct` without local evidence recorded in docs/qa/login-results.md.

use crate::contract::*;

/// The full catalog in display order (official first, then channels).
pub fn catalog() -> Vec<ProviderInfo> {
    unimplemented!("A04")
}

/// Look up one provider.
pub fn find(provider: ProviderRef) -> Option<ProviderInfo> {
    catalog().into_iter().find(|p| p.provider == provider)
}
