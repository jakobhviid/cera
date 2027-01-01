use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use crate::EPHEMERAL_BODY_SUBCHUNK_SIZE;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use mail_action_queue::action::ActionGroup;
use mail_action_queue::queue::{Queue, QueuedError};
use mail_action_queue::rebase::RebaseChangeSet;
use mail_api::services::proton::ProtonMail;
use mail_api::services::proton::common::MessageId;
use mail_api::services::proton::prelude::MessageMetadata as ApiMessageMetadata;
use mail_api::services::proton::responses::BatchMessage;
use mail_common::historic_mailbox_walker::HistoricPace;
use mail_common::datatypes::EncryptedMessageBody;
use mail_common::datatypes::dependencies::DependencyFetcher;
use mail_common::models::{Message, MessageBodyMetadata};
use mail_common::{AppError, MailContextError, MailUserContext};
use mail_core_api::services::proton::LabelId;
use mail_core_api::session::Session;
use mail_crypto_inbox::message::{DecryptableMessage as _, DecryptedBody};
use mail_crypto_inbox::proton_crypto;
use mail_crypto_inbox::proton_crypto::crypto::{ArmorerSync as _, PGPProviderSync};
use mail_crypto_inbox::proton_crypto_account::keys::AddressKeySelector;
use mail_html_transformer::html_to_text_fast;
use mail_search::{MessageMetadata, PreparedIndexCommit, save_blobs_in_write_tx};
use mail_stash::UserDb;
use mail_stash::stash::Stash;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::checkpoint::{EphemeralPageCheckpointWrite, IndexingBatchProgressWrite};
use crate::ephemeral_timing::{EphemeralTimingCollector, EphemeralTimingStats};
use crate::error::EphemeralHistoricLoadError;

#[derive(Debug, Clone)]
pub struct EphemeralHistoricLoadResult {
    pub messages_fetched: usize,
    pub messages_metadata_saved: usize,
    pub messages_indexed: usize,
    pub messages_skipped_missing_body: usize,
    /// All Mail `total` from the first metadata response in this batch (`None`
    /// if the batch made no metadata call or the API returned zero).
    pub mailbox_messages_total: Option<u64>,
    pub oldest_message_time: Option<u64>,
    pub oldest_message_remote_id: Option<String>,
    pub timing: EphemeralTimingStats,
}

/// The messages a run of the fill has done (indexed, or skipped for a body it could not read), each in a sub-chunk
/// already persisted: the walker's retry of a batch after a failure skips them, so no body is fetched twice in a run
/// (Cera's patch 0020).
#[derive(Debug, Default)]
pub struct Done(std::sync::Mutex<HashSet<MessageId>>);

impl Done {
    fn contains(&self, id: &MessageId) -> bool {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(id)
    }

    fn add(&self, messages: &[ApiMessageMetadata]) {
        let mut done = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        done.extend(messages.iter().map(|message| message.id.clone()));
    }
}

/// Ephemeral historic load (single batch): bodies → Foundation Search.
///
/// Processes the pre-fetched batch of metadata produced by the
/// [`mail_common::historic_mailbox_walker::HistoricMailboxWalker`]. Bodies are
/// fetched/decrypted/indexed in sub-chunks of [`EPHEMERAL_BODY_SUBCHUNK_SIZE`],
/// each persisted in one transaction with the All Mail checkpoint (the oldest
/// message indexed so far) and its cumulative progress, so a retryable
/// network failure mid-batch retains already-indexed messages and a later run
/// resumes after them. Message metadata is saved for indexed messages only (no
/// bodies, index intents, or prefetch queue). When nothing was indexed in a
/// sub-chunk, the checkpoint row is left unchanged.
///
/// Each sub-chunk's bodies come in one request (`POST mail/v4/messages/batch`, as Proton's web app fetches them for
/// its content search), sent after `pace` allows it (Cera's patch 0020): the SDK fetched each body by itself, eight at
/// a time with no pace. A message the answer leaves out is skipped as one whose body is missing.
///
/// `cancel` is observed at cooperative yield points: around each sub-chunk
/// body fetch and between per-message decrypt iterations. A signal while a
/// sub-chunk is in flight aborts cleanly with
/// [`EphemeralHistoricLoadError::Cancelled`] *before* any SQLite write happens
/// for that sub-chunk; sub-chunks that already persisted keep their index
/// blobs and leave the checkpoint unchanged until the batch completes.
pub async fn ephemeral_index_batch(
    user_ctx: &Arc<MailUserContext>,
    pace: Option<&HistoricPace>,
    messages: Vec<ApiMessageMetadata>,
    mailbox_messages_total: Option<u64>,
    cancel: CancellationToken,
) -> Result<EphemeralHistoricLoadResult, EphemeralHistoricLoadError> {
    ephemeral_index_batch_skipping(user_ctx, pace, messages, mailbox_messages_total, cancel, &Done::default()).await
}

