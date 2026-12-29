//! One occurrence of a repeating event, or it and those that follow, changed or deleted as Proton's web calendar
//! does it (`getSaveRecurringEventActions.ts`, `getDeleteRecurringEventActions.ts`, `recurrence/*.ts`):
//!
//! - One occurrence changed is an event of its own, a "single edit": the series' UID, a RECURRENCE-ID naming the
//!   occurrence, no rule. One deleted is an EXDATE on the series, and its single edit deleted if it had one.
//! - From one occurrence on, the series is ended the day before (an UNTIL, or a smaller COUNT) and its single edits
//!   from there are deleted; for a change, a new series starts there, with a UID of its own.
//! - From the first occurrence on is the whole series.
//!
//! An occurrence is named as a view gives it: the event's ID and the occurrence's moment. A single edit's own
//! RECURRENCE-ID names its occurrence, whatever moment comes with it. The changes one action makes go to Proton in
//! one request, as the web calendar sends them.

use cera_calendar::recurrence::{self, Moment, Occurrence, Recurrence};
use jiff::Zoned;
use jiff::tz::TimeZone;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent};
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_ical as ical;
use serde_json::Value;

use super::{
    EventFields, Keys, Linked, Opened, When, create_item, delete_item, fields_of, made, now_stamp, reminders_json,
    uid_text, update_item, written,
};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// Which occurrences of a repeating event a change is for, as the web calendar asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occurrences {
    This,
    ThisAndFollowing,
    All,
}

const WITH_ATTENDEES: &str = "changing a repeating event with attendees";

/// What a change to an occurrence and those after it, or their deletion, took from the series, so Undo can join it
/// back ([`OpenAccount::rejoin`]): the series, its rule before it was ended, and the single edits deleted from the
/// cut on, each with its moment and what it said.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub series_id: String,
    /// The series' rule as it was, an RRULE's value.
    pub rule: String,
    pub edits: Vec<(Moment, EventFields)>,
}

