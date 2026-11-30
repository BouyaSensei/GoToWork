/// Stable string hashing used for ids.
///
/// This is the JavaScript `hashString` from `src/shared/manualPostings.ts`, kept
/// bit-for-bit: ids land in the persisted store (`appliedJobIds`, `jobId` of a
/// candidacy) and are compared by the tests, so changing the encoding would
/// invalidate a user's existing state.
///
/// JS `charCodeAt` yields UTF-16 code units, so the scan is over UTF-16 units,
/// not bytes — non-ASCII text hashes identically in both implementations.

const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

pub fn hash_string(s: &str) -> String {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(unit as i32);
    }
    to_base36(h as u32)
}

fn to_base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("base36 digits are ASCII")
}

/// A random-enough unique id (used for applications and runs, as the TS version
/// used `randomUUID()` / `Date.now()`).
pub fn unique_id(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Mix the counter of the process so two calls in the same nanosecond differ.
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let raw = (nanos as u64) ^ (seq as u64).wrapping_mul(0x9e3779b97f4a7c15);
    format!("{prefix}{}", to_base36_u64(raw))
}

static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn to_base36_u64(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("base36 digits are ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values produced by the TypeScript implementation (node -e) — the parity
    /// anchor for ids across the port.
    #[test]
    fn hash_string_matches_the_typescript_implementation() {
        assert_eq!(hash_string("hello"), "1n1e4y");
        assert_eq!(hash_string("Frontend Developer|https://acme.dev/jobs/1"), "mxdayf");
        assert_eq!(hash_string(""), "0");
        // Non-ASCII: the same UTF-16 units are hashed as in JS.
        assert_eq!(hash_string("Ingénieur React"), "14wcx27");
    }

    #[test]
    fn unique_ids_are_unique_and_prefixed() {
        let a = unique_id("run_");
        let b = unique_id("run_");
        assert!(a.starts_with("run_"));
        assert_ne!(a, b);
    }
}
