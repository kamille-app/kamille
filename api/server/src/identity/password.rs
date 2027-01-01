use super::{CheckError, Identity};
use rand::{RngCore, rngs::OsRng};
use scrypt::{Params, scrypt};
use std::{sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::sync::{Semaphore, SemaphorePermit};
use unicode_normalization::UnicodeNormalization;

const LONGEST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_LINE: usize = 32;

/// Each legacy scrypt evaluation uses 32 MiB, so the process runs two at a
/// time. Anyone may use the open slot. The kept one is only for known callers.
pub(super) struct HashSlots {
    open: Semaphore,
    kept: Semaphore,
    strangers: Semaphore,
    known: Semaphore,
    #[cfg(test)]
    hashes: std::sync::atomic::AtomicUsize,
    /// With this, the wait ends when a test says so and not with the clock.
    #[cfg(test)]
    by_hand: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    wait_is_over: tokio::sync::Notify,
}

pub(super) static HASH_SLOTS: HashSlots = HashSlots::new();

#[derive(Clone, Copy)]
pub(super) enum Caller {
    /// A sign-in from a network that this address never signed in from.
    Stranger,
    /// A sign-in from a network known for the address, up to a number of them,
    /// or a request that already showed a session, a reset link or a confirmed
    /// inbox.
    Known,
}

/// The right to hash passwords, one after the other. Take it before counting
/// a try, so a request that found no slot has not used one up, and never
/// while holding a database connection.
pub(super) struct HashSlot {
    permit: Arc<SemaphorePermit<'static>>,
    #[cfg(test)]
    slots: &'static HashSlots,
}

impl HashSlots {
    const fn new() -> Self {
        Self {
            open: Semaphore::const_new(1),
            kept: Semaphore::const_new(1),
            strangers: Semaphore::const_new(LONGEST_LINE),
            known: Semaphore::const_new(LONGEST_LINE),
            #[cfg(test)]
            hashes: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            by_hand: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            wait_is_over: tokio::sync::Notify::const_new(),
        }
    }

    async fn longest_wait(&self) {
        #[cfg(test)]
        if self.by_hand.load(std::sync::atomic::Ordering::SeqCst) {
            return self.wait_is_over.notified().await;
        }
        tokio::time::sleep(LONGEST_WAIT).await;
    }

    async fn take(&'static self, caller: Caller) -> Result<HashSlot, CheckError> {
        let line = match caller {
            Caller::Stranger => &self.strangers,
            Caller::Known => &self.known,
        };
        let _place = line.try_acquire().map_err(|_| CheckError::Busy)?;
        let slot = async {
            match caller {
                Caller::Stranger => self.open.acquire().await,
                // Prefer the kept slot and leave the open one to strangers.
                Caller::Known => tokio::select! {
                    biased;
                    permit = self.kept.acquire() => permit,
                    permit = self.open.acquire() => permit,
                },
            }
        };
        let permit = tokio::select! {
            biased;
            permit = slot => permit.map_err(|_| CheckError::Unavailable)?,
            () = self.longest_wait() => return Err(CheckError::Busy),
        };
        Ok(HashSlot {
            permit: Arc::new(permit),
            #[cfg(test)]
            slots: self,
        })
    }
}

impl Identity {
    pub(super) async fn hash_slot(&self, caller: Caller) -> Result<HashSlot, CheckError> {
        self.hash_slots.take(caller).await
    }

    pub async fn check_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<Option<String>, CheckError> {
        let mut slot = self.hash_slot(Caller::Stranger).await?;
        let found = self.credential(&mut slot, email, password).await?;
        Ok(found.map(|(id, _)| id))
    }

    pub(super) async fn credential(
        &self,
        slot: &mut HashSlot,
        email: &str,
        password: &str,
    ) -> Result<Option<(String, String)>, CheckError> {
        let mut rows = sqlx::query_as::<_, (String, String)>(
            "SELECT user_id,password FROM kamille_auth.passwords WHERE email=$1 LIMIT 2",
        )
        .bind(email.to_lowercase())
        .fetch_all(&self.pool)
        .await?;
        let candidate = if rows.len() == 1 { rows.pop() } else { None };
        let matches = slot
            .verify(password, candidate.as_ref().map_or("", |x| x.1.as_str()))
            .await?;
        Ok(candidate.filter(|_| matches))
    }
}

impl HashSlot {
    async fn derive(&mut self, password: &str, salt: String) -> Result<[u8; 64], CheckError> {
        // Keep the slot inside the blocking task too, so cancellation of its
        // caller cannot free it prematurely.
        let permit = self.permit.clone();
        #[cfg(test)]
        self.slots
            .hashes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut actual = [0; 64];
            let params = Params::new(14, 16, 1, 64).map_err(|_| CheckError::Unavailable)?;
            let normalized: String = password.nfkc().collect();
            scrypt(normalized.as_bytes(), salt.as_bytes(), &params, &mut actual)
                .map_err(|_| CheckError::Unavailable)?;
            Ok(actual)
        })
        .await
        .map_err(|_| CheckError::Unavailable)?
    }

    pub(super) async fn verify(&mut self, password: &str, hash: &str) -> Result<bool, CheckError> {
        // Even an unknown or social-only user pays the same KDF cost.
        let parsed = parse(hash);
        let (salt, expected) = parsed.unwrap_or(("00000000000000000000000000000000", [0; 64]));
        let actual = self.derive(password, salt.to_owned()).await?;
        Ok(bool::from(actual.ct_eq(&expected)) && parsed.is_some())
    }

    // Keep existing credentials usable during rollback.
    pub(super) async fn hash(&mut self, password: &str) -> Result<String, CheckError> {
        let mut salt = [0; 16];
        OsRng.fill_bytes(&mut salt);
        let salt = hex::encode(salt);
        let key = self.derive(password, salt.clone()).await?;
        Ok(format!("{salt}:{}", hex::encode(key)))
    }
}

