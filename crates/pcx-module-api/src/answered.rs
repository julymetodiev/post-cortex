// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a module reads of the host as it starts: the host starts its modules together, so
//! memory may not serve yet, and a read that fails then is tried again until it answers.

use std::future::Future;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::ModuleError;

/// `read` tried until it answers, `again` apart, while `stop` is not cancelled; each failure
/// said at debug as what `waiting` waits for. None once `stop` is cancelled.
pub async fn when_answered<T, F, Fut>(
    stop: &CancellationToken,
    again: Duration,
    waiting: &str,
    mut read: F,
) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ModuleError>>,
{
    loop {
        tokio::select! {
            () = stop.cancelled() => return None,
            answer = read() => match answer {
                Ok(value) => return Some(value),
                Err(e) => tracing::debug!("{waiting} waits for the host: {e}"),
            },
        }
        tokio::select! {
            () = stop.cancelled() => return None,
            () = tokio::time::sleep(again) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::ModuleErrorKind;

    #[tokio::test]
    async fn a_read_is_tried_again_until_it_answers_and_not_after_a_stop() {
        let tries = AtomicU32::new(0);
        let stop = CancellationToken::new();
        let answered = when_answered(&stop, Duration::from_millis(1), "a test", || async {
            match tries.fetch_add(1, Ordering::SeqCst) {
                0 | 1 => Err(ModuleError::new(ModuleErrorKind::Unavailable, "not yet")),
                n => Ok(n),
            }
        })
        .await;
        assert_eq!(answered, Some(2), "the third try answers");
        stop.cancel();
        let never = when_answered(&stop, Duration::from_millis(1), "a test", || async {
            Err::<(), _>(ModuleError::new(ModuleErrorKind::Unavailable, "never"))
        })
        .await;
        assert_eq!(never, None);
    }
}