/// As [`ephemeral_index_batch`], skipping the messages `done` holds (the run's earlier sub-chunks) and adding each
/// sub-chunk's messages to it once persisted.
pub async fn ephemeral_index_batch_skipping(
    user_ctx: &Arc<MailUserContext>,
    pace: Option<&HistoricPace>,
    messages: Vec<ApiMessageMetadata>,
    mailbox_messages_total: Option<u64>,
    cancel: CancellationToken,
    done: &Done,
) -> Result<EphemeralHistoricLoadResult, EphemeralHistoricLoadError> {
    let mut timing = EphemeralTimingCollector::default();
    let search_service = user_ctx
        .search_service()
        .ok_or(EphemeralHistoricLoadError::Other(anyhow::anyhow!(
            "Service not available"
        )))?;
    let session = user_ctx.session();

    let total_fetched = messages.len();
    // A batch the walker retries after a failure: what this run has persisted already is not fetched again.
    let messages: Vec<ApiMessageMetadata> = messages.into_iter().filter(|message| !done.contains(&message.id)).collect();
    info!(
        "Ephemeral historic batch: fetched={} fetch/decrypt bodies + Foundation Search",
        total_fetched
    );

    let mut total_metadata_saved = 0usize;
    let mut total_indexed = 0usize;
    let mut total_skipped_missing_body = 0usize;
    let mut batch_oldest_indexed: Option<(u64, MessageId)> = None;

    let batch_start = Instant::now();

    {
        let mut metadata_save_elapsed = std::time::Duration::ZERO;
        let mut index_elapsed = std::time::Duration::ZERO;

        for subchunk in messages.chunks(EPHEMERAL_BODY_SUBCHUNK_SIZE) {
            if cancel.is_cancelled() {
                return Err(EphemeralHistoricLoadError::Cancelled);
            }
            let skipped_before = total_skipped_missing_body;

            // A body the store already holds (the prefetch of new mail, a message opened) is indexed from the store by
            // the search worker, queued with this sub-chunk's progress, and not fetched again (Cera's patch 0037).
            let stored = stored_bodies(user_ctx.user_stash(), subchunk).await?;
            for meta_msg in subchunk.iter().filter(|m| stored.contains_key(m.id.as_str())) {
                advance_oldest(&mut batch_oldest_indexed, meta_msg.time, meta_msg.id.clone());
            }
            let stored_ids: Vec<u64> = stored.values().copied().collect();
            let to_fetch: Vec<ApiMessageMetadata> =
                subchunk.iter().filter(|m| !stored.contains_key(m.id.as_str())).cloned().collect();
            if to_fetch.is_empty() {
                let progress =
                    IndexingBatchProgressWrite::from_batch_totals(subchunk.len(), stored_ids.len(), 0, mailbox_messages_total);
                persist_batch_progress_only(
                    user_ctx.user_stash(),
                    search_service,
                    &stored_ids,
                    EphemeralPageCheckpointWrite::from_indexed_page(batch_oldest_indexed.clone()),
                    progress,
                )
                .await?;
                done.add(subchunk);
                total_indexed += stored_ids.len();
                continue;
            }

            sync_missing_addresses_for_messages(user_ctx, session, &to_fetch).await?;

            let message_ids: Vec<_> = to_fetch.iter().map(|m| m.id.clone()).collect();
            if !HistoricPace::allows(pace, &cancel).await {
                return Err(EphemeralHistoricLoadError::Cancelled);
            }
            let batch = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(EphemeralHistoricLoadError::Cancelled),
                result = ProtonMail::get_messages_batch(session, message_ids) => result,
            };
            let mut fetched_bodies: HashMap<String, BatchMessage> = match batch {
                Ok(response) => response
                    .messages
                    .into_iter()
                    .map(|message| (message.id.to_string(), message))
                    .collect(),
                Err(e) => {
                    tracing::warn!("ephemeral historic load: the bodies' batch failed ({e})");
                    return Err(EphemeralHistoricLoadError::from_api(e));
                }
            };

            let pgp = proton_crypto::new_pgp_provider();
            let mut subchunk_docs: Vec<(MessageId, String, MessageMetadata)> =
                Vec::with_capacity(subchunk.len());

            for meta_msg in &to_fetch {
                if cancel.is_cancelled() {
                    return Err(EphemeralHistoricLoadError::Cancelled);
                }
                let Some(batch_msg) = fetched_bodies.remove(meta_msg.id.as_str()) else {
                    tracing::warn!("Body not returned by the batch for {}", meta_msg.id);
                    total_skipped_missing_body += 1;
                    continue;
                };

                let remote_id = meta_msg.id.clone();
                let address_id = meta_msg.address_id.clone();

                let encrypted_body = match armored_body(&pgp, &batch_msg.body) {
                    Ok(body) => body,
                    Err(e) => {
                        tracing::warn!("Unreadable body in the batch for {}: {e}", remote_id);
                        total_skipped_missing_body += 1;
                        continue;
                    }
                };
                let encrypted = EncryptedMessageBody {
                    encrypted_body,
                    metadata: MessageBodyMetadata {
                        remote_message_id: Some(remote_id.clone()),
                        mime_type: batch_msg.mime_type.into(),
                        ..Default::default()
                    },
                };

                let tether = user_ctx.user_stash().connection();
                let address_keys = match user_ctx
                    .crypto_key_service()
                    .load_with_tether(user_ctx.user_context(), &tether)
                    .address_keys(&pgp, &address_id)
                    .await
                    .map(AddressKeySelector::into_raw_keys)
                {
                    Ok(keys) => keys,
                    Err(e) => {
                        tracing::warn!("Key loading failed for {}: {e}", remote_id);
                        total_skipped_missing_body += 1;
                        continue;
                    }
                };
                drop(tether);

                let decrypt_start = Instant::now();
                let raw_decrypted = match encrypted.decrypt(&pgp, &address_keys) {
                    Ok(raw) => raw,
                    Err(e) => {
                        timing.record_decrypt(decrypt_start.elapsed());
                        tracing::warn!("Decrypt failed for {}: {e}", remote_id);
                        total_skipped_missing_body += 1;
                        continue;
                    }
                };

                let decrypted_body = match raw_decrypted.processed_body() {
                    Ok(body) => body,
                    Err(e) => {
                        timing.record_decrypt(decrypt_start.elapsed());
                        tracing::warn!("Body processing failed for {}: {e}", remote_id);
                        total_skipped_missing_body += 1;
                        continue;
                    }
                };
                timing.record_decrypt(decrypt_start.elapsed());

                let body_text = match &decrypted_body {
                    DecryptedBody::Plain(text) => {
                        let strip_start = Instant::now();
                        let stripped = html_to_text_fast(text);
                        timing.record_html_strip(strip_start.elapsed());
                        stripped
                    }
                    DecryptedBody::Mime(_) => {
                        let strip_start = Instant::now();
                        let stripped = html_to_text_fast(decrypted_body.body());
                        timing.record_html_strip(strip_start.elapsed());
                        stripped
                    }
                };

                push_doc(
                    &mut subchunk_docs,
                    &mut batch_oldest_indexed,
                    meta_msg,
                    remote_id,
                    body_text,
                );
            }

            let skipped_here = total_skipped_missing_body - skipped_before;
            if subchunk_docs.is_empty() {
                let progress = IndexingBatchProgressWrite::from_batch_totals(
                    subchunk.len(),
                    stored_ids.len(),
                    skipped_here,
                    mailbox_messages_total,
                );
                persist_batch_progress_only(
                    user_ctx.user_stash(),
                    search_service,
                    &stored_ids,
                    EphemeralPageCheckpointWrite::from_indexed_page(batch_oldest_indexed.clone()),
                    progress,
                )
                .await?;
                done.add(subchunk);
                total_indexed += stored_ids.len();
                continue;
            }

            let indexed_ids: HashSet<MessageId> =
                subchunk_docs.iter().map(|(id, _, _)| id.clone()).collect();
            let indexed_api_messages: Vec<ApiMessageMetadata> = to_fetch
                .iter()
                .filter(|m| indexed_ids.contains(&m.id))
                .cloned()
                .collect();

            let metadata_prep_start = Instant::now();
            let metadata_to_save = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(EphemeralHistoricLoadError::Cancelled),
                result = prepare_indexed_messages_metadata(
                    user_ctx,
                    session,
                    &indexed_api_messages,
                ) => result?,
            };
            let metadata_prep_elapsed = metadata_prep_start.elapsed();

            let refs = subchunk_docs
                .iter()
                .map(|(rid, body, meta)| (rid, body.as_str(), meta))
                .collect::<Vec<_>>();

            let index_start = Instant::now();
            let prepared = search_service
                .prepare_index_message_bodies_batch(&refs)
                .await
                .map_err(EphemeralHistoricLoadError::from_search_prepare)?;
            let prepare_elapsed = index_start.elapsed();

            let indexed_this_subchunk = refs.len() + stored_ids.len();
            let persist_start = Instant::now();
            let progress = IndexingBatchProgressWrite::from_batch_totals(
                subchunk.len(),
                indexed_this_subchunk,
                skipped_here,
                mailbox_messages_total,
            );
            let saved = persist_ephemeral_page(
                user_ctx.user_stash(),
                user_ctx.action_queue(),
                search_service,
                prepared,
                EphemeralPageCheckpointWrite::from_indexed_page(batch_oldest_indexed.clone()),
                metadata_to_save,
                &stored_ids,
                Some(progress),
            )
            .await?;
            done.add(subchunk);
            let persist_elapsed = persist_start.elapsed();

            metadata_save_elapsed += metadata_prep_elapsed + persist_elapsed;
            index_elapsed += prepare_elapsed + persist_elapsed;
            timing.record_metadata_save(metadata_prep_elapsed + persist_elapsed, saved);
            timing.record_index_only(prepare_elapsed + persist_elapsed, indexed_this_subchunk);
            total_metadata_saved += saved;
            total_indexed += indexed_this_subchunk;
        }

        // Each sub-chunk persisted its own checkpoint and progress with its blobs: nothing is left for the batch.
        info!(
            "Ephemeral batch: fetched={} metadata_saved={} indexed={} skipped={} | metadata_save={:.1}ms index={:.1}ms total={:.1}ms",
            total_fetched,
            total_metadata_saved,
            total_indexed,
            total_skipped_missing_body,
            metadata_save_elapsed.as_secs_f64() * 1000.0,
            index_elapsed.as_secs_f64() * 1000.0,
            batch_start.elapsed().as_secs_f64() * 1000.0,
        );
    }

    let (oldest_message_time, oldest_message_remote_id) = match &batch_oldest_indexed {
        Some((t, id)) => (Some(*t), Some(id.to_string())),
        None => (None, None),
    };

    Ok(EphemeralHistoricLoadResult {
        messages_fetched: total_fetched,
        messages_metadata_saved: total_metadata_saved,
        messages_indexed: total_indexed,
        messages_skipped_missing_body: total_skipped_missing_body,
        mailbox_messages_total,
        oldest_message_time,
        oldest_message_remote_id,
        timing: timing.snapshot(),
    })
}