fn parse(hash: &str) -> Option<(&str, [u8; 64])> {
    let (salt, key) = hash.split_once(':')?;
    if salt.len() != 32
        || key.len() != 128
        || !salt
            .bytes()
            .chain(key.bytes())
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let mut expected = [0; 64];
    hex::decode_to_slice(key, &mut expected).ok()?;
    Some((salt, expected))
}

/// For tests of anything but the wait itself, so that a slow machine changes nothing.
#[cfg(test)]
impl HashSlots {
    pub(super) fn by_hand() -> &'static Self {
        let slots = Self::new();
        slots
            .by_hand
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Box::leak(Box::new(slots))
    }
    /// Refuses everyone who is in line now.
    fn end_wait(&self) {
        self.wait_is_over.notify_waiters();
    }
    fn strangers_in_line(&self) -> usize {
        LONGEST_LINE - self.strangers.available_permits()
    }
}

/// The result of a test step that does not depend on time. The limit is far longer
/// than a slow machine needs, and only ends a test that would never end.
#[cfg(test)]
pub(super) async fn unhurried<T>(step: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(120), step)
        .await
        .expect("this waits for something that never happens")
}

#[cfg(test)]
mod integration;

#[cfg(test)]
mod tests {
    use super::*;

    fn slots() -> &'static HashSlots {
        Box::leak(Box::new(HashSlots::new()))
    }

    #[tokio::test]
    async fn known_callers_keep_a_slot_and_a_line_of_their_own() {
        let slots = slots();
        let open = slots.take(Caller::Stranger).await.unwrap();
        let line: Vec<_> = (0..LONGEST_LINE)
            .map(|_| tokio::spawn(slots.take(Caller::Stranger)))
            .collect();
        while slots.strangers.available_permits() > 0 {
            tokio::task::yield_now().await;
        }
        // A full line refuses at once. It does not delay a known caller.
        let start = std::time::Instant::now();
        assert!(matches!(
            slots.take(Caller::Stranger).await,
            Err(CheckError::Busy)
        ));
        let kept = slots.take(Caller::Known).await.unwrap();
        assert!(start.elapsed() < LONGEST_WAIT);
        // Nobody else gets in, and everyone in line has an answer in time.
        for waiting in line {
            assert!(matches!(waiting.await.unwrap(), Err(CheckError::Busy)));
        }
        assert_eq!(slots.strangers.available_permits(), LONGEST_LINE);
        // A second known caller may have the open slot. A stranger may not
        // have the kept one.
        drop(open);
        let both = slots.take(Caller::Known).await.unwrap();
        drop(kept);
        assert!(matches!(
            slots.take(Caller::Stranger).await,
            Err(CheckError::Busy)
        ));
        drop(both);
        assert!(slots.take(Caller::Stranger).await.is_ok());
    }

    #[tokio::test]
    async fn a_slot_is_free_only_after_its_hash_ended() {
        let slots = slots();
        let mut slot = slots.take(Caller::Stranger).await.unwrap();
        // Start the hash, then leave like a client that disconnects.
        let hash = tokio::time::timeout(Duration::ZERO, slot.hash("synthetic"));
        assert!(hash.await.is_err());
        drop(slot);
        assert_eq!(slots.open.available_permits(), 0);
        assert!(slots.take(Caller::Stranger).await.is_ok());
    }

    #[test]
    fn malformed_or_unrecognized_formats_are_never_credentials() {
        let salt = "a".repeat(32);
        let key = "b".repeat(128);
        assert!(parse(&format!("{salt}:{key}")).is_some());
        for malformed in [
            "",
            ":",
            "argon2",
            &format!("{salt}:{key}:extra"),
            &format!("{salt}:0"),
            &format!(":{key}"),
            &format!("{salt}:{}", "x".repeat(128)),
        ] {
            assert!(parse(malformed).is_none());
        }
    }
}
