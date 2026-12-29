//! What a wait waits on, in memory: a bell per member for their requests,
//! a bell per member for their responses, and a place per call that waits
//! for its own reply.
//!
//! The rules:
//!
//! 1. **A bell rings** whenever what it is for may have changed: a request
//!    made of its member, a response come to them. A wait looks, and looks
//!    again at each ring, until it finds what it waits for or its time is
//!    up, and looks once more then.
//! 2. **A call waiting for its reply** is registered by its request's index.
//!    A reply first goes there: taken, it is the call's, and is never
//!    listed. A call whose time is up takes its place back first, and then
//!    takes a reply handed over at that same moment, so a reply is never
//!    lost between the two.
//! 3. **Who is waiting is known**: every member with a call to the Guild
//!    that waits for something, for as long as it does. A call held until a
//!    member is told ([`told`](Signals::told)) is let go where that member
//!    is itself waiting. A message may reach an agent only when what it is
//!    doing ends, so agents that wait for each other would wait for good:
//!    of any circle of them, at least one is let go, and goes on.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use tokio::sync::{Mutex, oneshot, watch};

use crate::failure::Failure;
use crate::store::Reply;

/// Every bell, and every call waiting for its reply.
#[derive(Default)]
pub struct Signals {
    pub requests: Bells,
    pub responses: Bells,
    direct: Mutex<HashMap<i64, oneshot::Sender<Reply>>>,
    waiting: Waiting,
}

/// Every member that is waiting, by key, and in how many calls: rule 3.
struct Waiting(watch::Sender<HashMap<String, usize>>);

impl Default for Waiting {
    fn default() -> Waiting {
        Waiting(watch::channel(HashMap::new()).0)
    }
}

/// That a member is waiting, until this is dropped: rule 3.
pub struct Waits<'a> {
    waiting: &'a Waiting,
    key: String,
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        self.waiting.0.send_modify(|waiting| {
            if let Some(calls) = waiting.get_mut(&self.key) {
                *calls -= 1;
                if *calls == 0 {
                    waiting.remove(&self.key);
                }
            }
        });
    }
}

/// One bell per member, by their key: rule 1.
#[derive(Default)]
pub struct Bells {
    bells: Mutex<HashMap<String, watch::Sender<u64>>>,
}

impl Bells {
    /// The bell of `key`, to wait on.
    pub async fn subscribe(&self, key: &str) -> watch::Receiver<u64> {
        self.bells.lock().await.entry(key.to_string()).or_insert_with(|| watch::channel(0).0).subscribe()
    }

    /// Ring the bell of `key`.
    pub async fn ring(&self, key: &str) {
        if let Some(bell) = self.bells.lock().await.get(key) {
            bell.send_modify(|rung| *rung = rung.wrapping_add(1));
        }
    }

    /// Look with `look` until it finds something, or `timeout` is up:
    /// rule 1. The bell is subscribed to before the first look, so a ring
    /// between a look and the wait is not missed.
    pub async fn wait<T, F, Looked>(&self, key: &str, timeout: Duration, mut look: F) -> Result<Option<T>, Failure>
    where
        F: FnMut() -> Looked,
        Looked: Future<Output = Result<Option<T>, Failure>>,
    {
        let mut bell = self.subscribe(key).await;
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Some(found) = look().await? {
                return Ok(Some(found));
            }
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => return look().await,
                rung = bell.changed() => {
                    if rung.is_err() {
                        return look().await;
                    }
                }
            }
        }
    }
}

