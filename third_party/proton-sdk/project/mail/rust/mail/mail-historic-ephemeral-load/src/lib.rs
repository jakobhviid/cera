//! Ephemeral historic load: per-batch body fetch + Foundation Search index for the historic
//! mailbox walker (defined in [`mail_common::historic_mailbox_walker`]).
//!
//! This crate is the content-search-specific *observer* on top of the walker: the walker owns
//! the multi-batch outer loop and within-batch metadata pagination, while this crate processes
//! each batch (body fetch + decrypt + index + checkpoint + cumulative progress) via
//! [`ContentSearchHistoricObserver`] and orchestrates the per-session lifecycle (durable status,
//! in-process one-run-at-a-time slot, cancel-and-wait) via
//! [`ContentSearchIndexingOrchestrator`].
//!
//! Persists message metadata for successfully indexed messages only (no bodies, index intents,
//! or prefetch queue), atomically with Foundation Search blobs, the All Mail checkpoint and the
//! cumulative progress, per sub-chunk ([`EPHEMERAL_BODY_SUBCHUNK_SIZE`]). Offline JSONL / remote fixture body substitution is intentionally not supported
//! here.

/// Messages per historic-load walker batch (one All Mail metadata page): sixty, as Proton's web app's content search
/// reads its metadata pages (three of its body batches of twenty), so the fill asks for a page of headers per sixty
/// messages, not per twenty (Cera's patch 0020).
pub const EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE: usize = 60;

/// Body fetch / decrypt / index persist unit within one walker batch: the twenty bodies of one
/// `POST mail/v4/messages/batch`.
///
/// Each sub-chunk is its own ACID unit: its index blobs, its messages' metadata, the All Mail checkpoint (the oldest
/// message indexed so far) and its progress are persisted in one transaction, and its messages are remembered for the
/// run ([`ephemeral::Done`]). A retryable body-fetch failure after an earlier sub-chunk has persisted therefore
/// fetches nothing again: the walker's retry of the batch skips what this run has done, and a later run resumes from
/// the checkpoint, after the last sub-chunk persisted. (The SDK kept one checkpoint per batch and so required the
/// batch to be one sub-chunk.)
pub const EPHEMERAL_BODY_SUBCHUNK_SIZE: usize = 20;

// A batch is whole sub-chunks, so no body batch is cut short but the mailbox's last.
const _BATCH_IS_WHOLE_SUBCHUNKS: () =
    assert!(EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE.is_multiple_of(EPHEMERAL_BODY_SUBCHUNK_SIZE));
const _SUBCHUNK_IS_NONZERO: () = assert!(EPHEMERAL_BODY_SUBCHUNK_SIZE > 0);

#[cfg(test)]
mod tests {
    use super::{EPHEMERAL_BODY_SUBCHUNK_SIZE, EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE};

    #[test]
    fn a_batch_is_three_body_batches_as_the_web_app_reads_them() {
        assert_eq!(EPHEMERAL_BODY_SUBCHUNK_SIZE, mail_api::MAX_MESSAGES_BATCH);
        assert_eq!(
            EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE,
            3 * EPHEMERAL_BODY_SUBCHUNK_SIZE,
            "a metadata page is the web app's sixty, three batches of bodies; each sub-chunk is its own checkpoint"
        );
    }
}

mod checkpoint;
mod continuation;
pub mod ephemeral_timing;
mod error;

mod ephemeral;
mod historic_indexing_service;
mod observer;
mod orchestrator;

#[cfg(test)]
mod integration_tests;

pub use checkpoint::{EphemeralPageCheckpointWrite, IndexingBatchProgressWrite};
pub use continuation::{HistoricFetchContinuation, resolve_effective_continuation};
pub use ephemeral::{Done, EphemeralHistoricLoadResult, ephemeral_index_batch, ephemeral_index_batch_skipping};
pub use ephemeral_timing::{EphemeralTimingCollector, EphemeralTimingStats};
pub use error::EphemeralHistoricLoadError;
pub use historic_indexing_service::historic_indexing_provider;
pub use mail_search::ContentSearchStartOutcome;
pub use observer::ContentSearchHistoricObserver;
pub use orchestrator::{
    ContentSearchIndexingOrchestrator, ContentSearchIndexingOrchestratorConfig,
    DEFAULT_CANCEL_WAIT_BEFORE_CLEAR, DEFAULT_MAX_RETRY_ATTEMPTS,
    DEFAULT_RETRY_COOL_DOWN, IndexingRunOutcome, StartDecision, persist_run_outcome,
};
