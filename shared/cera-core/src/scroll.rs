//! Reading the first rows of one of the SDK's scrollers in a run that ends (ARCHITECTURE.md, "Using the SDK").
//!
//! A scroller answers a page from the cache at once and fetches the next from Proton in the background; that page
//! arrives later as a refresh. Proton's apps keep their lists open, so they never wait; a short run must, or it stops
//! with what the cache had and dropping the scroller cancels the fetch.

use std::time::Duration;

use mail_common::{MailScroller, MailScrollerHandle, MailScrollerItem, ScrollerListUpdate, ScrollerUpdate};

use crate::mail::{MailError, sdk};

/// The first `count` rows, or all the label has if fewer, within `wait`. Asks for more pages only while the scroller
/// says Proton has more, so it makes no request the person scrolling would not.
pub(crate) async fn first_rows<T: MailScrollerItem>(
    scroller: &MailScroller<T>,
    handle: &MailScrollerHandle<T>,
    count: usize,
    wait: Duration,
) -> Result<Vec<T>, MailError> {
    tokio::time::timeout(wait, async {
        let mut rows: Vec<T> = Vec::new();
        scroller.fetch_more(None).map_err(sdk)?;
        loop {
            match handle.updates.recv_async().await.map_err(sdk)? {
                ScrollerUpdate::List(update) => apply(&mut rows, update),
                ScrollerUpdate::Error { error, .. } => return Err(sdk(error)),
                _ => continue,
            }
            let total = usize::try_from(scroller.total().await.map_err(sdk)?).unwrap_or(usize::MAX);
            if rows.len() >= count.min(total) {
                rows.truncate(count);
                return Ok(rows);
            }
            if scroller.has_more().await.map_err(sdk)? {
                scroller.fetch_more(None).map_err(sdk)?;
            }
        }
    })
    .await
    .map_err(|_| MailError::Timeout(wait))?
}

/// Applies one of the scroller's list changes to the rows held.
pub(crate) fn apply<T>(rows: &mut Vec<T>, update: ScrollerListUpdate<T>) {
    match update {
        ScrollerListUpdate::None { .. } => {}
        ScrollerListUpdate::Append { items, .. } => rows.extend(items),
        ScrollerListUpdate::ReplaceFrom { idx, items, .. } => {
            rows.truncate(idx);
            rows.extend(items);
        }
        ScrollerListUpdate::ReplaceBefore { idx, items, .. } => {
            rows.splice(..idx.min(rows.len()), items);
        }
        ScrollerListUpdate::ReplaceRange { from, to, items, .. } => {
            let len = rows.len();
            rows.splice(from.min(len)..to.min(len), items);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn src() -> mail_common::ScrollerSource {
        mail_common::ScrollerSource::Database
    }

    #[test]
    fn list_changes_apply_in_place() {
        let id = Uuid::nil();
        let mut rows = vec![1, 2, 3];
        apply(&mut rows, ScrollerListUpdate::Append { src: src(), scroller_id: id, items: vec![4] });
        assert_eq!(rows, [1, 2, 3, 4]);
        apply(&mut rows, ScrollerListUpdate::ReplaceFrom { src: src(), scroller_id: id, idx: 2, items: vec![9] });
        assert_eq!(rows, [1, 2, 9]);
        apply(&mut rows, ScrollerListUpdate::ReplaceBefore { src: src(), scroller_id: id, idx: 1, items: vec![7, 8] });
        assert_eq!(rows, [7, 8, 2, 9]);
        apply(&mut rows, ScrollerListUpdate::ReplaceRange { src: src(), scroller_id: id, from: 1, to: 3, items: vec![5] });
        assert_eq!(rows, [7, 5, 9]);
    }
}
