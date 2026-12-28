use super::*;
use crate::action::{
    Action, DefaultVersionConverter, Factory, MetadataBuilder, NoopError, Priority, Type,
};
use crate::tests::common::{NoopActionHandler, TestDb};
use mail_stash::params;
use mail_stash::stash::{Stash, StashConfiguration};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Copy, Clone, Serialize, Deserialize)]
struct TestAction {
    v: u32,
}

impl Action<TestDb> for TestAction {
    const TYPE: Type = Type("test_action");
    const VERSION: u32 = 1;

    type VersionConverter = DefaultVersionConverter<Self>;
    type Handler = NoopActionHandler<Self>;
    type RemoteOutput = ();
    type LocalOutput = ();
    type Error = NoopError;
}

#[tokio::test]
async fn check_action_priority() {
    // Check that an actions are popped from the queue ordered by priority and time.
    let queue = new_queue().await;
    let action = TestAction { v: 10 };

    let id0 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::Normal)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id1 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::Low)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id2 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::Highest)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id3 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::High)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id4 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::Highest)
                .build(),
        )
        .await
        .unwrap()
        .id;

    // Expected order:
    // * 2 Highest, oldest
    // * 4 Highest, more recent
    // * 3 High,
    // * 0 Normal,
    // * 1 Low

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id2));
    queue.delete_action(id2).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id4));
    queue.delete_action(id4).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id3));
    queue.delete_action(id3).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id0));
    queue.delete_action(id0).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id1));
    queue.delete_action(id1).await.unwrap();

    let next_action = queue.next_action().await.unwrap();
    assert!(next_action.is_none());
}

#[tokio::test]
async fn check_action_delay() {
    // Check that an actions are popped from the queue ordered by priority and delay time.
    let queue = new_queue().await;
    let action = TestAction { v: 10 };

    let date_time = chrono::Utc::now();

    let id0 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_creation_time(date_time)
                .with_delay(Duration::from_secs(1))
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id1 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new().with_creation_time(date_time).build(),
        )
        .await
        .unwrap()
        .id;

    let id2 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_creation_time(date_time)
                .with_delay(Duration::from_secs(1))
                .with_priority_override(Priority::Highest)
                .build(),
        )
        .await
        .unwrap()
        .id;

    // Expected order:
    // * 1 No delay
    // * 2 Highest (delay 1s)
    // * 0 Normal (delay 1s)

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id1));
    queue.delete_action(id1).await.unwrap();

    tokio::time::sleep(Duration::from_secs(1)).await;

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id2));
    queue.delete_action(id2).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id0));
    queue.delete_action(id0).await.unwrap();

    let next_action = queue.next_action().await.unwrap();
    assert!(next_action.is_none());
}

#[tokio::test]
async fn check_action_only_executed_without_dependencies() {
    let queue = new_queue().await;
    let action = TestAction { v: 10 };

    let id0 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_priority_override(Priority::Low)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id1 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_dependency(id0)
                .with_priority_override(Priority::Normal)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id2 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_dependency(id0)
                .with_dependency(id1)
                .with_priority_override(Priority::Normal)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id3 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_dependency(id0)
                .with_dependency(id1)
                .with_priority_override(Priority::High)
                .build(),
        )
        .await
        .unwrap()
        .id;

    let id4 = queue
        .queue_action_with_metadata(
            action,
            MetadataBuilder::new()
                .with_dependency(id0)
                .with_dependency(id2)
                .with_priority_override(Priority::Highest)
                .build(),
        )
        .await
        .unwrap()
        .id;

    // Expected order
    // * 0 - No Deps
    // * 1 - Depends on 0
    // * 3 - Depends on 0 & 1 (High)
    // * 2 - Depends on 0 & 1 (Normal)
    // * 4 - Depends on 2 & 0 (Highest)

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id0));
    queue.delete_action(id0).await.unwrap();

    tokio::time::sleep(Duration::from_secs(1)).await;

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id1));
    queue.delete_action(id1).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id3));
    queue.delete_action(id3).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id2));
    queue.delete_action(id2).await.unwrap();

    let next_action = queue.next_action().await.unwrap().unwrap();
    assert_eq!(next_action.id, Some(id4));
    queue.delete_action(id4).await.unwrap();

    let next_action = queue.next_action().await.unwrap();
    assert!(next_action.is_none());
}