impl OpenAccount {
    /// What the occurrence at `moment` of the event `event_id` says, its own times included, for a window to change
    /// and give to [`Self::update_occurrences`]. Its rule is the series'.
    pub async fn occurrence(&self, calendar_id: &str, event_id: &str, moment: Moment) -> Result<EventFields, MailError> {
        let event_id = &self.resolved(calendar_id, event_id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let (vevent, texts) = keys.decrypt_parts(self, &pgp, &bootstrap, &event).await?;
        let mut fields = fields_of(&vevent, &raw, &texts)?;
        if vevent.recurrence_id.is_none() && vevent.rrule.is_some() {
            fields.when = times(&found(&Recurrence::new(&vevent, &floating()).map_err(sdk)?, moment)?.when);
        }
        Ok(fields)
    }

    /// Deletes the occurrence at `moment` of the event `event_id`, or it and the following ones, or the whole
    /// series with its changed occurrences.
    pub async fn delete_occurrences(
        &self,
        calendar_id: &str,
        event_id: &str,
        moment: Moment,
        which: Occurrences,
    ) -> Result<(), MailError> {
        self.editing(async move {
            self.delete_occurrences_split(calendar_id, event_id, moment, which).await.map(drop)
        })
        .await
    }

    /// [`Self::delete_occurrences`], giving what a deletion from an occurrence on took from the series, for Undo.
    pub(in crate::calendar) async fn delete_occurrences_split(
        &self,
        calendar_id: &str,
        event_id: &str,
        moment: Moment,
        which: Occurrences,
    ) -> Result<Option<Split>, MailError> {
        let event_id = &self.resolved(calendar_id, event_id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let given = self.open_event(&pgp, &keys, &bootstrap, raw, WITH_ATTENDEES).await?;
        let zone = floating();
        let edited = Recurrence::overridden_moment(&given.vevent, &zone).map_err(sdk)?;
        let moment = edited.unwrap_or(moment);
        let uid = uid_text(&given.vevent);
        let mut items = Vec::new();
        let mut split = None;

        if which == Occurrences::This {
            // `deleteSingleRecurrence`: an EXDATE on the series, and a single edit deleted.
            let series = if edited.is_some() {
                items.push(delete_item(event_id));
                let chain = self.chain(calendar_id, &uid).await?;
                self.series_in(&pgp, &keys, &bootstrap, &chain).await?
            } else {
                Some(given)
            };
            if let Some(series) = series {
                let recurrence = Recurrence::new(&series.vevent, &zone).map_err(sdk)?;
                if !recurrence.excludes(moment) {
                    if edited.is_none() {
                        found(&recurrence, moment)?;
                    }
                    let mut event = series.vevent.clone();
                    event.exdates.push(exdate(&event, moment, &zone)?);
                    let notifications = notifications(&series.raw);
                    items.push(update_item(&pgp, &keys, series, &event, notifications)?);
                }
            }
        } else {
            let chain = self.chain(calendar_id, &uid).await?;
            let series = if edited.is_some() { self.series_in(&pgp, &keys, &bootstrap, &chain).await? } else { Some(given) };
            let recurrence = series.as_ref().map(|series| Recurrence::new(&series.vevent, &zone)).transpose().map_err(sdk)?;
            match (series, recurrence) {
                (Some(series), Some(recurrence)) if which == Occurrences::ThisAndFollowing && !recurrence.is_first(moment) => {
                    // `deleteFutureRecurrence`.
                    let edits = self.edits_from(&pgp, &keys, &bootstrap, &chain, moment).await?;
                    items.extend(edits.iter().map(|(id, _, _)| delete_item(id)));
                    split = series_split(&series, edits);
                    let mut event = series.vevent.clone();
                    ended(&mut event, moment, &recurrence, &zone)?;
                    event.dtstamp = Some(now_stamp()?);
                    let notifications = notifications(&series.raw);
                    items.push(update_item(&pgp, &keys, series, &event, notifications)?);
                }
                _ => {
                    items.extend(chain.iter().map(|linked| delete_item(&linked.id)));
                    if !chain.iter().any(|linked| linked.id == *event_id) {
                        items.push(delete_item(event_id));
                    }
                }
            }
        }
        if !items.is_empty() {
            self.sync_all(calendar_id, &bootstrap, items).await?;
        }
        Ok(split)
    }

    /// Changes the occurrence at `moment` of the event `event_id` to say `fields`, or it and the following ones,
    /// or the whole series. `fields` are the occurrence's, as [`Self::occurrence`] reads them and the person changed
    /// them: for the whole series, its start moves as far as the occurrence's did. Gives the ID of the event that
    /// now says it: the single edit, the new series from `moment` on, or the series.
    pub async fn update_occurrences(
        &self,
        calendar_id: &str,
        event_id: &str,
        moment: Moment,
        which: Occurrences,
        fields: &EventFields,
    ) -> Result<String, MailError> {
        self.editing(async move {
            self.update_occurrences_split(calendar_id, event_id, moment, which, fields).await.map(|(id, _)| id)
        })
        .await
    }

    /// [`Self::update_occurrences`], giving also what a change from an occurrence on took from the series, for Undo.
    pub(in crate::calendar) async fn update_occurrences_split(
        &self,
        calendar_id: &str,
        event_id: &str,
        moment: Moment,
        which: Occurrences,
        fields: &EventFields,
    ) -> Result<(String, Option<Split>), MailError> {
        let event_id = &self.resolved(calendar_id, event_id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let given = self.open_event(&pgp, &keys, &bootstrap, raw, WITH_ATTENDEES).await?;
        let zone = floating();
        let edited = Recurrence::overridden_moment(&given.vevent, &zone).map_err(sdk)?;

        if which == Occurrences::This {
            if edited.is_some() || given.vevent.rrule.is_none() {
                self.rewrite(calendar_id, &bootstrap, &pgp, &keys, given, fields, None).await?;
                return Ok((event_id.to_owned(), None));
            }
            return self.single_edit(calendar_id, &bootstrap, &pgp, &keys, given, moment, fields).await.map(|id| (id, None));
        }

        let chain = self.chain(calendar_id, &uid_text(&given.vevent)).await?;
        let series = if edited.is_some() {
            match self.series_in(&pgp, &keys, &bootstrap, &chain).await? {
                Some(series) => series,
                None => {
                    // A single edit whose series is gone is all there is.
                    self.rewrite(calendar_id, &bootstrap, &pgp, &keys, given, fields, Some(&chain)).await?;
                    return Ok((event_id.to_owned(), None));
                }
            }
        } else {
            given
        };
        let series_id = series.raw["ID"].as_str().unwrap_or_default().to_owned();
        if series.vevent.rrule.is_none() {
            self.rewrite(calendar_id, &bootstrap, &pgp, &keys, series, fields, Some(&chain)).await?;
            return Ok((series_id, None));
        }
        let cut = edited.unwrap_or(moment);
        let recurrence = Recurrence::new(&series.vevent, &zone).map_err(sdk)?;
        let occurrence = match (recurrence.occurrence_at(cut).map_err(sdk)?, edited) {
            (Some(occurrence), _) => occurrence,
            (None, Some(_)) => {
                // A single edit's occurrence, which another app left out of its series with an EXDATE too.
                let mut unexcluded = series.vevent.clone();
                unexcluded.exdates.clear();
                found(&Recurrence::new(&unexcluded, &zone).map_err(sdk)?, cut)?
            }
            (None, None) => return Err(no_occurrence()),
        };

        if which == Occurrences::All || recurrence.is_first(cut) {
            let mut whole = fields.clone();
            whole.when = shifted(&series.vevent, &occurrence.when, &fields.when)?;
            self.rewrite(calendar_id, &bootstrap, &pgp, &keys, series, &whole, Some(&chain)).await?;
            return Ok((series_id, None));
        }

        // `createFutureRecurrence` and `deleteFutureRecurrence`: the series ends before `cut`, a new one starts there.
        let mut items = Vec::new();
        let edits = self.edits_from(&pgp, &keys, &bootstrap, &chain, cut).await?;
        items.extend(edits.iter().map(|(id, _, _)| delete_item(id)));
        let split = series_split(&series, edits);
        let mut old = series.vevent.clone();
        let sequence = old.sequence.as_ref().map_or(0, |sequence| sequence.value);
        old.sequence = Some(ical::Sequence::from(sequence + 1));
        old.dtstamp = Some(now_stamp()?);
        ended(&mut old, cut, &recurrence, &zone)?;

        let mut new = series.vevent.clone();
        written(&mut new, fields)?;
        new.uid = Some(ical::Uid::from(following_uid(&uid_text(&series.vevent), &occurrence.when)));
        new.recurrence_id = None;
        new.exdates.clear();
        new.sequence = Some(ical::Sequence::from(0));
        new.dtstamp = Some(now_stamp()?);
        let number = recurrence.number_of(cut).map_err(sdk)?.ok_or_else(no_occurrence)?;
        following_rule(&mut new, series.vevent.rrule.as_ref(), number)?;

        let notifications = notifications(&series.raw);
        items.push(update_item(&pgp, &keys, series, &old, notifications)?);
        items.push(create_item(&pgp, &keys, &new, fields.conference.as_ref(), reminders_json(fields.reminders.as_ref()), false)?);
        Ok((made(&self.sync_all(calendar_id, &bootstrap, items).await?)?, split))
    }

    /// Joins a series split by a change to its occurrences from one on, or ended by their deletion, back as it was:
    /// the new series from the cut on deleted (`made`, none for a deletion), the series given its rule again, and
    /// the single edits deleted from the cut on made again, all in one request. What undoes
    /// [`Self::update_occurrences`] and [`Self::delete_occurrences`] with [`Occurrences::ThisAndFollowing`].
    pub async fn rejoin(&self, calendar_id: &str, split: &Split, made: Option<&str>) -> Result<(), MailError> {
        self.editing(async move {
            let series_id = &self.resolved(calendar_id, &split.series_id).await?;
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let bootstrap = self.bootstrap(calendar_id).await?;
            let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
            let raw = self.stored_event(calendar_id, series_id).await?;
            let series = self.open_event(&pgp, &keys, &bootstrap, raw, WITH_ATTENDEES).await?;
            let mut items = Vec::new();
            if let Some(made) = made {
                items.push(delete_item(&self.resolved(calendar_id, made).await?));
            }
            let mut event = series.vevent.clone();
            event.rrule = Some(super::rule(&split.rule)?);
            let sequence = event.sequence.as_ref().map_or(0, |sequence| sequence.value);
            event.sequence = Some(ical::Sequence::from(sequence + 1));
            event.dtstamp = Some(now_stamp()?);
            let conference = series.conference.clone();
            let notifications = notifications(&series.raw);
            items.push(update_item(&pgp, &keys, series, &event, notifications)?);
            let recurrence = Recurrence::new(&event, &floating()).map_err(sdk)?;
            for (moment, fields) in &split.edits {
                // An occurrence the series no longer has (taken out since) gets no edit back.
                let Some(occurrence) = recurrence.occurrence_at(*moment).map_err(sdk)? else { continue };
                items.push(edit_item(&pgp, &keys, &event, conference.as_ref(), *moment, &occurrence, fields)?);
            }
            self.sync_all(calendar_id, &bootstrap, items).await?;
            Ok(())
        })
        .await
    }

    /// Who the occurrence at `moment` of the event `event_id` is, for putting it back once deleted alone: its
    /// series' UID, its own moment (a single edit names its occurrence itself), whether it is a single edit, and
    /// whether it is its series' first (known of the series' own occurrences only).
    pub(in crate::calendar) async fn occurrence_named(
        &self,
        calendar_id: &str,
        event_id: &str,
        moment: Moment,
    ) -> Result<(String, Moment, bool, bool), MailError> {
        let event_id = &self.resolved(calendar_id, event_id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let event: CalendarEvent = serde_json::from_value(raw).map_err(sdk)?;
        let vevent = keys.decrypt(self, &pgp, &bootstrap, &event).await?;
        let zone = floating();
        let edited = Recurrence::overridden_moment(&vevent, &zone).map_err(sdk)?;
        let first = edited.is_none() && vevent.rrule.is_some() && Recurrence::new(&vevent, &zone).map_err(sdk)?.is_first(moment);
        Ok((uid_text(&vevent), edited.unwrap_or(moment), edited.is_some(), first))
    }

    /// Puts back the occurrence at `moment` of the series `uid` that was deleted alone, its EXDATE taken off, and
    /// with `edit` its single edit made again: what undoes [`Self::delete_occurrences`] with [`Occurrences::This`].
    /// An occurrence the series has already asks Proton nothing for the series.
    pub async fn restore_occurrence(&self, calendar_id: &str, uid: &str, moment: Moment, edit: Option<&EventFields>) -> Result<(), MailError> {
        self.editing(async move {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let bootstrap = self.bootstrap(calendar_id).await?;
            let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
            let chain = self.chain(calendar_id, uid).await?;
            let series = self.series_in(&pgp, &keys, &bootstrap, &chain).await?.ok_or_else(no_occurrence)?;
            let series_id = series.raw["ID"].as_str().unwrap_or_default().to_owned();
            let target = at_moment(&series.vevent, moment, &floating())?;
            let mut event = series.vevent.clone();
            if without(&mut event.exdates, &target) {
                let notifications = notifications(&series.raw);
                let item = update_item(&pgp, &keys, series, &event, notifications)?;
                self.sync_all(calendar_id, &bootstrap, vec![item]).await?;
            }
            if let Some(edit) = edit {
                self.update_occurrences(calendar_id, &series_id, moment, Occurrences::This, edit).await?;
            }
            Ok(())
        })
        .await
    }

    /// A single edit made for the occurrence at `moment` of `series`, saying `fields`.
    #[allow(clippy::too_many_arguments, reason = "the parts of one request, each made once by the caller")]
    async fn single_edit<P: PGPProviderSync>(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        keys: &Keys<P>,
        series: Opened<P>,
        moment: Moment,
        fields: &EventFields,
    ) -> Result<String, MailError> {
        let zone = floating();
        let recurrence = Recurrence::new(&series.vevent, &zone).map_err(sdk)?;
        let occurrence = found(&recurrence, moment)?;
        let mut parent = series.vevent.clone();
        let mut items = Vec::new();
        if parent.sequence.is_none() {
            // "We need to add the sequence to the old event as well, otherwise the API will complain."
            parent.sequence = Some(ical::Sequence::from(0));
            let notifications = notifications(&series.raw);
            let conference = series.conference.clone();
            items.push(update_item(pgp, keys, series, &parent, notifications)?);
            items.push(edit_item(pgp, keys, &parent, conference.as_ref(), moment, &occurrence, fields)?);
        } else {
            items.push(edit_item(pgp, keys, &parent, series.conference.as_ref(), moment, &occurrence, fields)?);
        }
        made(&self.sync_all(calendar_id, bootstrap, items).await?)
    }

    /// The series of a chain, opened, if it is still there.
    async fn series_in<P: PGPProviderSync>(
        &self,
        pgp: &P,
        keys: &Keys<P>,
        bootstrap: &CalendarBootstrap,
        chain: &[Linked],
    ) -> Result<Option<Opened<P>>, MailError> {
        match chain.iter().find(|linked| !linked.recurrence_id) {
            Some(series) => self.open_event(pgp, keys, bootstrap, series.raw.clone(), WITH_ATTENDEES).await.map(Some),
            None => Ok(None),
        }
    }

    /// A chain's single edits for occurrences at `cut` or later: each one's ID, its occurrence's moment and what it
    /// says, for Undo to make it again.
    async fn edits_from<P: PGPProviderSync>(
        &self,
        pgp: &P,
        keys: &Keys<P>,
        bootstrap: &CalendarBootstrap,
        chain: &[Linked],
        cut: Moment,
    ) -> Result<Vec<(String, Moment, EventFields)>, MailError> {
        let zone = floating();
        let mut edits = Vec::new();
        for linked in chain.iter().filter(|linked| linked.recurrence_id) {
            let event: CalendarEvent = serde_json::from_value(linked.raw.clone()).map_err(sdk)?;
            let (vevent, texts) = keys.decrypt_parts(self, pgp, bootstrap, &event).await?;
            if let Some(moment) = Recurrence::overridden_moment(&vevent, &zone).map_err(sdk)?.filter(|moment| *moment >= cut) {
                edits.push((linked.id.clone(), moment, fields_of(&vevent, &linked.raw, &texts)?));
            }
        }
        Ok(edits)
    }
}

/// The zone floating times are read in: the person's own.
fn floating() -> TimeZone {
    TimeZone::system()
}

fn no_occurrence() -> MailError {
    MailError::Sdk("the series has no occurrence then; it may have changed".to_owned())
}

fn found(recurrence: &Recurrence, moment: Moment) -> Result<Occurrence, MailError> {
    recurrence.occurrence_at(moment).map_err(sdk)?.ok_or_else(no_occurrence)
}

fn notifications(raw: &Value) -> Value {
    raw.get("Notifications").cloned().unwrap_or(Value::Null)
}

/// What ending `series` at a cut takes from it: its rule, and the single edits `edits` deleted from the cut on.
fn series_split<P: PGPProviderSync>(series: &Opened<P>, edits: Vec<(String, Moment, EventFields)>) -> Option<Split> {
    let rule = series.vevent.rrule.clone().map(super::rule_text)?;
    let series_id = series.raw["ID"].as_str()?.to_owned();
    Some(Split { series_id, rule, edits: edits.into_iter().map(|(_, moment, fields)| (moment, fields)).collect() })
}

/// The change that makes the single edit of `parent`'s occurrence at `moment` (`occurrence` as the series has it)
/// say `fields`: the series' UID, a RECURRENCE-ID naming the occurrence, no rule (`createSingleRecurrence`).
#[allow(clippy::too_many_arguments, reason = "the parts of one change, each made once by the caller")]
fn edit_item<P: PGPProviderSync>(
    pgp: &P,
    keys: &Keys<P>,
    parent: &ical::VEvent,
    parent_conference: Option<&cera_calendar::conference::Conference>,
    moment: Moment,
    occurrence: &Occurrence,
    fields: &EventFields,
) -> Result<Value, MailError> {
    let zone = floating();
    let mut child = parent.clone();
    written(&mut child, fields)?;
    child.rrule = None;
    child.exdates.clear();
    child.recurrence_id = Some(ical::RecurrenceId::from(at_moment(parent, moment, &zone)?));
    // `withUpdatedDtstampAndSequence`, against the occurrence as the series has it.
    let moved = !same_times(&fields.when, &occurrence.when);
    let sequence = parent.sequence.as_ref().map_or(0, |sequence| sequence.value);
    child.sequence = Some(ical::Sequence::from(if moved { sequence + 1 } else { sequence }));
    child.dtstamp = Some(now_stamp()?);
    // `getHasUpdatedInviteData`: the same words and times as the series make it personal.
    let personal = !moved
        && child.summary == parent.summary
        && child.description == parent.description
        && child.location == parent.location
        && fields.conference.as_ref() == parent_conference;
    create_item(pgp, keys, &child, fields.conference.as_ref(), reminders_json(fields.reminders.as_ref()), personal)
}

/// An occurrence's times as a window writes them.
fn times(when: &recurrence::When) -> When {
    match when {
        recurrence::When::AllDay { first, last } => When::AllDay { first: *first, last: *last },
        recurrence::When::Timed { start, end } => When::Timed { start: start.clone(), end: end.clone() },
    }
}

fn same_times(written: &When, occurrence: &recurrence::When) -> bool {
    match (written, occurrence) {
        (When::AllDay { first, last }, recurrence::When::AllDay { first: was_first, last: was_last }) => {
            first == was_first && last == was_last
        }
        (When::Timed { start, end }, recurrence::When::Timed { start: was_start, end: was_end }) => {
            start.timestamp() == was_start.timestamp() && end.timestamp() == was_end.timestamp()
        }
        _ => false,
    }
}

/// The series' own times, moved as far as one of its occurrences was moved from `was` to `now` (as the web
/// calendar's `updateAllRecurrence`): its first day by as many days, at the occurrence's new time of day, as long
/// as the occurrence now is.
fn shifted(series: &ical::VEvent, was: &recurrence::When, now: &When) -> Result<When, MailError> {
    let first_day = match super::when(series)? {
        When::AllDay { first, .. } => first,
        When::Timed { start, .. } => start.date(),
    };
    let was_day = match was {
        recurrence::When::AllDay { first, .. } => *first,
        recurrence::When::Timed { start, .. } => start.date(),
    };
    match now {
        When::AllDay { first, last } => {
            let moved = first_day.checked_add(*first - was_day).map_err(sdk)?;
            Ok(When::AllDay { first: moved, last: moved.checked_add(*last - *first).map_err(sdk)? })
        }
        When::Timed { start, end } => {
            let moved = first_day.checked_add(start.date() - was_day).map_err(sdk)?;
            let new_start = moved.to_datetime(start.time()).to_zoned(start.time_zone().clone()).map_err(sdk)?;
            let length = end.timestamp().duration_since(start.timestamp());
            let new_end = new_start.timestamp().checked_add(length).map_err(sdk)?.to_zoned(end.time_zone().clone());
            Ok(When::Timed { start: new_start, end: new_end })
        }
    }
}

/// The occurrence at `moment` named in the form of the event's start, as EXDATE and RECURRENCE-ID name it
/// (`toExdate`): a date for an all-day event, else the wall time in the start's zone.
fn at_moment(event: &ical::VEvent, moment: Moment, floating: &TimeZone) -> Result<ical::DateOrDt, MailError> {
    let start = event.dtstart.as_ref().map(|start| start.value.clone()).ok_or_else(|| MailError::Sdk("the event has no start".to_owned()))?;
    match (&start, moment) {
        (ical::DateOrDt::Date(_), Moment::Day(day)) => Ok(ical::Date::from(day).into()),
        (ical::DateOrDt::DateTime(at), Moment::At(timestamp)) => {
            let zone = start_zone(&start, floating)?;
            let here = timestamp.to_zoned(zone);
            Ok(ical::DateTime { date: here.date().into(), time: here.time().into(), form: at.form.clone() }.into())
        }
        _ => Err(no_occurrence()),
    }
}

fn start_zone(start: &ical::DateOrDt, floating: &TimeZone) -> Result<TimeZone, MailError> {
    let zone = Zoned::try_from(start.clone()).map_err(sdk)?.time_zone().clone();
    Ok(if zone.is_unknown() { floating.clone() } else { zone })
}

fn exdate(event: &ical::VEvent, moment: Moment, floating: &TimeZone) -> Result<ical::ExDate, MailError> {
    Ok(match at_moment(event, moment, floating)? {
        ical::DateOrDt::Date(day) => ical::ExDate::Dates(vec![day]),
        ical::DateOrDt::DateTime(at) => ical::ExDate::DateTimes(at.form, vec![(at.date, at.time)]),
    })
}

/// `exdates` without the occurrence `target` names (as [`at_moment`] names it); whether one was taken off.
fn without(exdates: &mut Vec<ical::ExDate>, target: &ical::DateOrDt) -> bool {
    let before = exdates.clone();
    for exdate in exdates.iter_mut() {
        match (exdate, target) {
            (ical::ExDate::Dates(days), ical::DateOrDt::Date(day)) => days.retain(|kept| kept != day),
            (ical::ExDate::DateTimes(_, times), ical::DateOrDt::DateTime(at)) => {
                times.retain(|(date, time)| !(*date == at.date && *time == at.time));
            }
            _ => {}
        }
    }
    exdates.retain(|exdate| match exdate {
        ical::ExDate::Dates(days) => !days.is_empty(),
        ical::ExDate::DateTimes(_, times) => !times.is_empty(),
    });
    *exdates != before
}

/// Ends the series before the occurrence at `cut` (`deleteFutureRecurrence`): a COUNT that stops short of it, or an
/// UNTIL at the end of the day before, in the start's zone, written in UTC (`getUntilProperty`).
fn ended(event: &mut ical::VEvent, cut: Moment, recurrence: &Recurrence, floating: &TimeZone) -> Result<(), MailError> {
    let Some(rule) = event.rrule.as_mut() else { return Ok(()) };
    if rule.value.count.is_some() {
        // COUNT counts the occurrences an EXDATE leaves out too (RFC 5545, 3.8.5.3).
        let number = recurrence.number_of(cut).map_err(sdk)?.ok_or_else(no_occurrence)?;
        if number <= 1 {
            event.rrule = None;
        } else {
            rule.value.count = Some(number - 1);
        }
        return Ok(());
    }
    let start = event.dtstart.as_ref().map(|start| start.value.clone()).ok_or_else(|| MailError::Sdk("the event has no start".to_owned()))?;
    rule.value.until = Some(match (&start, cut) {
        (ical::DateOrDt::Date(_), Moment::Day(day)) => ical::DateOrDt::Date(day.yesterday().map_err(sdk)?.into()),
        (ical::DateOrDt::DateTime(_), Moment::At(at)) => {
            let zone = start_zone(&start, floating)?;
            let day_before = at.to_zoned(zone.clone()).date().yesterday().map_err(sdk)?;
            let end = day_before.at(23, 59, 59, 0).to_zoned(zone).map_err(sdk)?.with_time_zone(TimeZone::UTC);
            ical::DateOrDt::DateTime(ical::DateTime::<ical::UtcOrLocalForm>::try_from(end).map_err(sdk)?)
        }
        _ => return Err(no_occurrence()),
    });
    Ok(())
}

/// The new series' rule (`getComponentWithUpdatedRrule`): a COUNT left as it was counts from the new start, so the
/// two series have as many occurrences as the one had; an UNTIL before the new start moves to its day's end.
fn following_rule(new: &mut ical::VEvent, old: Option<&ical::RRule>, number: u32) -> Result<(), MailError> {
    let Some(rule) = new.rrule.as_mut() else { return Ok(()) };
    if let Some(count) = rule.value.count {
        if old.and_then(|old| old.value.count) == Some(count) {
            match count.checked_sub(number - 1).filter(|count| *count >= 1) {
                Some(count) => rule.value.count = Some(count),
                None => new.rrule = None,
            }
        }
        return Ok(());
    }
    let Some(until) = rule.value.until else { return Ok(()) };
    let start = new.dtstart.as_ref().map(|start| start.value.clone()).ok_or_else(|| MailError::Sdk("the event has no start".to_owned()))?;
    let start_zoned = Zoned::try_from(start.clone()).map_err(sdk)?;
    let until_zoned = Zoned::try_from(until).map_err(sdk)?;
    if start_zoned.timestamp() > until_zoned.timestamp() {
        rule.value.until = Some(match &start {
            ical::DateOrDt::Date(day) => ical::DateOrDt::Date(*day),
            ical::DateOrDt::DateTime(_) => {
                let end = start_zoned.date().at(23, 59, 59, 0).to_zoned(start_zoned.time_zone().clone()).map_err(sdk)?;
                ical::DateOrDt::DateTime(ical::DateTime::<ical::UtcOrLocalForm>::try_from(end.with_time_zone(TimeZone::UTC)).map_err(sdk)?)
            }
        });
    }
    Ok(())
}

/// The new series' UID (`getFutureRecurrenceUID`): the old one with the occurrence's start before its `@`, any such
/// mark of an earlier split dropped, and cut to Proton's 191 characters from the end. The month is written from 0,
/// as the web calendar writes it, so the two make the same UID.
fn following_uid(old: &str, when: &recurrence::When) -> String {
    let mark = match when {
        recurrence::When::AllDay { first, .. } => format!("R{:04}{:02}{:02}", first.year(), first.month() - 1, first.day()),
        recurrence::When::Timed { start, .. } => format!(
            "R{:04}{:02}{:02}T{:02}{:02}{:02}",
            start.year(),
            start.month() - 1,
            start.day(),
            start.hour(),
            start.minute(),
            start.second()
        ),
    };
    let (before, after) = old.rfind('@').map_or((old, ""), |at| old.split_at(at));
    let uid = format!("{}_{mark}{after}", without_marks(before));
    let skip = uid.chars().count().saturating_sub(UID_LENGTH);
    uid.chars().skip(skip).collect()
}

/// `MAX_CHARS_API.UID`.
const UID_LENGTH: usize = 191;

/// A UID's start without the marks of earlier splits (`_R` and 8 digits, maybe `T` and 6 more) at its end.
fn without_marks(mut before: &str) -> &str {
    loop {
        let Some(at) = before.rfind("_R") else { return before };
        let mark = &before[at + 2..];
        let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        let is_mark = match mark.len() {
            8 => digits(mark),
            15 => digits(&mark[..8]) && mark.as_bytes()[8] == b'T' && digits(&mark[9..]),
            _ => false,
        };
        if !is_mark {
            return before;
        }
        before = &before[..at];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_following_series_is_named_as_the_web_calendar_names_it() {
        let start = jiff::civil::date(2026, 12, 28).at(10, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
        let timed = recurrence::When::Timed { start: start.clone(), end: start };
        assert_eq!(following_uid("abc@proton.me", &timed), "abc_R20261128T100000@proton.me");
        assert_eq!(following_uid("abc_R20261028T090000_R20261101@proton.me", &timed), "abc_R20261128T100000@proton.me");
        assert_eq!(following_uid("no-at", &timed), "no-at_R20261128T100000");
        let day = jiff::civil::date(2027, 1, 4);
        assert_eq!(following_uid("x_Rnot@y", &recurrence::When::AllDay { first: day, last: day }), "x_Rnot_R20270004@y");
        let long = format!("{}@proton.me", "a".repeat(200));
        assert_eq!(following_uid(&long, &timed).chars().count(), UID_LENGTH);
    }
}