/// Resolves label/contact dependencies for indexed messages (network I/O, outside SQLite tx).
async fn prepare_indexed_messages_metadata(
    user_ctx: &MailUserContext,
    session: &Session,
    api_messages: &[ApiMessageMetadata],
) -> Result<Vec<ApiMessageMetadata>, EphemeralHistoricLoadError> {
    if api_messages.is_empty() {
        return Ok(Vec::new());
    }

    let stash = user_ctx.user_stash().clone();
    let mut dependency_fetcher = DependencyFetcher::new();
    for message in api_messages {
        dependency_fetcher
            .check_api_message_metadata(message, &stash.connection())
            .await?;
    }

    let mut tether = stash.connection();
    let unresolved_label_ids = dependency_fetcher
        .fetch_and_store(session, &mut tether, user_ctx.action_queue())
        .await?;

    let mut metadata = api_messages.to_vec();
    prune_unresolved_labels_from_api_metadata(&mut metadata, &unresolved_label_ids);
    Ok(metadata)
}

/// Persist cumulative batch progress in its own transaction (no indexed page), with the index intents of the
/// sub-chunk's stored bodies and, when one of them moved it, the checkpoint (Cera's patch 0037).
async fn persist_batch_progress_only(
    mail_stash: &Stash<UserDb>,
    search_service: &mail_search::MailSearchService,
    stored: &[u64],
    checkpoint: EphemeralPageCheckpointWrite,
    progress: IndexingBatchProgressWrite,
) -> Result<(), EphemeralHistoricLoadError> {
    mail_stash
        .connection()
        .write_tx::<_, (), EphemeralHistoricLoadError>(async |tx| {
            if !stored.is_empty() {
                search_service
                    .queue_index_batch(stored, tx)
                    .await
                    .map_err(EphemeralHistoricLoadError::page_persist)?;
                checkpoint
                    .persist_in_write_tx(tx)
                    .await
                    .map_err(EphemeralHistoricLoadError::from_indexing_state)?;
            }
            progress
                .persist_in_write_tx(tx)
                .await
                .map_err(EphemeralHistoricLoadError::from_indexing_state)
        })
        .await
}