#[tokio::test]
async fn validation() {
    // Check that an actions are popped from the queue ordered by priority and time.
    let queue = new_queue().await;
    let action = TestAction { v: 10 };
    queue.queue_action(action).await.unwrap();
    *queue.shared.factory.write() = Factory::default();
    let err = queue.validate_queued_actions().await.unwrap_err();
    assert!(matches!(err, QueuedError::Factory(_, _)));
}

async fn new_queue() -> Queue<TestDb> {
    let mut factory = Factory::default();
    factory
        .register::<TestAction>(NoopActionHandler::default())
        .unwrap();
    factory.register::<Action2>(ActionHandler2).unwrap();
    let pool = Stash::new(StashConfiguration::test()).unwrap();

    Queue::with_factory(pool, factory, TokioTaskSpawner)
        .await
        .unwrap()
}

#[derive(Deserialize, Serialize, Eq, PartialEq)]
struct Action2 {
    num: u32,
    die: bool,
}

impl Action<TestDb> for Action2 {
    const TYPE: Type = Type("test_action_2");
    const VERSION: u32 = 1;
    type VersionConverter = DefaultVersionConverter<Self>;
    type Handler = ActionHandler2;

    type RemoteOutput = ();
    type LocalOutput = ();

    type Error = NoopError;
}

#[derive(Default)]
struct ActionHandler2;
impl Handler<TestDb> for ActionHandler2 {
    type Action = Action2;

    async fn apply_local(
        &self,
        _: ActionId,
        action: &mut Self::Action,
        tx: &WriteTx<'_, TestDb>,
    ) -> Result<(), NoopError> {
        if action.die {
            return Err(NoopError {});
        }

        tx.execute("CREATE TABLE IF NOT EXISTS foo (bar INTEGER)", vec![])
            .await
            .unwrap();

        tx.execute("INSERT INTO foo (bar) values (?)", params![action.num])
            .await
            .unwrap();

        let res: Vec<u32> = tx
            .query_values("SELECT bar FROM foo ORDER BY bar", vec![])
            .await
            .unwrap();
        assert_eq!(res, (0..=action.num).collect::<Vec<_>>());
        Ok(())
    }

    async fn revert_local(
        &self,
        _: ActionId,
        _: &mut Self::Action,
        _: &WriteTx<'_, TestDb>,
    ) -> Result<(), NoopError> {
        unreachable!()
    }

    async fn apply_remote(&self, _: ActionId, _: &mut Self::Action) -> Result<(), NoopError> {
        unreachable!()
    }
    async fn rebase_local(
        &self,
        _: ActionId,
        _: &mut Self::Action,
        _: &RebaseChangeSet,
        _: &WriteTx<'_, TestDb>,
    ) -> std::result::Result<(), <Self::Action as Action<TestDb>>::Error> {
        Ok(())
    }
}

#[tokio::test]
async fn queue_actions() {
    // Check that an actions are popped from the queue ordered by priority and time.
    let queue = new_queue().await;
    let tether = &queue.mail_stash().connection();

    let actions = (0..=9)
        .map(|num| Action2 { num, die: false })
        .chain([Action2 { num: 10, die: true }]);

    assert!(
        queue.queue_actions(actions, None).await.is_err(),
        "should fail"
    );

    tether
        .execute("SELECT * FROM foo", vec![])
        .await
        .unwrap_err();

    let actions = (0..=10).map(|num| Action2 { num, die: false });
    queue.queue_actions(actions, None).await.unwrap();

    let res: Vec<u32> = tether
        .query_values("SELECT bar FROM foo ORDER BY bar", vec![])
        .await
        .unwrap();
    assert_eq!(res, (0..=10).collect::<Vec<_>>());
}

/// Sets a row's flag, locally and on the "server", and sets it again on a rebase that names the row (Cera, patch 0022).
#[derive(Deserialize, Serialize, Eq, PartialEq)]
struct Flag {
    row: u32,
}

