//! The turns of an account's task changes, and how many tasks it may duplicate.
pub(super) use kamille_platform::lane::{Missed, WAIT, run};
use kamille_platform::limits::{Bucket, Limits};
use std::sync::LazyLock;

/// Counts a request to duplicate several tasks. Past the limit, the seconds
/// until the next one.
pub(super) fn copies(user: &str) -> Option<u64> {
    static COPIES: LazyLock<Limits> = LazyLock::new(Limits::default);
    COPIES.hit(Bucket::Copies(user.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_of_several_tasks_are_counted_per_account() {
        for _ in 0..10 {
            assert_eq!(copies("copies-a"), None);
        }
        assert!(copies("copies-a").is_some());
        assert_eq!(copies("copies-b"), None);
    }
}