/// The messages of `messages` whose readable body the store holds, by remote ID, with their local IDs: what
/// `RawMessageBody::store` queues for the index (Cera's patch 0037).
async fn stored_bodies(
    mail_stash: &Stash<UserDb>,
    messages: &[ApiMessageMetadata],
) -> Result<HashMap<String, u64>, EphemeralHistoricLoadError> {
    if messages.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<String> = messages.iter().map(|message| message.id.to_string()).collect();
    let stored = mail_stash
        .connection()
        .sync_query(move |conn| {
            let placeholders = vec!["?"; ids.len()].join(",");
            let mut statement = conn.prepare(&format!(
                "SELECT m.remote_id, m.local_id FROM messages m
                 JOIN raw_message_body b ON b.message_id = m.local_id
                 WHERE b.decryption_error IS NULL AND length(b.body) > 0 AND m.remote_id IN ({placeholders})"
            ))?;
            let rows = statement.query_map(mail_stash::rusqlite::params_from_iter(&ids), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
            })?;
            Ok(rows.collect::<Result<HashMap<_, _>, _>>()?)
        })
        .await?;
    Ok(stored)
}

/// Advance the All Mail checkpoint (and optional batch progress) with no blobs: each sub-chunk now persists its own,
/// so only the tests use it.
#[cfg(test)]
pub(crate) async fn persist_page_checkpoint_only(
    mail_stash: &Stash<UserDb>,
    checkpoint: EphemeralPageCheckpointWrite,
    batch_progress: Option<IndexingBatchProgressWrite>,
) -> Result<(), EphemeralHistoricLoadError> {
    mail_stash
        .connection()
        .write_tx::<_, (), EphemeralHistoricLoadError>(async |tx| {
            checkpoint
                .persist_in_write_tx(tx)
                .await
                .map_err(EphemeralHistoricLoadError::from_indexing_state)?;
            if let Some(progress) = batch_progress {
                progress
                    .persist_in_write_tx(tx)
                    .await
                    .map_err(EphemeralHistoricLoadError::from_indexing_state)?;
            }
            Ok(())
        })
        .await
}