impl Signals {
    /// The member `key` waits, until what this answers is dropped: rule 3.
    pub fn waits(&self, key: String) -> Waits<'_> {
        self.waiting.0.send_modify(|waiting| *waiting.entry(key.clone()).or_default() += 1);
        Waits { waiting: &self.waiting, key }
    }

    /// Hold a call until the member `key` was told, and what came of
    /// `telling` it; or nothing, where that member is itself waiting, or
    /// comes to be: rule 3.
    pub async fn told<T>(&self, key: &str, telling: impl Future<Output = T>) -> Option<T> {
        let mut waiting = self.waiting.0.subscribe();
        tokio::select! {
            biased;
            told = telling => Some(told),
            _ = waiting.wait_for(|waiting| waiting.contains_key(key)) => None,
        }
    }

    /// A call waits for the reply to request `index`: rule 2.
    pub async fn await_reply(&self, index: i64) -> oneshot::Receiver<Reply> {
        let (sender, receiver) = oneshot::channel();
        self.direct.lock().await.insert(index, sender);
        receiver
    }

    /// A reply to request `index`, given to the call waiting for it, if one
    /// does: whether it was taken (rule 2).
    pub async fn give_reply(&self, index: i64, reply: Reply) -> bool {
        let Some(waiting) = self.direct.lock().await.remove(&index) else {
            return false;
        };
        waiting.send(reply).is_ok()
    }

    /// The call waiting for request `index` stops waiting: rule 2.
    pub async fn stop_waiting(&self, index: i64) {
        self.direct.lock().await.remove(&index);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use serde_json::json;

    use super::*;

    fn reply() -> Reply {
        Reply { content: vec![json!({ "type": "text", "text": "done" })], is_error: false }
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_finds_what_arrives_and_gives_up_at_its_time() {
        let bells = Arc::new(Bells::default());
        let found = Arc::new(AtomicU32::new(0));
        let waiting = tokio::spawn({
            let (bells, found) = (bells.clone(), found.clone());
            async move { bells.wait("ann", Duration::from_secs(60), || { let found = found.clone(); async move { Ok(Some(found.load(Ordering::Relaxed)).filter(|n| *n > 0)) } }).await }
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
        found.store(7, Ordering::Relaxed);
        bells.ring("ann").await;
        assert_eq!(waiting.await.expect("joined").expect("looked"), Some(7));
        let nothing: Option<u32> = bells.wait("bob", Duration::from_secs(10), || async { Ok(None) }).await.expect("looked");
        assert_eq!(nothing, None);
    }

    #[tokio::test]
    async fn a_reply_goes_to_the_call_that_waits_and_only_once() {
        let signals = Signals::default();
        let receiver = signals.await_reply(4).await;
        assert!(signals.give_reply(4, reply()).await, "the waiting call takes it");
        assert_eq!(receiver.await.expect("given"), reply());
        assert!(!signals.give_reply(4, reply()).await, "no one waits any more");
    }

    #[tokio::test(start_paused = true)]
    async fn of_members_that_wait_for_each_other_one_is_let_go_and_others_are_held() {
        let signals = Arc::new(Signals::default());
        // A call of `caller`'s, held for `owner`, whom nobody ever gets to tell.
        let hold = |caller: &'static str, owner: &'static str| {
            let signals = signals.clone();
            tokio::spawn(async move {
                let _waits = signals.waits(caller.to_string());
                signals.told(owner, std::future::pending::<()>()).await
            })
        };
        let hour = Duration::from_secs(3600);
        // Held for as long as it takes.
        let mut ann = hold("ann", "bob");
        assert!(tokio::time::timeout(hour, &mut ann).await.is_err());
        // In a circle of two, of three, and of one alone, one is let go, and
        // what it was doing can end.
        for circle in [vec![ann, hold("bob", "ann")], vec![hold("ann", "bob"), hold("bob", "cy"), hold("cy", "ann")], vec![hold("dee", "dee")]] {
            let (first, _, others) = futures_util::future::select_all(circle).await;
            assert_eq!(first.expect("let go"), None);
            for other in others {
                other.abort();
                let _ = other.await;
            }
        }
        // One that waits for something else lets go of those held for it, too.
        let mut ann = hold("ann", "bob");
        assert!(tokio::time::timeout(hour, &mut ann).await.is_err());
        let waits = signals.waits("bob".to_string());
        assert_eq!(ann.await.expect("let go"), None);
        drop(waits);
        // Nobody is left waiting, a call dropped half way included.
        let dropped = hold("ann", "bob");
        tokio::task::yield_now().await;
        dropped.abort();
        let _ = dropped.await;
        assert!(signals.waiting.0.borrow().is_empty());
        // What came of telling is answered where it is known.
        assert_eq!(signals.told("bob", async { 7 }).await, Some(7));
    }

    #[tokio::test]
    async fn a_call_that_stopped_waiting_takes_nothing() {
        let signals = Signals::default();
        let receiver = signals.await_reply(5).await;
        signals.stop_waiting(5).await;
        assert!(!signals.give_reply(5, reply()).await, "the reply is the caller's to open later");
        drop(receiver);
    }
}
