// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! One request at a time per alert group (docs/modules/webhooks.md,
//! board): a group's incident is added once, while the requests of other
//! groups, a heartbeat and a refused request do not wait for it. A group's
//! lock lives while a request holds it or waits for it.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::{Mutex as Lock, OwnedMutexGuard};

/// The locks of the groups being handled, by the group's key prefix.
#[derive(Default)]
pub struct Groups {
    held: Mutex<HashMap<String, Arc<Lock<()>>>>,
}

impl Groups {
    /// Group `key`, held until the answer is dropped: waits while another
    /// request holds it.
    pub async fn hold(&self, key: &str) -> Held<'_> {
        let lock = Arc::clone(self.held.lock().entry(key.to_string()).or_default());
        let guard = lock.lock_owned().await;
        Held {
            groups: self,
            key: key.to_string(),
            guard: Some(guard),
        }
    }
}

/// A group held: released when dropped, and forgotten when no request
/// waits for it.
pub struct Held<'a> {
    groups: &'a Groups,
    key: String,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // Released first: its guard holds a count of the lock.
        self.guard.take();
        let mut held = self.groups.held.lock();
        // Only the map's count left: no request holds or waits for it.
        if held
            .get(&self.key)
            .is_some_and(|lock| Arc::strong_count(lock) == 1)
        {
            held.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn a_group_waits_for_itself_not_for_another_and_is_forgotten_when_free() {
        let groups = Arc::new(Groups::default());
        let first = groups.hold("a").await;
        let other = tokio::time::timeout(Duration::from_millis(50), groups.hold("b")).await;
        assert!(other.is_ok(), "another group does not wait");
        drop(other);
        let waiting = {
            let groups = Arc::clone(&groups);
            tokio::spawn(async move {
                let _held = groups.hold("a").await;
            })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiting.is_finished(), "the same group waits");
        drop(first);
        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap();
        assert!(groups.held.lock().is_empty(), "a free group is forgotten");
    }
}