/// Fetch and store label/address dependencies for a metadata sub-chunk (network I/O, outside tx).
async fn sync_missing_addresses_for_messages(
    user_ctx: &MailUserContext,
    session: &Session,
    messages: &[ApiMessageMetadata],
) -> Result<(), EphemeralHistoricLoadError> {
    if messages.is_empty() {
        return Ok(());
    }

    let stash = user_ctx.user_stash();
    let mut fetcher = DependencyFetcher::new();
    let tether = stash.connection();
    for message in messages {
        fetcher.check_api_message_metadata(message, &tether).await?;
    }
    drop(tether);

    let mut tether = stash.connection();
    fetcher
        .fetch_and_store(session, &mut tether, user_ctx.action_queue())
        .await?;
    Ok(())
}

/// One ACID page: index blobs + checkpoint + message metadata in a single `write_tx`.
///
/// When `batch_progress` is `Some`, cumulative counters (and optional mailbox
/// total) are updated in the same transaction as the checkpoint.
pub(crate) async fn persist_ephemeral_page(
    mail_stash: &Stash<UserDb>,
    action_queue: &Queue<UserDb>,
    search_service: &mail_search::MailSearchService,
    prepared: PreparedIndexCommit,
    checkpoint: EphemeralPageCheckpointWrite,
    metadata: Vec<ApiMessageMetadata>,
    stored: &[u64],
    batch_progress: Option<IndexingBatchProgressWrite>,
) -> Result<usize, EphemeralHistoricLoadError> {
    let cleanup_needed = prepared.cleanup_needed;
    let save_operations = prepared.save_operations;

    let saved = mail_stash
        .connection()
        .write_tx::<_, _, EphemeralHistoricLoadError>(async |tx| {
            save_blobs_in_write_tx(tx, save_operations)
                .await
                .map_err(EphemeralHistoricLoadError::page_persist)?;
            search_service
                .queue_index_batch(stored, tx)
                .await
                .map_err(EphemeralHistoricLoadError::page_persist)?;
            checkpoint
                .persist_in_write_tx(tx)
                .await
                .map_err(EphemeralHistoricLoadError::from_indexing_state)?;
            if let Some(progress) = batch_progress {
                progress
                    .persist_in_write_tx(tx)
                    .await
                    .map_err(EphemeralHistoricLoadError::from_indexing_state)?;
            }
            let messages = Message::create_or_update_messages_from_metadata_vec(
                metadata,
                None,
                Some(search_service),
                tx,
            )
            .await
            .map_err(|e: AppError| {
                EphemeralHistoricLoadError::MetadataPrepare(MailContextError::App(e))
            })?;

            let mut rebase_change_set = RebaseChangeSet::default();
            for message in &messages {
                if let Some(local_id) = message.local_id {
                    rebase_change_set.add(local_id);
                }
            }

            action_queue
                .rebase_in(ActionGroup::default(), &rebase_change_set, tx)
                .await
                .map_err(|e: QueuedError| {
                    EphemeralHistoricLoadError::MetadataPrepare(MailContextError::QueuedAction(e))
                })?;

            Ok(messages)
        })
        .await?;

    if cleanup_needed && let Err(e) = search_service.cleanup().await {
        tracing::warn!("Automatic cleanup after ephemeral page persist failed: {e}");
    }

    Ok(saved.len())
}

