//! Profile id generation.
//!
//! Format: 26 Crockford base32 characters (ULID layout): 48-bit millisecond
//! timestamp (taken from the caller's `now`) followed by 80 bits of randomness.
//!
//! Randomness source: `std::collections::hash_map::RandomState`. Every
//! `RandomState::new()` carries SipHash keys seeded from the OS RNG once per
//! thread and then perturbed per instance, so hashing (wall-clock nanos, a
//! process-wide counter, thread id) through two fresh states gives values that
//! are unpredictable to other processes and unique within this process. Ids
//! are not security tokens; they only need to be unique and non-guessable
//! enough not to leak ordering beyond the timestamp. No extra crate needed.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
static COUNTER: AtomicU64 = AtomicU64::new(0);

fn random_u64(salt: u64) -> u64 {
    let state = RandomState::new();
    let mut h = state.build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos.hash(&mut h);
    COUNTER.fetch_add(1, Ordering::Relaxed).hash(&mut h);
    std::thread::current().id().hash(&mut h);
    salt.hash(&mut h);
    h.finish()
}

/// New 26-char id whose first 10 characters encode `now_ms`.
pub fn new_id(now_ms: i64) -> String {
    let ts = (now_ms.max(0) as u128) & ((1u128 << 48) - 1);
    let rand_hi = random_u64(1) as u128 & 0xFFFF; // 16 bits
    let rand_lo = random_u64(2) as u128; // 64 bits
    let value: u128 = (ts << 80) | (rand_hi << 64) | rand_lo;
    let mut out = [0u8; 26];
    for (i, slot) in out.iter_mut().enumerate() {
        let shift = 5 * (25 - i);
        *slot = CROCKFORD[((value >> shift) & 0x1F) as usize];
    }
    // All bytes come from CROCKFORD, which is ASCII.
    String::from_utf8(out.to_vec()).unwrap_or_default()
}

/// Shape check only (length + alphabet).
pub fn looks_like_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|b| CROCKFORD.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_sorted_and_well_formed() {
        let mut seen = HashSet::new();
        let a = new_id(1_000);
        let b = new_id(2_000);
        assert!(a < b);
        for _ in 0..10_000 {
            let id = new_id(1_766_400_000_000);
            assert!(looks_like_id(&id), "{id}");
            assert!(seen.insert(id));
        }
    }
}