impl Action<TestDb> for Flag {
    const TYPE: Type = Type("test_flag");
    const VERSION: u32 = 1;
    type VersionConverter = DefaultVersionConverter<Self>;
    type Handler = FlagHandler;
    type RemoteOutput = ();
    type LocalOutput = ();
    type Error = NoopError;
}

#[derive(Default)]
struct FlagHandler;

impl FlagHandler {
    async fn set(row: u32, tx: &WriteTx<'_, TestDb>) {
        tx.execute("UPDATE flags SET flag = 1 WHERE row = ?", params![row]).await.unwrap();
    }
}

impl Handler<TestDb> for FlagHandler {
    type Action = Flag;

    async fn apply_local(&self, _: ActionId, action: &mut Flag, tx: &WriteTx<'_, TestDb>) -> Result<(), NoopError> {
        Self::set(action.row, tx).await;
        Ok(())
    }

    async fn revert_local(&self, _: ActionId, _: &mut Flag, _: &WriteTx<'_, TestDb>) -> Result<(), NoopError> {
        Ok(())
    }

    async fn apply_remote(&self, _: ActionId, _: &mut Flag) -> Result<(), NoopError> {
        Ok(())
    }

    async fn rebase_local(
        &self,
        _: ActionId,
        action: &mut Flag,
        change_set: &RebaseChangeSet,
        tx: &WriteTx<'_, TestDb>,
    ) -> Result<(), NoopError> {
        if change_set.contains(&format!("row-{}", action.row).into()) {
            Self::set(action.row, tx).await;
        }
        Ok(())
    }
}

/// Data asked of the server before an action was sent, and saved after the action left the queue, does not undo the
/// action when it is rebased since a mark taken before the request; a mark taken after the action replays nothing,
/// and `rebase_in` alone (the queued actions) does not see it.
#[tokio::test]
async fn an_action_taken_while_data_was_on_its_way_is_rebased_onto_it() {
    let mut factory = Factory::default();
    factory.register::<Flag>(FlagHandler).unwrap();
    let queue = Queue::with_factory(Stash::new(StashConfiguration::test()).unwrap(), factory, TokioTaskSpawner)
        .await
        .unwrap();
    let mut tether = queue.mail_stash().connection();
    tether
        .write_tx(async |tx| {
            tx.execute("CREATE TABLE flags (row INTEGER, flag INTEGER)", vec![]).await?;
            tx.execute("INSERT INTO flags (row, flag) VALUES (7, 0)", vec![]).await
        })
        .await
        .unwrap();
    let flag = async || -> u32 {
        let flags: Vec<u32> = tether.query_values("SELECT flag FROM flags WHERE row = 7", vec![]).await.unwrap();
        flags[0]
    };

    queue.queue_action(Flag { row: 7 }).await.unwrap();
    assert_eq!(flag().await, 1, "set locally at once");
    // The request for a page leaves; the action is taken by the server; the page, which says 0, is saved.
    let before = queue.executed_mark();
    queue.new_executor().execute_one().await.unwrap().expect("the action executed");
    assert!(queue.next_action().await.unwrap().is_none(), "the action left the queue");
    let after = queue.executed_mark();
    assert!(after > before);

    let saved = async |since: Option<ExecutedMark>| {
        let mut tether = queue.mail_stash().connection();
        tether
            .write_tx(async |tx| {
                tx.execute("UPDATE flags SET flag = 0 WHERE row = 7", vec![]).await?;
                let change_set = RebaseChangeSet::from("row-7");
                match since {
                    Some(since) => queue.rebase_in_since(ActionGroup::default(), since, &change_set, tx).await,
                    None => queue.rebase_in(ActionGroup::default(), &change_set, tx).await,
                }
            })
            .await
            .unwrap();
    };
    saved(None).await;
    assert_eq!(flag().await, 0, "the queued actions alone: the page put back what the action changed");
    saved(Some(after)).await;
    assert_eq!(flag().await, 0, "data asked for after the action shows it already: nothing replayed");
    saved(Some(before)).await;
    assert_eq!(flag().await, 1, "the action taken while the page was on its way is replayed onto it");
}