/// Drop label ids that could not be fetched/stored (same as [`Message::prune_unresolved_labels`]).
fn prune_unresolved_labels_from_api_metadata(
    messages: &mut [ApiMessageMetadata],
    unresolved_label_ids: &HashSet<LabelId>,
) {
    if unresolved_label_ids.is_empty() {
        return;
    }
    for message in messages {
        message
            .label_ids
            .retain(|label_id| !unresolved_label_ids.contains(label_id));
    }
}

fn push_doc(
    page_docs: &mut Vec<(MessageId, String, MessageMetadata)>,
    oldest_saved: &mut Option<(u64, MessageId)>,
    message: &mail_api::services::proton::prelude::MessageMetadata,
    remote_id: MessageId,
    body: String,
) {
    let metadata = MessageMetadata {
        subject: message.subject.clone(),
        from: message.sender.address.as_clear_text_str().to_owned(),
        to: message
            .to_list
            .iter()
            .map(|r| r.address.as_clear_text_str())
            .collect::<Vec<_>>()
            .join(","),
        cc: message
            .cc_list
            .iter()
            .map(|r| r.address.as_clear_text_str())
            .collect::<Vec<_>>()
            .join(","),
        bcc: message
            .bcc_list
            .iter()
            .map(|r| r.address.as_clear_text_str())
            .collect::<Vec<_>>()
            .join(","),
    };

    advance_oldest(oldest_saved, message.time, remote_id.clone());
    page_docs.push((remote_id, body, metadata));
}

/// Moves the batch's oldest indexed message to `(t, remote_id)` when that one is older.
fn advance_oldest(oldest_saved: &mut Option<(u64, MessageId)>, t: u64, remote_id: MessageId) {
    let replace = match oldest_saved {
        None => true,
        Some((ot, _)) if t < *ot => true,
        Some((ot, oid)) if t == *ot && remote_id < *oid => true,
        _ => false,
    };
    if replace {
        *oldest_saved = Some((t, remote_id));
    }
}

/// A body of the batch's answer (an OpenPGP message in base64, binary) armored as the SDK reads and stores a body
/// from `GET mail/v4/messages/{id}`.
fn armored_body<P: PGPProviderSync>(pgp: &P, base64_body: &str) -> Result<String, String> {
    let binary = BASE64_STANDARD
        .decode(base64_body)
        .map_err(|e| format!("not base64: {e}"))?;
    let armored = pgp
        .armorer()
        .armor_message(binary)
        .map_err(|e| format!("not armored: {e}"))?;
    String::from_utf8(armored).map_err(|e| format!("armor not text: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata_with_labels(message_id: &str, label_ids: &[&str]) -> ApiMessageMetadata {
        ApiMessageMetadata {
            id: MessageId::from(message_id),
            label_ids: label_ids.iter().map(|id| LabelId::from(*id)).collect(),
            ..ApiMessageMetadata::test_default()
        }
    }

    #[test]
    fn prune_unresolved_labels_empty_set_is_noop() {
        let mut messages = vec![metadata_with_labels("m1", &["5", "0"])];
        prune_unresolved_labels_from_api_metadata(&mut messages, &HashSet::new());
        assert_eq!(
            messages[0].label_ids,
            vec![LabelId::from("5"), LabelId::from("0")]
        );
    }

    #[test]
    fn prune_unresolved_labels_removes_only_unresolved() {
        let unresolved = HashSet::from([LabelId::from("99")]);
        let mut messages = vec![metadata_with_labels("m1", &["5", "99", "0"])];
        prune_unresolved_labels_from_api_metadata(&mut messages, &unresolved);
        assert_eq!(
            messages[0].label_ids,
            vec![LabelId::from("5"), LabelId::from("0")]
        );
    }

    #[test]
    fn prune_unresolved_labels_applies_per_message() {
        let unresolved = HashSet::from([LabelId::from("custom")]);
        let mut messages = vec![
            metadata_with_labels("m1", &["5", "custom"]),
            metadata_with_labels("m2", &["0", "custom"]),
        ];
        prune_unresolved_labels_from_api_metadata(&mut messages, &unresolved);
        assert_eq!(messages[0].label_ids, vec![LabelId::from("5")]);
        assert_eq!(messages[1].label_ids, vec![LabelId::from("0")]);
    }

    fn api_metadata(
        message_id: &str,
        time: u64,
    ) -> mail_api::services::proton::prelude::MessageMetadata {
        mail_api::services::proton::prelude::MessageMetadata {
            id: MessageId::from(message_id),
            time,
            ..ApiMessageMetadata::test_default()
        }
    }

    #[test]
    fn push_doc_tracks_oldest_by_time() {
        let mut page_docs = Vec::new();
        let mut oldest = None;
        push_doc(
            &mut page_docs,
            &mut oldest,
            &api_metadata("newer", 2_000),
            MessageId::from("newer"),
            "body".to_owned(),
        );
        push_doc(
            &mut page_docs,
            &mut oldest,
            &api_metadata("older", 1_000),
            MessageId::from("older"),
            "body".to_owned(),
        );
        assert_eq!(page_docs.len(), 2);
        let (t, id) = oldest.expect("oldest anchor");
        assert_eq!(t, 1_000);
        assert_eq!(id, MessageId::from("older"));
    }

    #[test]
    fn push_doc_tie_breaks_equal_time_by_message_id() {
        let mut page_docs = Vec::new();
        let mut oldest = None;
        let time = 1_500;
        push_doc(
            &mut page_docs,
            &mut oldest,
            &api_metadata("msg-b", time),
            MessageId::from("msg-b"),
            "body".to_owned(),
        );
        push_doc(
            &mut page_docs,
            &mut oldest,
            &api_metadata("msg-a", time),
            MessageId::from("msg-a"),
            "body".to_owned(),
        );
        let (_, id) = oldest.expect("oldest anchor");
        assert_eq!(id, MessageId::from("msg-a"));
    }

    #[test]
    fn a_batch_body_is_armored_as_the_sdk_reads_a_body() {
        use mail_crypto_inbox::proton_crypto::crypto::ArmorerSync as _;
        let pgp = proton_crypto::new_pgp_provider();
        // A body as `GET mail/v4/messages/{id}` sends it, and as the batch does: its packets in base64.
        let armored = "-----BEGIN PGP MESSAGE-----\n\nwV4DGS71hsmM2EQSAQdAYdJSo4eHIE7InFrOSN3+7nIR\n-----END PGP MESSAGE-----\n";
        let packets = pgp.armorer().unarmor(armored).expect("armored");
        let again = armored_body(&pgp, &BASE64_STANDARD.encode(&packets)).expect("read");
        assert!(again.starts_with("-----BEGIN PGP MESSAGE-----"), "{again}");
        assert_eq!(pgp.armorer().unarmor(&again).expect("armored again"), packets);
        assert!(armored_body(&pgp, "not base64!").is_err());
    }
}
