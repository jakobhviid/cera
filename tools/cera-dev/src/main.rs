//! A command line over `cera-core`, for checking the core end to end with no window (ARCHITECTURE.md, "What Cera
//! adds in Rust"). It keeps its own folders and sessions, never the app's, so the two never rotate one refresh
//! token: `$CERA_DEV_HOME`, or `cera-dev` in the XDG data and cache folders.
//!
//! Only the lab's accounts, never a person's (AGENTS.md).

mod keyring;
mod lab;
mod wire;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use std::time::Duration;

use cera_core::core::{Core, OpenAccount, Paths, Server};
use cera_core::sign_in::{POLL_INTERVAL, SIGN_IN_TIMEOUT};

const USAGE: &str = "\
usage:
  cera-dev sign-in              sign an account in through Proton's page in a browser, and open it
  cera-dev accounts             list the accounts kept, and open each from its session
  cera-dev sign-out <account>   end the account's session at Proton and remove it and its mail (a lab account then
                                needs a new sign-in, which Proton may meet with a CAPTCHA)
  cera-dev sign-in-url <code>   the page's address for a device code
  cera-dev inbox <account>      the newest messages in the account's inbox
  cera-dev sender-pictures <account>
                                the picture each of the inbox's newest rows gets, and from where (a contact's
                                photo, Proton's logo, a website icon, initials), as the list asks for it
  cera-dev why-picture <account> <id>...
                                why each message's sender gets the picture it does: the rule or step that decided
                                (not checked, not known and why, no icon found until when, not searched yet, ...),
                                with the organisation's domain it was judged by, never the address; asks what a
                                row would ask (`inbox`, `messages` and `search` give the IDs)
  cera-dev account-picture <account>
                                the picture the account is drawn with, and from where (chosen in Cera, Proton's
                                logo, the domain's website icon, the person's own contact or Libravatar, initials)
  cera-dev website-icon <account> <domain>...
                                searches each domain's website icon as the fill does (its home page's declared
                                icons from this computer, then DuckDuckGo through Proton's image proxy), and keeps it
  cera-dev proxy <account> <url>...
                                what Proton's image proxy answers for each address, two seconds apart: its type,
                                size and first bytes (a site's icon or page, for the website icons' search)
  cera-dev places <account>     the account's system places, folders and labels, with their counts
  cera-dev reading <account>    how the account reads mail at Proton: conversation mode, Categories
  cera-dev make-folder <account> <name> <colour>
  cera-dev make-label <account> <name> <colour>
                                make a folder or label in one of Proton's colours (#rrggbb; an unknown one lists them)
  cera-dev delete-place <account> <id>
                                delete a folder or label; its messages stay in All Mail
  cera-dev typed <text> [--field snooze|schedule|expiration] [--free] [--at <moment>] [--twelve] [--month-first]
                                the rows a time typed gives in a field (docs/design/typed-times.md), as Snooze's
                                level shows them: each reading, Proton's own times where one is, the dimmed row, the
                                dim line; --free a plan with no custom times, --at a moment (2026-12-30T15:00, in this
                                computer's zone) instead of now. Asks nothing, of Proton or the store
  cera-dev find <account> <words> [proton]
                                what the search field suggests: the search, tokens, mail on this computer, and
                                with proton the one page a pause in typing asks Proton for
  cera-dev to-me <account> <place>
                                a place's mail where one of the account's addresses is in To or Cc
  cera-dev search <account> <words>
                                the newest messages that match, from the store and Proton
  cera-dev messages <account> <place>
                                the newest messages in a place
  cera-dev act <account> <what> <id>
                                do something to a message and wait for Proton: read, unread, star, unstar,
                                move:<place>, label:<place>, unlabel:<place>, delete:<place>
  cera-dev act-thread <account> <place> <what> <id>
                                the same to a thread, as shown in a place
  cera-dev read <account> <id>  a message's body, decrypted
  cera-dev open <account> <id> [remote]
                                a message's body cleaned for reading, its notices, and remote content if asked
  cera-dev send <account> <to> <subject> <body>
                                send a plain message, and wait until Proton has it
  cera-dev undo <account> <id>  take back a message sent moments ago, while Proton holds it
  cera-dev save-draft <account> <to> <subject> <body>
                                save a draft, and wait until Proton has it: plain, or HTML
                                as Proton keeps it when the body starts with <
  cera-dev save-plain-draft <account> <to> <subject> <body>
                                save a draft written as plain text, and wait until Proton has it
  cera-dev draft <account> <id> a draft's recipients, subject and body
  cera-dev send-draft <account> <id>
                                send a saved draft
  cera-dev request-read-receipt <account> <id>
                                make a saved draft ask for a read receipt (Request Read Receipt), and
                                wait until Proton has it
  cera-dev discard-draft <account> <id>
                                discard a draft, here and at Proton
  cera-dev attach-picture <account> <id> <path>
                                put a picture at the end of a draft's body, and wait until Proton has it
  cera-dev attach <account> <id> <path>
                                attach a file to a draft, as a file and not in the body, and wait until Proton has it
  cera-dev files <account> <message> [folder]
                                the files a message carries; with a folder, each decrypted and copied into it

  cera-dev threads <account> [place]
                                the newest threads in the account's inbox, or in a place (its ID)
  cera-dev thread <account> <id>
                                a thread's messages, oldest first
  cera-dev signature <account> [<address id> <html>]
                                each address's signature as Proton keeps it (HTML, from the store), or set one at
                                Proton as Preferences does (put it back afterwards)
  cera-dev reply-start <account> <message> [reply|reply-all|forward] [no-signature]
                                how a reply or a forward begins (its blocks, in order), as the composer is given it,
                                with nothing saved and no draft left
  cera-dev reply <account> <message> <body>
                                reply to a message's sender, in its thread
  cera-dev calendars <account>  the account's calendars, each with whether Proton shows it and whether it can be written
  cera-dev calendar-settings <account> [week-numbers on|off]
                                the account's calendar settings at Proton Cera follows, or change Show Week Numbers
  cera-dev calendar-details <account> <calendar>
                                a calendar's name, colour, description, default event length and notifications
  cera-dev show-calendar <account> <calendar> on|off
                                show or hide a calendar at Proton (its Display, as the web calendar's check writes it)
  cera-dev create-calendar <account> [<name> <colour>]
                                makes a calendar (#rrggbb), or without a name the account's first
                                one as Proton's web calendar makes it; prints its ID
  cera-dev new-calendar <account> <name> <colour>
                                makes a calendar as New Calendar… does (its defaults, the default
                                calendar for one with none); prints its ID
  cera-dev subscribe <account> <url>
                                subscribes to a calendar's address, as Subscribe to Calendar… does
  cera-dev holidays <account>   how many holiday calendars Proton lists, and the system zone's
  cera-dev add-holidays <account> <directory id>
                                joins one of Proton's holiday calendars
  cera-dev remove-holidays <account> <calendar>
                                removes a holiday calendar (Proton asks no password for it)
  cera-dev delete-calendar <account> <calendar>
                                removes a calendar a test made, one of its own or a subscription by address, as
                                Proton's web calendar does, after unlocking Proton's password scope once with the
                                account's password and authenticator code (lab accounts only: read from .env.local,
                                from $CERA_LAB_ENV or the folders up from here, never printed; not with CERA_LOG set)
  cera-dev export <account> <calendar> <file>
                                writes the calendar as an .ics file, as Export… makes it
  cera-dev import <account> <calendar> <file> [--send]
                                reads an .ics file as Import… reads it, and with --send adds its events
  cera-dev sharing <account> <calendar>
                                who and what one's own calendar is shared with, as Share… reads it
                                (on a free plan, the web calendar's upgrade notice, asking nothing)
  cera-dev week <account> [<from> <days>]
                                this week's occurrences in every calendar, in the local zone,
                                or those of <days> days from the day <from>, each calendar caught up first
  cera-dev create-event <account> <calendar> <title> <start> <end> [rule] [reminders] [attendees]
                                makes an event: 2026-12-28T10:00[Europe/Copenhagen] (or in the
                                local zone without one), or 2026-12-28 for all day; a rule as
                                FREQ=WEEKLY (or -), reminders as minutes before, @ for by email: 15,1440@
                                (or -), attendees as addresses, ? after one for optional: a@x,b@y?
                                (each is mailed the invitation); CERA_DEV_LOCATION=<text> gives it a
                                place, a meeting link included (https://meet.google.com/abc-defg-hij)
  cera-dev event <account> <calendar> <event>
                                what an event says, its calendar caught up first
  cera-dev update-event <account> <calendar> <event> <title> <start> <end> [attendees]
                                changes an event the same way (its place, words, rule and reminders
                                kept, and its attendees unless given, - for none; each mailed the
                                update, invitation or cancellation it makes)
  cera-dev delete-event <account> <calendar> <event>
                                deletes an event
  cera-dev move-event <account> <calendar> <event> <to calendar>
                                moves an event to another calendar, and prints its ID there
  cera-dev delete-occurrence <account> <calendar> <event> <start> this|following|all
                                deletes one occurrence of a repeating event (by its start, as
                                week prints it), or it and the following ones, or the series
  cera-dev change-occurrence <account> <calendar> <event> <start> this|following|all <title> [<start> <end>]
                                retitles (and moves) one occurrence, or it and the following
                                ones, or the series from it; prints the ID of the event that says it
  cera-dev invitation <account> <message>
                                the invitation or event reminder a message holds, if any
  cera-dev answer-invitation <account> <message> yes|maybe|no
                                answers the invitation in a message (mails the organizer)
  cera-dev invitations <account>
                                the invitations waiting for an answer, as the Invitations row lists them
  cera-dev answer-event <account> <calendar> <event> yes|maybe|no
                                answers an invitation in the calendar, as the popover does (mails the
                                organizer; an answer given already sends nothing)
  cera-dev invitation-message <account> <calendar> <event>
                                the message an invitation came in, as Show Invitation in Mail finds it
  cera-dev alarms <account> <calendar> <from> <to>
                                Proton's alarms of a calendar in a range, as it gives them
  cera-dev apply-reply <account> <message>
                                puts an attendee's answer by mail into the event you organize
  cera-dev senders <account>    the addresses a new draft can go from, its own first
  cera-dev contacts <account>   the account's contacts, caught up on Proton's events first
  cera-dev fill-cards <account> fetches the cards of the contacts the store has none for, then the
                                pictures on the web the cards name (through Proton's image proxy), paced,
                                as the app does at start-up, and says what it asked
  cera-dev poll <account>       brings the kept calendar ranges up to date from each calendar's
                                change log, and says which changed
  cera-dev reminders <account> [hours]
                                the reminders of every calendar in the next hours (24 at most 47)
  cera-dev contact <account> <id>
                                one contact's card, caught up on Proton's events first
  cera-dev contact-cards <account> <id>
                                the contact's cards as Proton keeps them, each decrypted, with its kind
                                (signed, encrypted and signed, clear): which card holds which property
  cera-dev contact-encryption <account> <id>
                                each address of a contact as the card's Encryption section says it: Proton's or not, the keys
                                pinned, and the words shown (from the store alone)
  cera-dev create-contact <account> <name> [email | adr:street|code|city|region|country | bday:YYYY-MM-DD | photo:<jpeg> | photo-url:<url> | card:<file> ...]
                                makes a contact; card: adds the file's vCard lines as written (a vCard 3
                                PHOTO, as another client writes one); nophoto takes a change's picture away;
                                also n:prefix|first|middle|last|suffix, title:, role:, org:name|department,
                                nick:, url:, anniv:YYYY-MM-DD, gender:, lang:, tz: (an empty name: the one the
                                parts make)
  cera-dev update-contact <account> <id> <name> [the same...]
                                changes a contact's name and email addresses (and the rest, if given),
                                keeping the rest and any change made elsewhere since; the name - keeps it
  cera-dev delete-contact <account> <id>
                                deletes a contact
  cera-dev groups <account>     the account's contact groups, and how many addresses each holds
  cera-dev create-group <account> <name> <colour>
                                makes a contact group in one of Proton's colours (#RRGGBB)
  cera-dev group <account> <contact> <group> in|out
                                puts a contact's addresses in a group, or takes them out
  cera-dev delete-group <account> <group>
                                deletes a contact group; its addresses stay
  cera-dev calendar-changes <account> <calendar> [since]
                                the calendar's newest change point, or what changed since one
  cera-dev reaches <account>    whether the account's session reaches Mail, Calendar and Contacts
  cera-dev filters <account>    the account's mail filters at Proton, in order: on or off, and builder or Sieve
  cera-dev delete-filter <account> <id>
                                delete a mail filter at Proton (to clean up one a check made)
  cera-dev auto-reply <account> the account's auto-reply at Proton: on or off, its kind and window
  cera-dev pass-access <account>
                                what Proton Pass says to the account's session (one read): its code, and the plan's
                                vault and alias limits, for Hide-My-Email aliases
  cera-dev meet-check <account> <calendar>
                                makes a Proton Meet link, checks it as Proton's apps use it (its key and name, a
                                guest's proof, an event a month ahead with it) and deletes the event and the meeting
                                (lab accounts only); the link's password is never printed
  cera-dev booking-pages <account> [record]
                                the account's booking pages (one read), whether its plan may make one, and the
                                answer's shape against the recorded one; record writes the shape anew (lab accounts
                                only); a page's link is shown without its secret
  cera-dev contract <account> [record] [writes]
                                Proton's answers to Cera's own requests against the recorded shapes (lab accounts
                                only); record writes the shapes anew; writes makes and deletes an event too
  cera-dev mail-settings <account> [<setting> <value>]
                                the account's settings at Proton that Preferences show, or change one:
                                conversations, sender-images, sign-external, attach-public-key, remote-content,
                                embedded-images, block-trackers, usage-diagnostics (on|off), undo-send (seconds)
  cera-dev diagnostics <account> [on|off]
  cera-dev pace <account>
                                whether the account lets Proton collect usage diagnostics, or change it
  cera-dev poll-interval <account> <seconds> <for> <then> <for>
                                keep the account open, its event loop polling every <seconds> for <for> seconds,
                                then every <then> for <for>; the log shows each poll with
                                CERA_LOG=info,mail_muon::client::middleware::logging=debug

  cera-dev bond-preview <main> <follower>
                                what copying <main>'s contacts to <follower> would do (Copy Contacts To), from the
                                stores alone
  cera-dev bond-backup <account>
                                back up every contact of the account for the bond, pictures in the file
  cera-dev bond-backups         the bond's backups, newest first
  cera-dev bond-remove-backup <file>
                                remove one of the bond's backups
  cera-dev bond-restore <account> <file>
                                put the account's contacts back as a backup has them
  cera-dev bond-join <main> <follower> bring|delete [only <prefix>]
                                make <follower> follow <main> (backups of both made in the last hour), its own
                                contacts brought into <main> or deleted; with only, the bond touches contacts whose
                                name starts with <prefix> alone (for the lab accounts' live check)
  cera-dev bond-run <main> <follower> [only <prefix>]
                                run the bond until it is in step, at its pace (a batch every two minutes in the first
                                copy), printing each run and its requests
  cera-dev bond-progress <main> <follower> [only <prefix>]
                                how far the follower is, and what was added or changed in it outside Cera
  cera-dev bond-leave <follower> keep|remove [only <prefix>]
                                turn the follower off, its copies kept as ordinary cards or removed
  cera-dev bond-area <account>...
                                the one contacts area of the accounts as the windows read it: whom each follows and
                                how many contacts it shows (a follower's copies left out); CERA_DEV_NAMES=<prefix>
                                lists the names shown that start with it
  CERA_DEV_APP=1 cera-dev ...   on a lab VM only: work on the GNOME app's own folders and keyring while it is closed
                                (a bond made so is the app's, and its runner goes on with it at the next start)

  cera-dev serve <socket>       start the core process as the Mac's apps reach it (every kept account opened) and
                                serve its wire at <socket> until Enter or the end of input
  cera-dev wire <socket> [mark-read <account> <id>...]
                                connect to a core process's wire as a tool and print the accounts and the sidebar's
                                places as an app gets them; with mark-read, mark messages read through it and print
                                the answer and the places after

<account> is an account's address, name or Proton user ID. --requests before a command prints, when it ends, the
requests it sent to Proton for each account, by kind (the request guard's counts; ARCHITECTURE.md, \"The request
guard\").";

/// The guard of the core a command opened, kept when `--requests` asks for its counts.
static GUARD: std::sync::OnceLock<Arc<cera_core::guard::Guard>> = std::sync::OnceLock::new();
static REQUESTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn main() -> ExitCode {
    // A panic says where it was, always: "task 64 was cancelled" after `update-event` (2026-12-29) had no backtrace to
    // find the join that panicked by, and nobody ran the command again with `RUST_BACKTRACE=1`.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        default(panic);
        eprintln!("backtrace of the panic:\n{}", std::backtrace::Backtrace::force_capture());
    }));
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|first| first == "--requests") {
        args.remove(0);
        REQUESTS.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = command(&args);
    if let Some(guard) = GUARD.get() {
        print_requests(guard);
    }
    code
}

/// The requests the command sent to Proton, per account and by kind, on stderr.
fn print_requests(guard: &cera_core::guard::Guard) {
    for account in guard.accounts() {
        let sent = guard.sent(&account);
        let total: usize = sent.iter().map(|(_, count)| count).sum();
        eprintln!("requests to Proton for {account}: {total}");
        for (kind, count) in sent {
            eprintln!("  {count:>5} {kind}");
        }
    }
    let stops = guard.stops_made();
    if !stops.is_empty() {
        eprintln!("the request guard stopped: {stops:?}");
    }
}

fn command(args: &[&str]) -> ExitCode {
    match args[..] {
        ["sign-in-url", code] => match cera_core::sign_in::DeviceCode::parse(code) {
            Ok(code) => {
                println!("{}", code.sign_in_url());
                ExitCode::SUCCESS
            }
            Err(error) => fail(error),
        },
        ["sign-in"] => run(sign_in()),
        ["serve", socket] => run(wire::serve(socket)),
        ["wire", socket] => run(wire::show(socket, None)),
        ["wire", socket, "mark-read", account, ref ids @ ..] if !ids.is_empty() => {
            match ids.iter().map(|id| id.parse()).collect::<Result<Vec<u64>, _>>() {
                Ok(ids) => run(wire::show(socket, Some((account, ids)))),
                Err(_) => fail("mark-read <account> <id>...: message IDs"),
            }
        }
        ["accounts"] => run(accounts()),
        ["sign-out", account] => run(sign_out(account)),
        ["inbox", account] => run(inbox(account)),
        ["sender-pictures", account] => run(sender_pictures(account)),
        ["account-picture", account] => run(account_picture(account)),
        ["why-picture", account, ref ids @ ..] if !ids.is_empty() => match ids.iter().map(|id| id.parse()).collect::<Result<Vec<u64>, _>>() {
            Ok(ids) => run(why_picture(account, ids)),
            Err(_) => fail("why-picture <account> <id>...: message IDs, as inbox, messages and search print them"),
        },
        ["website-icon", account, ref domains @ ..] if !domains.is_empty() => run(website_icon(account, domains)),
        ["proxy", account, ref urls @ ..] if !urls.is_empty() => run(proxy(account, urls)),
        ["places", account] => run(places(account)),
        ["reading", account] => run(reading(account)),
        ["search", account, words] => run(search(account, words)),
        ["typed", text, ref options @ ..] => typed(text, options),
        ["find", account, words] => run(find(account, words, false)),
        ["to-me", account, place] => match place.parse() {
            Ok(place) => run(to_me(account, place)),
            Err(_) => fail(format!("not a place ID: {place}")),
        },
        ["find", account, words, "proton"] => run(find(account, words, true)),
        ["make-folder", account, name, colour] => run(make_place(account, name, colour, true)),
        ["make-label", account, name, colour] => run(make_place(account, name, colour, false)),
        ["delete-place", account, id] => match id.parse() {
            Ok(id) => run(delete_place(account, id)),
            Err(_) => fail(format!("not a place ID: {id}")),
        },
        ["act-thread", account, place, what, id] => match (place.parse(), parse_act(what), id.parse()) {
            (Ok(place), Some(what), Ok(id)) => run(act_thread(account, place, what, id)),
            _ => fail("act-thread <account> <place> <what> <id>: a place ID, something to do, a thread ID"),
        },
        ["act", account, what, id] => match (parse_act(what), id.parse()) {
            (Some(what), Ok(id)) => run(act(account, what, id)),
            (None, _) => fail(format!("not something to do: {what}")),
            (_, Err(_)) => fail(format!("not a message ID: {id}")),
        },
        ["messages", account, place] => match place.parse() {
            Ok(place) => run(messages(account, place)),
            Err(_) => fail(format!("not a place ID: {place}")),
        },
        ["reaches", account] => run(reaches(account)),
        ["pass-access", account] => run(pass_access(account)),
        ["filters", account] => run(filters(account)),
        ["delete-filter", account, id] => run(delete_filter(account, id)),
        ["auto-reply", account] => run(auto_reply(account)),
        ["pace", account] => run(pace(account)),
        ["mail-settings", account] => run(mail_settings(account, None)),
        ["mail-settings", account, name, value] => match parse_proton_setting(name, value) {
            Some(setting) => run(mail_settings(account, Some(setting))),
            None => fail(format!("not a setting and value: {name} {value}")),
        },
        ["diagnostics", account] => run(diagnostics(account, None)),
        ["diagnostics", account, "on"] => run(diagnostics(account, Some(true))),
        ["diagnostics", account, "off"] => run(diagnostics(account, Some(false))),
        ["threads", account] => run(threads(account, None)),
        ["threads", account, place] => match place.parse() {
            Ok(place) => run(threads(account, Some(place))),
            Err(_) => fail(format!("not a place ID: {place}")),
        },
        ["thread", account, id] => match id.parse() {
            Ok(id) => run(thread(account, id)),
            Err(_) => fail(format!("not a thread ID: {id}")),
        },
        ["signature", account] => run(signatures(account, None)),
        ["signature", account, address, html] => run(signatures(account, Some((address, html)))),
        ["reply-start", account, id, ref rest @ ..] => match id.parse() {
            Ok(id) => run(reply_start(account, id, rest)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["reply", account, id, body] => match id.parse() {
            Ok(id) => run(reply(account, id, body)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["calendars", account] => run(calendars(account)),
        ["delete-calendar", account, calendar] => run(lab::delete_calendar(account, calendar)),
        ["calendar-settings", account] => run(calendar_settings(account, None)),
        ["calendar-details", account, calendar] => run(calendar_details(account, calendar)),
        ["calendar-settings", account, "week-numbers", "on"] => run(calendar_settings(account, Some(true))),
        ["calendar-settings", account, "week-numbers", "off"] => run(calendar_settings(account, Some(false))),
        ["calendar-settings", account, "secondary-zone-shown", state @ ("on" | "off")] => {
            run(set_calendar_setting(account, cera_core::calendar::CalendarSetting::SecondaryZoneShown(state == "on")))
        }
        ["calendar-settings", account, "secondary-zone", "none"] => {
            run(set_calendar_setting(account, cera_core::calendar::CalendarSetting::SecondaryZoneNone))
        }
        ["calendar-settings", account, "secondary-zone", zone] => {
            run(set_calendar_setting(account, cera_core::calendar::CalendarSetting::SecondaryZone((*zone).to_owned())))
        }
        ["calendar-settings", account, "week-start", day] => run(set_week_start(account, day)),
        ["show-calendar", account, calendar, "on"] => run(show_calendar(account, calendar, true)),
        ["show-calendar", account, calendar, "off"] => run(show_calendar(account, calendar, false)),
        ["create-calendar", account] => run(create_calendar(account, None)),
        ["create-calendar", account, name, colour] => run(create_calendar(account, Some((name, colour)))),
        ["new-calendar", account, name, colour] => run(new_calendar(account, name, colour)),
        ["subscribe", account, url] => run(subscribe(account, url)),
        ["holidays", account] => run(holidays(account, None)),
        ["add-holidays", account, calendar] => run(holidays(account, Some(calendar))),
        ["remove-holidays", account, calendar] => run(remove_holidays(account, calendar)),
        ["sharing", account, calendar] => run(sharing(account, calendar)),
        ["export", account, calendar, file] => run(export(account, calendar, file)),
        ["import", account, calendar, file] => run(import(account, calendar, file, false)),
        ["import", account, calendar, file, "--send"] => run(import(account, calendar, file, true)),
        ["week", account] => run(week(account, None)),
        ["week", account, from, days] => run(week(account, Some((from, days)))),
        ["create-event", account, calendar, title, start, end] => {
            run(create_event(account, calendar, None, title, start, end, None, None, None))
        }
        ["create-event", account, calendar, title, start, end, rule] => {
            run(create_event(account, calendar, None, title, start, end, Some(rule), None, None))
        }
        ["create-event", account, calendar, title, start, end, rule, reminders] => {
            run(create_event(account, calendar, None, title, start, end, Some(rule), Some(reminders), None))
        }
        ["create-event", account, calendar, title, start, end, rule, reminders, attendees] => {
            run(create_event(account, calendar, None, title, start, end, Some(rule), Some(reminders), Some(attendees)))
        }
        ["event", account, calendar, event] => run(show_event(account, calendar, event)),
        ["update-event", account, calendar, event, title, start, end] => {
            run(create_event(account, calendar, Some(event), title, start, end, None, None, None))
        }
        ["update-event", account, calendar, event, title, start, end, attendees] => {
            run(create_event(account, calendar, Some(event), title, start, end, None, None, Some(attendees)))
        }
        ["delete-event", account, calendar, event] => run(delete_event(account, calendar, event)),
        ["move-event", account, calendar, event, to] => run(move_event(account, calendar, event, to)),
        ["delete-occurrence", account, calendar, event, at, which] => {
            run(delete_occurrence(account, calendar, event, at, which))
        }
        ["change-occurrence", account, calendar, event, at, which, title] => {
            run(change_occurrence(account, calendar, event, at, which, title, None))
        }
        ["change-occurrence", account, calendar, event, at, which, title, start, end] => {
            run(change_occurrence(account, calendar, event, at, which, title, Some((start, end))))
        }
        ["senders", account] => run(senders(account)),
        ["meet-check", account, calendar] => run(meet_check(account, calendar)),
        ["booking-pages", account] => run(booking_pages(account, false)),
        ["booking-pages", account, "record"] => run(booking_pages(account, true)),
        ["contract", account] => run(contract(account, false, false)),
        ["contract", account, "record"] => run(contract(account, true, false)),
        ["contract", account, "writes"] => run(contract(account, false, true)),
        ["contract", account, "record", "writes"] => run(contract(account, true, true)),
        ["contacts", account] => run(contacts(account)),
        ["fill-cards", account] => run(fill_cards(account)),
        ["bond-preview", main, follower] => run(bond_preview(main, follower)),
        ["bond-backup", account] => run(bond_backup(account)),
        ["bond-backups"] => run(bond_backups()),
        ["bond-remove-backup", file] => run(bond_remove_backup(file)),
        ["bond-restore", account, file] => run(bond_restore(account, file)),
        ["bond-join", main, follower, own @ ("bring" | "delete"), ref only @ ..] => match bond_only(only) {
            Ok(only) => run(bond_join(main, follower, own, only)),
            Err(error) => fail(error),
        },
        ["bond-run", main, follower, ref only @ ..] => match bond_only(only) {
            Ok(only) => run(bond_run(main, follower, only)),
            Err(error) => fail(error),
        },
        ["bond-progress", main, follower, ref only @ ..] => match bond_only(only) {
            Ok(only) => run(bond_progress(main, follower, only)),
            Err(error) => fail(error),
        },
        ["bond-area", ref accounts @ ..] if !accounts.is_empty() => run(bond_area(accounts)),
        ["bond-leave", follower, way @ ("keep" | "remove"), ref only @ ..] => match bond_only(only) {
            Ok(only) => run(bond_leave(follower, way, only)),
            Err(error) => fail(error),
        },
        ["poll", account] => run(poll(account)),
        ["alarms", account, calendar, from, to] => run(alarms(account, calendar, from, to)),
        ["reminders", account] => run(reminders(account, "24")),
        ["reminders", account, hours] => run(reminders(account, hours)),
        ["contact", account, id] => match id.parse() {
            Ok(id) => run(contact(account, id)),
            Err(_) => fail(format!("not a contact ID: {id}")),
        },
        ["contact-cards", account, id] => match id.parse() {
            Ok(id) => run(contact_cards(account, id)),
            Err(_) => fail(format!("not a contact ID: {id}")),
        },
        ["contact-encryption", account, id] => match id.parse() {
            Ok(id) => run(contact_encryption(account, id)),
            Err(_) => fail(format!("not a contact ID: {id}")),
        },
        ["create-contact", account, name, ref emails @ ..] => run(save_contact(account, None, name, emails)),
        ["update-contact", account, id, name, ref emails @ ..] => match id.parse() {
            Ok(id) => run(save_contact(account, Some(id), name, emails)),
            Err(_) => fail(format!("not a contact ID: {id}")),
        },
        ["groups", account] => run(groups(account)),
        ["create-group", account, name, colour] => run(create_group(account, name, colour)),
        ["group", account, contact, group, way @ ("in" | "out")] => match contact.parse() {
            Ok(contact) => run(set_group(account, contact, group, way.eq_ignore_ascii_case("in"))),
            Err(_) => fail(format!("not a contact ID: {contact}")),
        },
        ["delete-group", account, group] => run(delete_group(account, group)),
        ["delete-contact", account, id] => match id.parse() {
            Ok(id) => run(delete_contact(account, id)),
            Err(_) => fail(format!("not a contact ID: {id}")),
        },
        ["calendar-changes", account, calendar] => run(calendar_changes(account, calendar, None)),
        ["calendar-changes", account, calendar, since] => run(calendar_changes(account, calendar, Some(since))),
        ["read", account, id] => match id.parse() {
            Ok(id) => run(read(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["open", account, id] | ["open", account, id, "remote"] => match id.parse() {
            Ok(id) => run(open_message(account, id, args.len() == 4)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["invitation", account, id] => match id.parse() {
            Ok(id) => run(invitation(account, id, None)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["apply-reply", account, id] => match id.parse() {
            Ok(id) => run(apply_reply(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["answer-invitation", account, id, answer] => {
            use cera_core::invitations::Answer;
            let answer = match answer {
                "yes" => Answer::Yes,
                "maybe" => Answer::Maybe,
                "no" => Answer::No,
                _ => return fail(format!("not yes, maybe or no: {answer}")),
            };
            match id.parse() {
                Ok(id) => run(invitation(account, id, Some(answer))),
                Err(_) => fail(format!("not a message ID: {id}")),
            }
        }
        ["invitations", account] => run(invitations(account)),
        ["answer-event", account, calendar, event, answer] => {
            use cera_core::invitations::Answer;
            let answer = match answer {
                "yes" => Answer::Yes,
                "maybe" => Answer::Maybe,
                "no" => Answer::No,
                _ => return fail(format!("not yes, maybe or no: {answer}")),
            };
            run(answer_event(account, calendar, event, answer))
        }
        ["invitation-message", account, calendar, event] => run(invitation_message(account, calendar, event)),
        ["send", account, to, subject, body] => run(send(account, to, subject, body)),
        ["undo", account, id] => match id.parse() {
            Ok(id) => run(undo(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["save-draft", account, to, subject, body] => run(save_draft(account, to, subject, body)),
        ["save-plain-draft", account, to, subject, body] => run(save_plain_draft(account, to, subject, body)),
        ["draft", account, id] => match id.parse() {
            Ok(id) => run(draft(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["send-draft", account, id] => match id.parse() {
            Ok(id) => run(send_draft(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["request-read-receipt", account, id] => match id.parse() {
            Ok(id) => run(request_read_receipt(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["discard-draft", account, id] => match id.parse() {
            Ok(id) => run(discard_draft(account, id)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["files", account, id] => match id.parse() {
            Ok(id) => run(files(account, id, None)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["files", account, id, folder] => match id.parse() {
            Ok(id) => run(files(account, id, Some(folder))),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["attach", account, id, path] => match id.parse() {
            Ok(id) => run(attach(account, id, path)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["attach-picture", account, id, path] => match id.parse() {
            Ok(id) => run(attach_picture(account, id, path)),
            Err(_) => fail(format!("not a message ID: {id}")),
        },
        ["poll-interval", account, every, lasting, then, then_lasting] => {
            let seconds: Result<Vec<u64>, _> = [every, lasting, then, then_lasting].iter().map(|n| n.parse()).collect();
            match seconds.as_deref() {
                Ok(&[every, lasting, then, then_lasting]) => {
                    run(poll_interval(account, [(every, lasting), (then, then_lasting)]))
                }
                _ => fail("the intervals and their lengths are whole seconds"),
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `cera-dev typed`: the rows of a time typed, with no window and no account.
fn typed(text: &str, options: &[&str]) -> ExitCode {
    use cera_core::snoozing::{Level, Plan};
    use cera_core::times::{self, Custom, Purpose, Writing};
    let mut purpose = Purpose::Snooze;
    let mut paid = true;
    let mut at: Option<jiff::Zoned> = None;
    let mut writing = Writing::default();
    let mut rest = options.iter();
    while let Some(option) = rest.next() {
        match *option {
            "--field" => {
                purpose = match rest.next().copied() {
                    Some("snooze") => Purpose::Snooze,
                    Some("schedule") => Purpose::ScheduleSend,
                    Some("expiration") => Purpose::Expiration,
                    other => return fail(format!("--field snooze|schedule|expiration, not {other:?}")),
                }
            }
            "--free" => paid = false,
            "--twelve" => writing.twelve_hour = true,
            "--month-first" => writing.day_first = false,
            "--at" => match rest.next().map(|moment| moment.parse::<jiff::civil::DateTime>().map(|moment| moment.to_zoned(jiff::tz::TimeZone::system()))) {
                Some(Ok(Ok(moment))) => at = Some(moment),
                _ => return fail("--at <moment>: 2026-12-30T15:00, in this computer's zone"),
            },
            other => return fail(format!("unknown option {other}")),
        }
    }
    let now = at.unwrap_or_else(jiff::Zoned::now);
    let clock = |time: jiff::civil::Time| if writing.twelve_hour { time.strftime("%-I:%M %p").to_string() } else { time.strftime("%H:%M").to_string() };
    let custom = if paid { Custom::All } else { Custom::None };
    let shown = match purpose {
        Purpose::Snooze => {
            let Some(choices) = (Plan { paid, week_start: Some(writing.week_start) }).choices_at(&now) else { return fail("no snooze times for that moment") };
            let level = Level::new(choices, custom, writing, &now, &clock);
            let (shown, line) = level.shown(&cera_core::goto::learned::Learned::none(), text, &now, &clock);
            (shown.into_iter().map(|shown| shown.row).collect::<Vec<_>>(), line)
        }
        _ => {
            let typed = times::rows(purpose, text, &now, writing, &[], &custom, &clock);
            (typed.rows, typed.line)
        }
    };
    println!("at {} ({}), {}", now.strftime("%a %-d %B %Y, %H:%M %Z"), if paid { "a paid plan" } else { "a free plan" }, purpose.verb());
    for row in &shown.0 {
        match (&row.note, &row.detail) {
            (Some(note), _) if note.held => println!("  (dimmed) {}  ·  {}", row.title, note.words),
            (_, Some(detail)) => println!("  {}  ·  {detail}  [{}]", row.title, row.id),
            _ => println!("  {}  [{}]", row.title, row.id),
        }
    }
    if let Some(line) = shown.1 {
        println!("  {line}");
    }
    ExitCode::SUCCESS
}

fn fail(error: impl std::fmt::Display) -> ExitCode {
    eprintln!("cera-dev: {error}");
    ExitCode::FAILURE
}

fn run(work: impl Future<Output = Result<(), String>>) -> ExitCode {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a tokio runtime");
    match runtime.block_on(work) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

/// Whether `cera-dev` works on the GNOME app's own folders and keyring (`CERA_DEV_APP=1`): for a check on a lab VM
/// only, where the app holds the lab accounts and `cera-dev` must act on its stores (a contacts bond is recorded in
/// the follower's store, and the app's windows read it). Refused while the app runs, so the two never use one
/// session at once.
fn app_mode() -> bool {
    std::env::var_os("CERA_DEV_APP").is_some_and(|value| value == "1")
}

/// Whether a process named `cera` (the app) runs: its `comm` in `/proc`.
fn app_running() -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.trim() == "cera")
    })
}

/// `cera-dev`'s own folders, or the app's with [`app_mode`].
fn paths() -> Result<Paths, String> {
    #[cfg(target_os = "linux")]
    if app_mode() {
        return cera_linux::paths::paths().ok_or_else(|| "no HOME".to_owned());
    }
    if let Some(home) = std::env::var_os("CERA_DEV_HOME") {
        let home = PathBuf::from(home);
        return Ok(Paths { data: home.join("data"), cache: home.join("cache") });
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no HOME")?;
    let xdg = |name: &str, fallback: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| home.join(fallback));
    Ok(Paths {
        data: xdg("XDG_DATA_HOME", ".local/share").join("cera-dev"),
        cache: xdg("XDG_CACHE_HOME", ".cache").join("cera-dev"),
    })
}

async fn open() -> Result<Core, String> {
    let paths = paths()?;
    let keyring: Arc<dyn cera_core::keyring::Keyring> = if app_mode() {
        if app_running() {
            return Err("the app runs: quit it first (CERA_DEV_APP works on its stores while it is closed)".to_owned());
        }
        #[cfg(target_os = "linux")]
        {
            cera_linux::keyring::keyring()
        }
        #[cfg(not(target_os = "linux"))]
        return Err("CERA_DEV_APP is for the GNOME app".to_owned());
    } else {
        Arc::new(keyring::LabFile::open(paths.data.join("keyring")).map_err(|error| error.to_string())?)
    };
    let core = Core::open(&paths, keyring, Server::Proton).await.map_err(|error| error.to_string())?;
    if REQUESTS.load(std::sync::atomic::Ordering::SeqCst) {
        let _ = GUARD.set(Arc::clone(core.guard()));
    }
    Ok(core)
}

async fn sign_in() -> Result<(), String> {
    let core = open().await?;
    let sign_in = core.begin_sign_in().await.map_err(|error| error.to_string())?;
    println!("Code: {}", sign_in.user_code());
    println!("Open: {}", sign_in.url());
    println!("Waiting for the sign-in on Proton's page ...");
    let signed_in = sign_in.wait(POLL_INTERVAL, SIGN_IN_TIMEOUT).await.map_err(|error| error.to_string())?;
    println!("Signed in: {}", signed_in.user_id);
    core.open_account(&signed_in.user_id, true).await.map_err(|error| error.to_string())?;
    let account = core
        .accounts()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|account| account.user_id == signed_in.user_id)
        .ok_or("the account is not kept")?;
    println!("Opened: {} ({})", account.name, account.user_id);
    Ok(())
}

async fn accounts() -> Result<(), String> {
    let core = open().await?;
    let accounts = core.accounts().await.map_err(|error| error.to_string())?;
    if accounts.is_empty() {
        println!("No accounts kept.");
    }
    let mut failed = false;
    for account in accounts {
        let name = account.display_name.as_deref().unwrap_or("");
        match core.open_account(&account.user_id, false).await {
            Ok(_) => println!("{} {name} ({}): opened", account.name, account.user_id),
            Err(error) => {
                failed = true;
                println!("{} {name} ({}): {error}", account.name, account.user_id);
            }
        }
    }
    if failed { Err("an account did not open".into()) } else { Ok(()) }
}

/// How long a command waits for Proton.
const WAIT: Duration = Duration::from_secs(60);

/// How many messages `inbox` lists.
const INBOX_ROWS: usize = 20;

/// Opens the kept account `which` names (its address, name or user ID).
async fn open_account(core: &Core, which: &str) -> Result<OpenAccount, String> {
    let accounts = core.accounts().await.map_err(|error| error.to_string())?;
    let account = accounts
        .iter()
        .find(|account| {
            account.user_id == which
                || account.name == which
                || account.name.split('@').next() == Some(which)
                || account.display_name.as_deref() == Some(which)
        })
        .ok_or_else(|| format!("no kept account is {which}"))?;
    core.open_account(&account.user_id, false).await.map_err(|error| error.to_string())
}

async fn inbox(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let rows = account.inbox(INBOX_ROWS, WAIT).await.map_err(|error| error.to_string())?;
    print_rows(&rows, "The inbox is empty.");
    Ok(())
}

async fn proxy(which: &str, urls: &[&str]) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for (n, url) in urls.iter().enumerate() {
        if n > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        match account.proxy_probe(url).await {
            Ok((kind, bytes)) => {
                let head: String = bytes.iter().take(48).map(|&byte| if byte.is_ascii_graphic() || byte == b' ' { byte as char } else { '.' }).collect();
                println!("{url}: {} {} bytes  {head}", kind.unwrap_or_else(|| "(no type)".to_owned()), bytes.len());
            }
            Err(error) => println!("{url}: {error}"),
        }
    }
    Ok(())
}

async fn website_icon(which: &str, domains: &[&str]) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for domain in domains {
        match account.search_website_icon(domain, cera_core::site_icons::GAP).await {
            Some((bytes, from)) => {
                let head: String = bytes.iter().take(8).map(|byte| format!("{byte:02x}")).collect();
                println!("{domain}: {} bytes from {from} ({head})", bytes.len());
            }
            None => println!("{domain}: none"),
        }
    }
    Ok(())
}

async fn why_picture(which: &str, ids: Vec<u64>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    for id in ids {
        match account.why_picture(id, false).await.map_err(|error| error.to_string())? {
            Some((org, _, why)) => println!("{id:>6}  {}  {why}", org.as_deref().unwrap_or("-")),
            None => println!("{id:>6}  not in this computer's store"),
        }
    }
    Ok(())
}

async fn account_picture(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let picture = account.account_picture(false).await;
    println!("{:?}, {} bytes", picture.source, picture.image.as_ref().map_or(0, Vec::len));
    println!("own contact's photo: {} bytes", account.own_picture().await.map_or(0, |photo| photo.len()));
    Ok(())
}

async fn sender_pictures(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let rows = account.inbox(INBOX_ROWS, WAIT).await.map_err(|error| error.to_string())?;
    for row in &rows {
        let shown = match account.sender_picture(row, false).await.map_err(|error| error.to_string())? {
            Some(picture) => {
                let bytes = picture.image.as_ref().map_or(0, Vec::len);
                let lookalike = picture.lookalike.map(|found| format!(" ({})", found.words())).unwrap_or_default();
                format!("{:?}, {bytes} bytes{lookalike}", picture.source)
            }
            None => "not in the store yet".to_owned(),
        };
        println!("{:>6}  {}  {shown}", row.id, row.from);
    }
    Ok(())
}

fn print_rows(rows: &[cera_core::mail::MessageRow], empty: &str) {
    if rows.is_empty() {
        println!("{empty}");
    }
    for row in rows {
        let unread = if row.unread { "*" } else { " " };
        println!("{unread} {:>6}  {}  {}  {}", row.id, row.time, row.from, row.subject);
    }
}

fn parse_act(what: &str) -> Option<cera_core::actions::Act> {
    use cera_core::actions::Act;
    Some(match what.split_once(':') {
        None => match what {
            "read" => Act::Read,
            "unread" => Act::Unread,
            "star" => Act::Star,
            "unstar" => Act::Unstar,
            _ => return None,
        },
        Some((verb, place)) => {
            let place = place.parse().ok()?;
            match verb {
                "move" => Act::MoveTo(place),
                "label" => Act::Label(place),
                "unlabel" => Act::Unlabel(place),
                "delete" => Act::Delete { from: place },
                _ => return None,
            }
        }
    })
}

async fn act(which: &str, what: cera_core::actions::Act, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let pending = account.act(what, &[id]).await.map_err(|error| error.to_string())?;
    pending.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Done: {what:?}.");
    Ok(())
}

async fn act_thread(which: &str, place: u64, what: cera_core::actions::Act, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let pending = account.act_on_threads(what, place, &[id]).await.map_err(|error| error.to_string())?;
    pending.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Done: {what:?}.");
    Ok(())
}

async fn make_place(which: &str, name: &str, colour: &str, folder: bool) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let made = if folder {
        account.create_folder(name, colour, None, true).await
    } else {
        account.create_label(name, colour).await
    };
    let made = made.map_err(|error| {
        let colours: Vec<String> =
            cera_core::places::palette().iter().map(|(name, hex)| format!("{hex} {name}")).collect();
        format!("{error}\nProton's colours: {}", colours.join(", "))
    })?;
    made.pending.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Made {name}: place {}.", made.id);
    Ok(())
}

async fn delete_place(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.delete_place(id).await.map_err(|error| error.to_string())?.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Deleted place {id}.");
    Ok(())
}

async fn search(which: &str, words: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let rows = account.search(words, INBOX_ROWS, WAIT).await.map_err(|error| error.to_string())?;
    print_rows(&rows, "Nothing matches.");
    Ok(())
}

/// A place's mail To Me (DESIGN.md, "The list"): one of the account's addresses in To or Cc, read from the store.
async fn to_me(which: &str, place: u64) -> Result<(), String> {
    use cera_core::views::shape::Shape;
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let mut view = account.open_shaped(place, 50, Shape { to_me: true, ..Shape::default() }).await.map_err(|error| error.to_string())?;
    tokio::time::timeout(WAIT, view.next_change()).await.map_err(|_| "no answer".to_owned())?.map_err(|error| error.to_string())?;
    print_rows(&view.rows(), "No mail to this account here.");
    Ok(())
}

/// What the search field suggests for `words` (DESIGN.md, "Search"): from the store alone, and with `proton` the one
/// page a pause in typing asks Proton for.
async fn find(which: &str, words: &str, proton: bool) -> Result<(), String> {
    use cera_core::finding::{self, Query, Scope, Sources};
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let gathered = account.gather(None).await.map_err(|error| error.to_string())?;
    println!("On this computer: {} messages, {} people.", gathered.messages.len(), gathered.people.len());
    for (name, address) in &gathered.people {
        println!("  {name} <{address}>");
    }
    let accounts = [(account.user_id.clone(), which.to_owned())];
    // The senders by their cards' names, from the store (no request).
    let names = std::sync::Arc::new(cera_core::card_names::CardNames::read(std::slice::from_ref(&account)).await);
    let sources = Sources { gathered: std::slice::from_ref(&gathered), accounts: &accounts, places: &[], scope: &Scope::All, names: &names };
    let now = jiff::Zoned::now();
    let query = Query::new(words);
    let mut suggested = finding::suggestions(&query, &sources, &now);
    if proton {
        let found = account
            .ask_proton(&query, None, finding::PROTON_PAGE, finding::ANSWER_WAIT, &now)
            .await
            .map_err(|error| error.to_string())?;
        println!("Proton found {}.", found.len());
        suggested.append(0, &found, None);
    }
    for (row, _) in &suggested.rows {
        println!("{:<8}  {}  {}", row.kind.word(), row.title, row.detail.as_deref().unwrap_or(""));
    }
    Ok(())
}

async fn places(which: &str) -> Result<(), String> {
    fn print(places: &[cera_core::places::Place], depth: usize) {
        for place in places {
            let color = place.color.as_deref().unwrap_or("");
            println!("{:>6}  {:indent$}{}  ({:?}) {} {color}", place.id, "", place.name, place.kind, place.count, indent = depth * 2);
            print(&place.children, depth + 1);
        }
    }
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let places = account.places().await.map_err(|error| error.to_string())?;
    for (heading, list) in [("System", &places.system), ("Folders", &places.folders), ("Labels", &places.labels)] {
        println!("{heading}:");
        print(list, 1);
    }
    Ok(())
}

async fn reading(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let reading = account.reading().await.map_err(|error| error.to_string())?;
    println!("conversation mode: {}", reading.conversations);
    println!("categories offered: {}", reading.categories_offered);
    println!("categories on: {}", reading.categories_on);
    Ok(())
}

async fn messages(which: &str, place: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let rows = account.messages(place, INBOX_ROWS, WAIT).await.map_err(|error| error.to_string())?;
    print_rows(&rows, "Nothing here.");
    Ok(())
}

async fn read(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let message = account.read(id).await.map_err(|error| error.to_string())?;
    println!("From: {}", message.from);
    println!("Type: {}", message.mime_type);
    println!();
    println!("{}", message.body);
    Ok(())
}

async fn open_message(which: &str, id: u64, remote: bool) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let showing = cera_core::bodies::Showing { remote_content: remote.then_some(true), ..Default::default() };
    let opened = account.open(id, showing).await.map_err(|error| error.to_string())?;
    println!("From: {}", opened.from);
    println!("Notices: {:?}", opened.notices);
    // What the protection found is written by the SDK's tracker service after the body opens: a moment later.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let privacy = account.privacy(id).await.map_err(|error| error.to_string())?;
    println!("Quote left out: {}; {}; {}", opened.quote_hidden, privacy.trackers_words(), privacy.links_words());
    println!();
    println!("{}", opened.html);
    Ok(())
}

async fn alarms(which: &str, calendar: &str, from: &str, to: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let (from, to) = (zoned(from)?.timestamp().as_second(), zoned(to)?.timestamp().as_second());
    let answer = account.alarms_in(calendar, from, to).await.map_err(|error| error.to_string())?;
    for alarm in answer["Alarms"].as_array().into_iter().flatten() {
        let at = |key: &str| {
            alarm[key].as_i64().and_then(|seconds| jiff::Timestamp::from_second(seconds).ok()).map(|at| {
                at.to_zoned(jiff::tz::TimeZone::get("Europe/Copenhagen").unwrap_or(jiff::tz::TimeZone::UTC)).to_string()
            })
        };
        println!("fires {:?}  for {:?}  ({})", at("Occurrence"), at("EventOccurrence"), alarm["Trigger"]);
    }
    Ok(())
}

async fn apply_reply(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    match account.apply_reply(id).await.map_err(|error| error.to_string())? {
        None => println!("No answer to an event in message {id}."),
        Some(reply) => println!("{}: {} answered {:?}: {:?}", reply.title, reply.from.email, reply.answer, reply.state),
    }
    Ok(())
}

async fn invitation(which: &str, id: u64, answer: Option<cera_core::invitations::Answer>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let Some(mut invitation) = account.invitation(id).await.map_err(|error| error.to_string())? else {
        println!("No invitation in message {id}.");
        return Ok(());
    };
    if let Some(answer) = answer {
        account.answer_invitation(&mut invitation, answer).await.map_err(|error| error.to_string())?;
        println!("Answered {answer:?}.");
    }
    println!("{}", invitation.title.as_deref().unwrap_or("(no title)"));
    println!("When: {:?}", invitation.when);
    if let Some(repeats) = &invitation.repeats {
        println!("Repeats: {repeats}");
    }
    println!("Organizer: {}", invitation.organizer.email);
    for (n, attendee) in invitation.attendees.iter().enumerate() {
        let you = if invitation.you == Some(n) { " (you)" } else { "" };
        println!("  {}{you}: {:?}", attendee.person.email, attendee.answer);
    }
    if let Some(calendar) = &invitation.calendar {
        println!("Calendar: {}", calendar.name);
    }
    println!("State: {:?}", invitation.state);
    Ok(())
}

/// The invitations waiting for an answer, as the Calendar window's Invitations row lists them.
async fn invitations(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let calendars = account.calendars().await.map_err(|error| error.to_string())?;
    for calendar in &calendars {
        account.poll_calendar(&calendar.id).await.map_err(|error| error.to_string())?;
    }
    let from = jiff::Zoned::now();
    let to = from.checked_add(jiff::Span::new().days(cera_core::calendar::INVITATIONS_AHEAD_DAYS)).map_err(|error| error.to_string())?;
    let waiting = account.waiting_invitations(&calendars, &from, &to).await.map_err(|error| error.to_string())?;
    println!("{} waiting", waiting.len());
    for event in waiting {
        let organizer = event.organizer.map(|organizer| organizer.email).unwrap_or_default();
        println!("{:?}  {}  from {organizer}  [{} {}]", event.occurrence.when, event.summary, event.calendar_id, event.event_id);
    }
    Ok(())
}

/// Answers an invitation in the calendar, as the popover does.
async fn answer_event(which: &str, calendar: &str, event: &str, answer: cera_core::invitations::Answer) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let calendars = account.calendars().await.map_err(|error| error.to_string())?;
    let info = calendars.iter().find(|info| info.id == calendar).ok_or_else(|| format!("no calendar {calendar}"))?;
    let answered = account.answer_event(info, event, answer).await.map_err(|error| error.to_string())?;
    println!("{answered:?}");
    Ok(())
}

/// The message an invitation came in, as Show Invitation in Mail finds it.
async fn invitation_message(which: &str, calendar: &str, event: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    match account.invitation_message(calendar, event, None).await.map_err(|error| error.to_string())? {
        Some(row) => println!("{} {}", row.id, row.subject),
        None => println!("No invitation message kept."),
    }
    Ok(())
}

async fn send(which: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let sent = account.send(to, subject, body, WAIT).await.map_err(|error| error.to_string())?;
    println!("Sent to {to}.{}", undo_note(sent));
    Ok(())
}

/// How long a sent message can still be taken back, and how.
fn undo_note(sent: cera_core::mail::Sent) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    match sent.undo_until.checked_sub(now) {
        Some(left) if left > 0 => format!(" Undo within {left} s: cera-dev undo <account> {}", sent.id),
        _ => String::new(),
    }
}

async fn undo(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.undo_send(id, WAIT).await.map_err(|error| error.to_string())?;
    println!("Taken back: a draft again.");
    Ok(())
}

async fn save_draft(which: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    // An HTML body as Proton's composer writes it (a signature's block with its own look) for a check of how a body
    // shows; anything else is plain text.
    let body = if body.trim_start().starts_with('<') {
        cera_core::composer::Document::from_html(body)
    } else {
        cera_core::composer::Document::from_text(body)
    };
    let fields =
        cera_core::drafts::DraftFields { to: vec![to.to_owned()], subject: subject.to_owned(), body, ..Default::default() };
    let saved = account.save_draft(&fields).await.map_err(|error| error.to_string())?;
    saved.pending.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Saved: draft {}.", saved.id);
    Ok(())
}

/// A draft written as plain text (`text/plain`), whatever the account's setting begins one as: for a check of how a
/// plain-text message shows.
async fn save_plain_draft(which: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let draft = account.new_draft().await.map_err(|error| error.to_string())?;
    let fields = cera_core::drafts::DraftFields {
        to: vec![to.to_owned()],
        subject: subject.to_owned(),
        body: cera_core::composer::Document::from_text(body),
        ..Default::default()
    };
    draft.set_plain(true, &fields).await.map_err(|error| error.to_string())?;
    let pending = draft.save(&fields).await.map_err(|error| error.to_string())?;
    pending.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Saved: draft {}, as plain text.", draft.id().await.map_err(|error| error.to_string())?);
    Ok(())
}

async fn draft(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let draft = account.draft(id).await.map_err(|error| error.to_string())?;
    println!("To: {}", draft.to.join(", "));
    for (name, list) in [("Cc", &draft.cc), ("Bcc", &draft.bcc)] {
        if !list.is_empty() {
            println!("{name}: {}", list.join(", "));
        }
    }
    println!("Subject: {}", draft.subject);
    println!();
    println!("{}", draft.body.to_text());
    for file in account.message_files(id).await.map_err(|error| error.to_string())? {
        println!("File: {}  {} bytes  {}{}", file.name, file.size, file.mime, if file.inline { "  in the body" } else { "" });
    }
    Ok(())
}

async fn files(which: &str, id: u64, folder: Option<&str>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let files = account.message_files(id).await.map_err(|error| error.to_string())?;
    if files.is_empty() {
        println!("No files.");
    }
    for file in files {
        print!("{}  {} bytes  {}{}", file.name, file.size, file.mime, if file.inline { "  in the body" } else { "" });
        if let Some(folder) = folder {
            let path = account.message_file(file.id).await.map_err(|error| error.to_string())?;
            let copy = std::path::Path::new(folder).join(&file.name);
            let copied = std::fs::copy(&path, &copy).map_err(|error| error.to_string())?;
            print!("  decrypted, {copied} bytes, to {}", copy.display());
        }
        println!();
    }
    Ok(())
}

async fn send_draft(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let sent = account.send_draft(id, WAIT).await.map_err(|error| error.to_string())?;
    println!("Sent.{}", undo_note(sent));
    Ok(())
}

async fn request_read_receipt(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let draft = account.open_draft(id).await.map_err(|error| error.to_string())?;
    draft.request_read_receipt(true).await.map_err(|error| error.to_string())?;
    let fields = draft.fields().await.map_err(|error| error.to_string())?;
    draft.save(&fields).await.map_err(|error| error.to_string())?.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Draft {id} asks for a read receipt.");
    Ok(())
}

async fn discard_draft(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.discard_draft(id).await.map_err(|error| error.to_string())?.done(WAIT).await.map_err(|error| error.to_string())?;
    println!("Discarded draft {id}.");
    Ok(())
}

async fn attach(which: &str, id: u64, path: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let draft = account.open_draft(id).await.map_err(|error| error.to_string())?;
    draft.attach(std::path::Path::new(path)).await.map_err(|error| error.to_string())?.done(WAIT).await.map_err(|error| error.to_string())?;
    for file in draft.files().await.map_err(|error| error.to_string())? {
        println!("{}  {} bytes  {:?}{}", file.name, file.size, file.state, if file.inline { "  in the body" } else { "" });
    }
    Ok(())
}

async fn attach_picture(which: &str, id: u64, path: &str) -> Result<(), String> {
    use cera_core::composer::{Block, Inline, Paragraph, Picture};
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let draft = account.open_draft(id).await.map_err(|error| error.to_string())?;
    let (cid, pending) = draft.attach_picture(std::path::Path::new(path)).await.map_err(|error| error.to_string())?;
    pending.done(WAIT).await.map_err(|error| error.to_string())?;
    let mut fields = draft.fields().await.map_err(|error| error.to_string())?;
    let picture = Inline::Picture(Picture { cid: cid.clone(), alt: Some("a picture".to_owned()) });
    fields.body.blocks.push(Block::Paragraph(Paragraph { content: vec![picture], ..Paragraph::default() }));
    draft.save(&fields).await.map_err(|error| error.to_string())?.done(WAIT).await.map_err(|error| error.to_string())?;
    let shown = draft.picture(&format!("cid:{cid}")).await.map_err(|error| error.to_string())?;
    println!("Put in {cid} ({}, {} bytes).", shown.mime, shown.data.len());
    for file in draft.files().await.map_err(|error| error.to_string())? {
        println!("{}  {} bytes  {:?}{}", file.name, file.size, file.state, if file.inline { "  in the body" } else { "" });
    }
    Ok(())
}

/// A product, the path of one cheap read, and its query.
type Probe = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

/// One cheap read per product, each the list a window starts from.
const PRODUCTS: [Probe; 3] = [
    ("Mail", "/mail/v4/messages/count", &[]),
    ("Calendar", "/calendar/v1", &[]),
    ("Contacts", "/contacts/v4/contacts", &[("PageSize", "1")]),
];

async fn reaches(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let mut failed = false;
    for (product, path, query) in PRODUCTS {
        match account.reaches(path, query).await {
            Ok(1000) => println!("{product}: reached"),
            Ok(code) => {
                failed = true;
                println!("{product}: Proton answered {code}");
            }
            Err(error) => {
                failed = true;
                println!("{product}: {error}");
            }
        }
    }
    if failed { Err("a product was not reached".into()) } else { Ok(()) }
}

async fn filters(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let filters = account.filters().await.map_err(|error| error.to_string())?;
    if filters.is_empty() {
        println!("No filters.");
    }
    for filter in filters {
        let on = if filter.enabled { "on" } else { "off" };
        let kind = if filter.simple.is_some() { "builder" } else { "Sieve" };
        println!("{}  {}  {on}, {kind}", filter.id, filter.name);
    }
    Ok(())
}

async fn delete_filter(which: &str, id: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.delete_filter(id).await.map_err(|error| error.to_string())?;
    println!("Deleted.");
    Ok(())
}

async fn auto_reply(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let reply = account.auto_reply().await.map_err(|error| error.to_string())?;
    println!("{}: {}", if reply.enabled { "On" } else { "Off" }, reply.repeat.words());
    if reply.repeat == cera_core::settings::Repeat::Fixed {
        println!("From {} to {} ({})", reply.start_time, reply.end_time, reply.zone);
    }
    Ok(())
}

/// Pass's `GET pass/v1/user/access`, as Proton's web Mail asks it before offering Hide-My-Email aliases: only the
/// code and the plan's limits are printed, nothing of the account's.
async fn pass_access(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let body = account.answer_any("/pass/v1/user/access", &[]).await.map_err(|error| error.to_string())?;
    println!("Code: {}", body["Code"]);
    if let Some(error) = body.get("Error") {
        println!("Error: {error}");
    }
    let plan = &body["Access"]["Plan"];
    for key in ["Type", "InternalName", "VaultLimit", "AliasLimit", "TotpLimit", "HideUpgrade"] {
        println!("Plan.{key}: {}", plan[key]);
    }
    Ok(())
}

async fn calendars(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for calendar in account.calendars().await.map_err(|error| error.to_string())? {
        let shown = if calendar.shown_at_proton { "shown" } else { "hidden" };
        let writable = if calendar.writable { "writable" } else { "read-only" };
        println!("{}  {}  {}  ({shown} at Proton, {writable}, {:?})", calendar.id, calendar.color, calendar.name, calendar.kind);
    }
    Ok(())
}

async fn calendar_settings(which: &str, week_numbers: Option<bool>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    if let Some(on) = week_numbers {
        account.set_week_numbers(on).await.map_err(|error| error.to_string())?;
    }
    let settings = account.calendar_settings().await.map_err(|error| error.to_string())?;
    println!("week-numbers: {}", if settings.week_numbers { "on" } else { "off" });
    println!("default-calendar: {}", settings.default_calendar.as_deref().unwrap_or("(none)"));
    println!("secondary-zone-shown: {}", if settings.secondary_zone_shown { "on" } else { "off" });
    println!("secondary-zone: {}", settings.secondary_zone.as_deref().unwrap_or("(none)"));
    println!("invitations-automatically: {}", if settings.invitations_automatically { "on" } else { "off" });
    println!("meet-links-automatically: {}", if settings.meet_links_automatically { "on" } else { "off" });
    println!("week-start: {}", account.week_start().await.map_or("system".to_owned(), |day| format!("{day:?}")));
    Ok(())
}

async fn set_calendar_setting(which: &str, change: cera_core::calendar::CalendarSetting) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.set_calendar_setting(change).await.map_err(|error| error.to_string())?;
    calendar_settings(which, None).await
}

/// `system`, `monday`, `saturday` or `sunday`.
async fn set_week_start(which: &str, day: &str) -> Result<(), String> {
    use jiff::civil::Weekday;
    let day = match day {
        "system" => None,
        "monday" => Some(Weekday::Monday),
        "saturday" => Some(Weekday::Saturday),
        "sunday" => Some(Weekday::Sunday),
        _ => return Err("the day is system, monday, saturday or sunday".to_owned()),
    };
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.set_week_start(day).await.map_err(|error| error.to_string())?;
    calendar_settings(which, None).await
}

/// A calendar's own settings as Calendar Settings… shows them.
async fn calendar_details(which: &str, calendar: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let listed = account.calendars().await.map_err(|error| error.to_string())?;
    let info = listed.iter().find(|info| info.id == calendar).ok_or("no such calendar")?;
    let details = account.calendar_details(calendar).await.map_err(|error| error.to_string())?;
    println!("name: {}\ncolour: {}\ndescription: {}", info.name, info.color, info.description);
    println!("event-minutes: {}", details.event_minutes);
    let words = |list: &[cera_core::calendar::Reminder]| {
        list.iter().map(|r| format!("{}{}", r.minutes_before, if r.by_email { "@" } else { "" })).collect::<Vec<_>>().join(",")
    };
    println!("timed-reminders: {}\nall-day-reminders: {}", words(&details.timed_reminders), words(&details.all_day_reminders));
    Ok(())
}

async fn show_calendar(which: &str, calendar: &str, shown: bool) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.set_calendar_shown(calendar, shown).await.map_err(|error| error.to_string())?;
    calendars(which).await
}

async fn week(which: &str, range: Option<(&str, &str)>) -> Result<(), String> {
    use cera_core::calendar::EventOccurrence;
    use cera_calendar::recurrence::When;

    let core = open().await?;
    let account = open_account(&core, which).await?;
    let (from, days) = match range {
        None => (jiff::Zoned::now().start_of_day().map_err(|error| error.to_string())?, 7),
        Some((from, days)) => {
            let day = day(from).ok_or_else(|| format!("{from}: a day, as 2026-12-28"))?;
            let from = day.to_zoned(jiff::tz::TimeZone::system()).map_err(|error| error.to_string())?;
            (from, days.parse::<i64>().map_err(|error| format!("{days}: {error}"))?)
        }
    };
    let to = from.checked_add(jiff::Span::new().days(days)).map_err(|error| error.to_string())?;
    let mut all: Vec<EventOccurrence> = Vec::new();
    for calendar in account.calendars().await.map_err(|error| error.to_string())? {
        // Caught up first, as a window is when it opens: the store may be behind a change made elsewhere.
        account.poll_calendar(&calendar.id).await.map_err(|error| error.to_string())?;
        all.extend(account.occurrences(&calendar.id, &from, &to).await.map_err(|error| error.to_string())?);
    }
    all.sort_by_key(|event| event.occurrence.moment);
    println!("From {} to {} ({})", from.date(), to.date(), from.time_zone().iana_name().unwrap_or("?"));
    for event in all {
        let when = match &event.occurrence.when {
            When::AllDay { first, last } => format!("{first} to {last}, all day"),
            When::Timed { start, end } => {
                let start = start.with_time_zone(from.time_zone().clone());
                let end = end.with_time_zone(from.time_zone().clone());
                format!("{} {} to {}", start.date(), start.time().strftime("%H:%M"), end.time().strftime("%H:%M"))
            }
        };
        let repeats = if event.recurring { " (repeats)" } else { "" };
        let cancelled = if event.cancelled { " (cancelled)" } else { "" };
        let place = event.location.map(|place| format!(" at {place}")).unwrap_or_default();
        println!("{when}  {}{place}{repeats}{cancelled}  [{} {}]", event.summary, event.calendar_id, event.event_id);
    }
    Ok(())
}

/// Makes the event, or changes `event`, from the command line's words.
#[allow(clippy::too_many_arguments, reason = "the command line's words, each its own")]
async fn create_event(
    which: &str,
    calendar: &str,
    event: Option<&str>,
    title: &str,
    start: &str,
    end: &str,
    rule: Option<&str>,
    reminders: Option<&str>,
    attendees: Option<&str>,
) -> Result<(), String> {
    use cera_core::calendar::{EventFields, Invitee, When};
    let when = match (day(start), day(end)) {
        (Some(first), Some(last)) => When::AllDay { first, last },
        _ => When::Timed { start: zoned(start)?, end: zoned(end)? },
    };
    let fields = EventFields {
        title: title.to_owned(),
        // A place or a meeting link for a new event, from the environment (a change keeps the event's own).
        location: std::env::var("CERA_DEV_LOCATION").unwrap_or_default(),
        description: String::new(),
        when,
        repeat: rule.filter(|rule| *rule != "-").map(str::to_owned),
        reminders: reminders.filter(|all| *all != "-").map(|all| {
            all.split(',')
                .filter_map(|one| {
                    let by_email = one.ends_with('@');
                    let minutes_before = one.trim_end_matches('@').parse().ok()?;
                    Some(cera_core::calendar::Reminder { minutes_before, by_email })
                })
                .collect()
        }),
        attendees: attendees
            .filter(|all| *all != "-")
            .map(|all| {
                all.split(',')
                    .filter(|one| !one.is_empty())
                    .map(|one| Invitee { optional: one.ends_with('?'), ..Invitee::new(one.trim_end_matches('?')) })
                    .collect()
            })
            .unwrap_or_default(),
        conference: None,
    };
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let mut fields = fields;
    if let Some(event) = event {
        // A change keeps what it cannot name: the event's place, words, rule and reminders, and its attendees when it
        // names none.
        let before = account.event(calendar, event).await.map_err(|error| error.to_string())?;
        fields.location = before.location;
        fields.description = before.description;
        fields.repeat = before.repeat;
        fields.reminders = before.reminders;
        if attendees.is_none() {
            fields.attendees = before.attendees;
        }
    }
    match event {
        None => println!("{}", account.create_event(calendar, &fields).await.map_err(|error| error.to_string())?),
        Some(event) => account.update_event(calendar, event, &fields).await.map_err(|error| error.to_string())?,
    }
    Ok(())
}

/// A date alone, for all day; jiff would read a date out of a date and time as well, so look for the time.
fn day(text: &str) -> Option<jiff::civil::Date> {
    if text.contains('T') { None } else { text.parse().ok() }
}

/// A time with its zone, or in the local zone without one.
fn zoned(text: &str) -> Result<jiff::Zoned, String> {
    if let Ok(zoned) = text.parse::<jiff::Zoned>() {
        return Ok(zoned);
    }
    let local: jiff::civil::DateTime = text.parse().map_err(|error| format!("{text}: {error}"))?;
    let zone = jiff::tz::TimeZone::system();
    if zone.iana_name().is_none() {
        return Err(format!("{text}: the system's zone has no name; add one, as {text}[Europe/Copenhagen]"));
    }
    local.to_zoned(zone).map_err(|error| error.to_string())
}

/// An occurrence's moment from the command line: its day, for an all-day event, or its start.
fn moment(text: &str) -> Result<cera_calendar::recurrence::Moment, String> {
    use cera_calendar::recurrence::Moment;
    Ok(match day(text) {
        Some(day) => Moment::Day(day),
        None => Moment::At(zoned(text)?.timestamp()),
    })
}

fn occurrences(which: &str) -> Result<cera_core::calendar::Occurrences, String> {
    use cera_core::calendar::Occurrences;
    match which {
        "this" => Ok(Occurrences::This),
        "following" => Ok(Occurrences::ThisAndFollowing),
        "all" => Ok(Occurrences::All),
        other => Err(format!("{other}: this, following or all")),
    }
}

async fn delete_occurrence(account: &str, calendar: &str, event: &str, at: &str, which: &str) -> Result<(), String> {
    let (at, which) = (moment(at)?, occurrences(which)?);
    let core = open().await?;
    let account = open_account(&core, account).await?;
    account.delete_occurrences(calendar, event, at, which).await.map_err(|error| error.to_string())
}

async fn change_occurrence(
    account: &str,
    calendar: &str,
    event: &str,
    at: &str,
    which: &str,
    title: &str,
    times: Option<(&str, &str)>,
) -> Result<(), String> {
    use cera_core::calendar::When;
    let (at, which) = (moment(at)?, occurrences(which)?);
    let core = open().await?;
    let account = open_account(&core, account).await?;
    let mut fields = account.occurrence(calendar, event, at).await.map_err(|error| error.to_string())?;
    title.clone_into(&mut fields.title);
    if let Some((start, end)) = times {
        fields.when = match (day(start), day(end)) {
            (Some(first), Some(last)) => When::AllDay { first, last },
            _ => When::Timed { start: zoned(start)?, end: zoned(end)? },
        };
    }
    let id = account.update_occurrences(calendar, event, at, which, &fields).await.map_err(|error| error.to_string())?;
    println!("{id}");
    Ok(())
}

async fn create_calendar(which: &str, named: Option<(&str, &str)>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let made = match named {
        Some((name, colour)) => account.create_calendar(name, colour).await,
        None => account.create_first_calendar().await,
    };
    println!("{}", made.map_err(|error| error.to_string())?);
    Ok(())
}

async fn new_calendar(which: &str, name: &str, colour: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    println!("{}", account.new_calendar(name, colour, "").await.map_err(|error| error.to_string())?);
    Ok(())
}

async fn subscribe(which: &str, url: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let colour = cera_core::calendar::CALENDAR_COLOURS[10];
    println!("{}", account.subscribe_calendar(url, colour).await.map_err(|error| error.to_string())?);
    Ok(())
}

/// Proton's holiday calendars (how many, and the one the system's zone suggests), or one joined by its directory ID.
async fn holidays(which: &str, join: Option<&str>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let directory = account.holidays_directory().await.map_err(|error| error.to_string())?;
    let Some(id) = join else {
        let zone = jiff::tz::TimeZone::system().iana_name().unwrap_or("UTC").to_owned();
        let suggested = cera_core::calendar::suggested_holidays(&directory, &zone, &["en_US".to_owned()]);
        for calendar in &directory {
            println!("{}  {} ({}, {})", calendar.calendar_id, calendar.country, calendar.language, calendar.country_code);
        }
        println!("{} holiday calendars; for {zone}: {:?}", directory.len(), suggested.map(|calendar| &calendar.country));
        return Ok(());
    };
    let found = directory.iter().find(|calendar| calendar.calendar_id == id).ok_or("no such holiday calendar")?;
    let colour = cera_core::calendar::CALENDAR_COLOURS[13];
    println!("{}", account.add_holidays(found, colour, &[], false).await.map_err(|error| error.to_string())?);
    Ok(())
}

async fn export(which: &str, calendar: &str, file: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let exported = account.export_calendar(calendar, std::sync::Arc::default()).await.map_err(|error| error.to_string())?;
    std::fs::write(file, &exported.ics).map_err(|error| error.to_string())?;
    println!("{} ({}); {}", exported.counted(), exported.file_name, exported.summary());
    for failure in &exported.failed {
        println!("  {failure}");
    }
    Ok(())
}

async fn import(which: &str, calendar: &str, file: &str, send: bool) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
    let name = std::path::Path::new(file).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let read = account.read_import(&name, &bytes).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
    println!("{} to import, {} not imported", read.to_import(), read.discarded());
    if let Some((title, words)) = read.invitation_question() {
        println!("{title} {words}");
    }
    if let Some((title, line)) = read.partial_question() {
        println!("{title} {line}");
    }
    for problem in &read.problems {
        println!("  {}", problem.text());
    }
    if !send || read.to_import() == 0 {
        return Ok(());
    }
    let imported = account.import_events(calendar, read, std::sync::Arc::default()).await.map_err(|error| error.to_string())?;
    let (message, _, counted) = imported.summary();
    println!("{message}{}", counted.map(|counted| format!(" ({counted})")).unwrap_or_default());
    for failure in &imported.failed {
        println!("  {failure}");
    }
    Ok(())
}

async fn sharing(which: &str, calendar: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    if !account.can_share_calendars().await.map_err(|error| error.to_string())? {
        println!("{}", cera_core::calendar::UPGRADE_TO_SHARE);
        return Ok(());
    }
    let sharing = account.calendar_sharing(calendar).await.map_err(|error| error.to_string())?;
    for person in &sharing.people {
        println!("{}  {}  {}", person.email, person.access.words(), person.status().unwrap_or(""));
    }
    for link in &sharing.links {
        println!("{}  {}  {}", link.label.as_deref().unwrap_or("Unlabeled"), link.access.words(), link.id);
    }
    println!("{} people, {} links", sharing.people.len(), sharing.links.len());
    Ok(())
}

async fn remove_holidays(which: &str, calendar: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.remove_holidays(calendar).await.map_err(|error| error.to_string())
}

async fn show_event(which: &str, calendar: &str, event: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.poll_calendar(calendar).await.map_err(|error| error.to_string())?;
    let fields = account.event(calendar, event).await.map_err(|error| error.to_string())?;
    println!("{fields:#?}");
    Ok(())
}

async fn delete_event(which: &str, calendar: &str, event: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.delete_event(calendar, event).await.map_err(|error| error.to_string())
}

async fn meet_check(which: &str, calendar: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let checked = account.check_meet_link(calendar).await.map_err(|error| error.to_string())?;
    let mut failed = false;
    for (name, result) in &checked.checks {
        match result {
            Ok(()) => println!("ok    {name}"),
            Err(why) => {
                failed = true;
                println!("FAIL  {name}: {why}");
            }
        }
    }
    for note in &checked.notes {
        println!("note  {note}");
    }
    if failed { Err("a check failed".into()) } else { Ok(()) }
}

/// Where the core's tests keep the recorded shapes.
fn shapes() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/cera-core/tests/contract")
}

async fn contract(which: &str, record: bool, writes: bool) -> Result<(), String> {
    use cera_core::contract::{Difference, compare, recorded, written};
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let probes = account.contract(writes).await.map_err(|error| error.to_string())?;
    let folder = shapes();
    let mut broken = false;
    for probe in &probes {
        println!("{}  ({})", probe.name, probe.request);
        if let Some(why) = &probe.unreadable {
            broken = true;
            println!("  Cera cannot read it: {why}");
        }
        match recorded(&folder, probe.name) {
            Some(old) => {
                for difference in compare(&old, &probe.shape) {
                    broken |= !matches!(difference, Difference::New(_));
                    println!("  {difference}");
                }
            }
            None => println!("  no recorded shape"),
        }
        if record {
            std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            std::fs::write(folder.join(format!("{}.json", probe.name)), written(&probe.shape)).map_err(|error| error.to_string())?;
        }
    }
    if record {
        println!("Recorded {} shapes.", probes.len());
    }
    if broken && !record { Err("Proton's answers moved from the recorded shapes".into()) } else { Ok(()) }
}

async fn booking_pages(which: &str, record: bool) -> Result<(), String> {
    use cera_core::contract::{compare, recorded, shape, written};
    let core = open().await?;
    let account = open_account(&core, which).await?;
    println!("may make one: {:?}", account.may_make_booking_page().await.map_err(|error| error.to_string())?);
    let answer = account.booking_answer().await.map_err(|error| error.to_string())?;
    let found = shape(&answer);
    match recorded(&shapes(), "calendar-booking") {
        Some(old) => compare(&old, &found).iter().for_each(|difference| println!("  {difference}")),
        None => println!("  no recorded shape"),
    }
    if record {
        std::fs::write(shapes().join("calendar-booking.json"), written(&found)).map_err(|error| error.to_string())?;
        println!("Recorded the shape.");
    }
    let pages = account.pages_of(&answer).await.map_err(|error| error.to_string())?;
    println!("{} booking page(s)", pages.len());
    for page in pages {
        let link = page.link.split_once('#').map_or(page.link.as_str(), |(at, _)| at);
        println!("{}  {}  calendar {}  meet {}  verified {}  {link}#…", page.id, page.name(), page.calendar_id, page.with_meet_link, page.verified);
    }
    Ok(())
}

async fn senders(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    // A new draft is not saved until something is written in it: nothing goes to Proton.
    let draft = account.new_draft().await.map_err(|error| error.to_string())?;
    let own = draft.sender().await.map_err(|error| error.to_string())?;
    println!("{own}  (the draft's own)");
    for sender in draft.senders().await.map_err(|error| error.to_string())? {
        if sender.email != own {
            println!("{}  {}", sender.email, sender.name);
        }
    }
    Ok(())
}

async fn move_event(which: &str, calendar: &str, event: &str, to: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    println!("{}", account.move_event(calendar, event, to).await.map_err(|error| error.to_string())?);
    Ok(())
}

async fn poll(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for calendar in account.calendars().await.map_err(|error| error.to_string())? {
        let changed = account.poll_calendar(&calendar.id).await.map_err(|error| error.to_string())?;
        println!("{}  {}", calendar.name, if changed { "changed" } else { "as it was" });
    }
    Ok(())
}

async fn reminders(which: &str, hours: &str) -> Result<(), String> {
    let hours: i64 = hours.parse().map_err(|error| format!("{hours}: {error}"))?;
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let calendars: Vec<String> =
        account.calendars().await.map_err(|error| error.to_string())?.into_iter().map(|calendar| calendar.id).collect();
    let now = jiff::Timestamp::now();
    let due = account
        .reminders(&calendars, now, jiff::SignedDuration::from_hours(hours))
        .await
        .map_err(|error| error.to_string())?;
    for reminder in due {
        println!("{} for {}  {}", reminder.fires_at, reminder.starts_at, reminder.title);
    }
    Ok(())
}

async fn contacts(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    for row in account.contacts().await.map_err(|error| error.to_string())? {
        println!("{:>6}  {}  {}", row.id, row.name, row.emails.join(", "));
    }
    Ok(())
}

async fn fill_cards(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let missing = account.contacts_without_cards().await.map_err(|error| error.to_string())?;
    println!("{missing} contacts without cards");
    let filled = account.fill_contact_cards(cera_core::contacts::FILL_GAP).await.map_err(|error| error.to_string())?;
    println!(
        "{} requests, {} contacts given their cards, {} left; pictures on the web: {} asked, {} kept, {} left",
        filled.asked, filled.kept, filled.left, filled.pictures_asked, filled.pictures, filled.pictures_left
    );
    Ok(())
}

/// `[only <prefix>]` of a bond command.
fn bond_only(rest: &[&str]) -> Result<Option<String>, String> {
    match rest {
        [] => Ok(None),
        ["only", prefix] => Ok(Some((*prefix).to_owned())),
        _ => Err("expected only <prefix>".to_owned()),
    }
}

/// The label an account is called by in the bond's lines and file names: its display name, never its address.
async fn bond_label(core: &Core, account: &OpenAccount) -> String {
    let accounts = core.accounts().await.unwrap_or_default();
    accounts
        .iter()
        .find(|kept| kept.user_id == account.user_id)
        .and_then(|kept| kept.display_name.clone())
        .unwrap_or_else(|| "Account".to_owned())
}

fn bond_options(only: Option<String>) -> cera_core::contacts::bond::Options {
    cera_core::contacts::bond::Options { only, ..Default::default() }
}

async fn bond_preview(main: &str, follower: &str) -> Result<(), String> {
    use cera_core::contacts::bond;
    let core = open().await?;
    let (main, follower) = (open_account(&core, main).await?, open_account(&core, follower).await?);
    for account in [&main, &follower] {
        account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    }
    let (main_label, follower_label) = (bond_label(&core, &main).await, bond_label(&core, &follower).await);
    let preview = bond::preview(&main, &main_label, &follower, &follower_label).await.map_err(|error| error.to_string())?;
    println!("{}", preview.direction());
    println!("{}", preview.copied());
    for line in [preview.call_out(), preview.own_line(), preview.copies_found_line()].into_iter().flatten() {
        println!("{line}");
    }
    for (choice, title) in preview.own_choices() {
        println!("  {title}: {}", preview.own_choice_line(choice));
    }
    println!("{}", preview.backup_line());
    Ok(())
}

async fn bond_backup(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let label = bond_label(&core, &account).await;
    let backed = cera_core::contacts::bond::back_up(&account, &label, cera_core::contacts::FILL_GAP).await.map_err(|error| error.to_string())?;
    println!("{}; {} requests", backed.line(), backed.asked);
    println!("{}", backed.file.path.display());
    Ok(())
}

async fn bond_backups() -> Result<(), String> {
    let paths = paths()?;
    for backup in cera_core::contacts::bond::backups(&paths.data) {
        println!("{}  {}{}", backup.path.display(), backup.line(), if backup.whole { "" } else { " (not whole)" });
    }
    Ok(())
}

async fn bond_remove_backup(file: &str) -> Result<(), String> {
    let paths = paths()?;
    let path = PathBuf::from(file);
    let backup = cera_core::contacts::bond::backups(&paths.data).into_iter().find(|backup| backup.path == path).ok_or("not one of the bond's backups")?;
    cera_core::contacts::bond::remove_backup(&paths.data, &backup).map_err(|error| error.to_string())
}

async fn bond_restore(which: &str, file: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let label = bond_label(&core, &account).await;
    let path = PathBuf::from(file);
    let backup = cera_core::contacts::bond::backups(&paths()?.data).into_iter().find(|backup| backup.path == path).ok_or("not one of the bond's backups")?;
    let restored = cera_core::contacts::bond::restore(&account, &label, &backup, cera_core::contacts::IMPORT_GAP).await.map_err(|error| error.to_string())?;
    println!("{}; {} requests", restored.line(), restored.asked);
    Ok(())
}

async fn bond_join(main: &str, follower: &str, own: &str, only: Option<String>) -> Result<(), String> {
    use cera_core::contacts::bond::{self, OwnContacts};
    let core = open().await?;
    let (main, follower) = (open_account(&core, main).await?, open_account(&core, follower).await?);
    for account in [&main, &follower] {
        account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    }
    let (main_label, follower_label) = (bond_label(&core, &main).await, bond_label(&core, &follower).await);
    let own = if own == "delete" { OwnContacts::Delete } else { OwnContacts::BringIntoMain };
    let backups = bond::backups(&paths()?.data);
    bond::join(&main, &main_label, &follower, &follower_label, own, &backups, &bond_options(only)).await.map_err(|error| error.to_string())?;
    println!("{follower_label} follows {main_label}");
    Ok(())
}

async fn bond_run(main: &str, follower: &str, only: Option<String>) -> Result<(), String> {
    use cera_core::contacts::bond;
    let core = open().await?;
    let (main, follower) = (open_account(&core, main).await?, open_account(&core, follower).await?);
    for account in [&main, &follower] {
        account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    }
    let (main_label, follower_label) = (bond_label(&core, &main).await, bond_label(&core, &follower).await);
    let options = bond_options(only);
    for _ in 0..100 {
        let ran = bond::run(&main, &follower, &options).await.map_err(|error| error.to_string())?;
        let progress = bond::progress(&main, &follower, &options).await.map_err(|error| error.to_string())?;
        println!(
            "{:?}: {} written, {} brought in, {} deleted, {} regrouped; requests {} to {main_label}, {} to {follower_label}. {}",
            ran.phase.unwrap_or(bond::Phase::Following),
            ran.written,
            ran.brought,
            ran.deleted,
            ran.regrouped,
            ran.asked_main,
            ran.asked_follower,
            progress.line(&main_label, &follower_label)
        );
        for (name, why) in &ran.skipped {
            println!("  skipped {name}: {why}");
        }
        if let Some(stopped) = &ran.stopped {
            return Err(stopped.clone());
        }
        let Some(next) = ran.next else { return Ok(()) };
        println!("  next run in {} s", next.as_secs());
        tokio::time::sleep(next).await;
    }
    Err("the bond never came to rest".to_owned())
}

async fn bond_progress(main: &str, follower: &str, only: Option<String>) -> Result<(), String> {
    use cera_core::contacts::bond;
    let core = open().await?;
    let (main, follower) = (open_account(&core, main).await?, open_account(&core, follower).await?);
    for account in [&main, &follower] {
        account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    }
    let (main_label, follower_label) = (bond_label(&core, &main).await, bond_label(&core, &follower).await);
    let options = bond_options(only);
    println!("{:?}", bond::standing(&follower).await.map_err(|error| error.to_string())?);
    let progress = bond::progress(&main, &follower, &options).await.map_err(|error| error.to_string())?;
    println!("{}", progress.line(&main_label, &follower_label));
    if let Some(line) = progress.changed_outside_line(&main_label, &follower_label) {
        println!("{line}");
    }
    let added = bond::added_outside(&main, &follower, &options).await.map_err(|error| error.to_string())?;
    if let Some(line) = bond::OutsideContact::line(&added, &follower_label) {
        println!("{line}");
    }
    Ok(())
}

/// The one contacts area of `accounts` as the windows read it (`cera_core::contacts::area`): whom each follows, and
/// the contacts its reads show; with a prefix, their names too. The stores only, after each account's catch-up.
async fn bond_area(accounts: &[&str]) -> Result<(), String> {
    let core = open().await?;
    let mut open = Vec::new();
    for which in accounts {
        let account = open_account(&core, which).await?;
        account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
        open.push(account);
    }
    let area = cera_core::contacts::area::settle(&open).await;
    let names: Option<String> = std::env::var("CERA_DEV_NAMES").ok();
    for account in &open {
        let label = bond_label(&core, account).await;
        let main = open.iter().find(|open| area.main_of(&account.user_id) == Some(open.user_id.as_str()));
        let standing = match main {
            Some(main) => format!("follows {}", bond_label(&core, main).await),
            None if area.is_main(&account.user_id) => "the main account".to_owned(),
            None => "its own contacts".to_owned(),
        };
        let shown = account.contacts().await.map_err(|error| error.to_string())?;
        println!("{label}: {standing}, {} contacts shown", shown.len());
        if let Some(prefix) = &names {
            for row in shown.iter().filter(|row| row.name.starts_with(prefix.as_str())) {
                println!("  {}", row.name);
            }
        }
    }
    Ok(())
}

async fn bond_leave(follower: &str, way: &str, only: Option<String>) -> Result<(), String> {
    use cera_core::contacts::bond::{self, Leave};
    let core = open().await?;
    let follower = open_account(&core, follower).await?;
    let leave = if way == "remove" { Leave::RemoveCopies } else { Leave::KeepCopies };
    let left = bond::leave(&follower, leave, &bond_options(only)).await.map_err(|error| error.to_string())?;
    println!("{}: {} copies deleted, {} requests", leave.title(), left.deleted, left.asked());
    Ok(())
}

async fn contact(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let card = account.contact(id).await.map_err(|error| error.to_string())?;
    println!("Name: {}", card.name);
    let parts = &card.name_parts;
    if !parts.is_empty() {
        println!("Name parts: prefix {:?}, first {:?}, middle {:?}, last {:?}, suffix {:?}", parts.prefix, parts.first, parts.middle, parts.last, parts.suffix);
    }
    let organizations: Vec<String> = card.organizations.iter().map(cera_core::contacts::Organization::line).collect();
    for (label, values) in [
        ("Email", &card.emails),
        ("Phone", &card.phones),
        ("Job Title", &card.titles),
        ("Role", &card.roles),
        ("Organization", &organizations),
        ("Note", &card.notes),
        ("Nickname", &card.nicknames),
        ("Website", &card.websites),
        ("Language", &card.languages),
        ("Time Zone", &card.time_zones),
        ("Member", &card.members),
    ] {
        for value in values {
            println!("{label}: {value}");
        }
    }
    for address in &card.addresses {
        println!("Address: {}", address.line());
    }
    let day = |label: &str, date: &Option<cera_core::contacts::Birthday>| match date {
        Some(cera_core::contacts::Birthday::Date { year: Some(year), month, day }) => println!("{label}: {year:04}-{month:02}-{day:02}"),
        Some(cera_core::contacts::Birthday::Date { year: None, month, day }) => println!("{label}: --{month:02}-{day:02}"),
        Some(cera_core::contacts::Birthday::Text(text)) => println!("{label}: {text}"),
        None => {}
    };
    day("Birthday", &card.birthday);
    day("Anniversary", &card.anniversary);
    if let Some(gender) = &card.gender {
        println!("Gender: {gender}");
    }
    for logo in &card.logos {
        match logo {
            cera_core::contacts::ContactPicture::Data { mime, data } => println!("Logo: {mime}, {} bytes", data.len()),
            cera_core::contacts::ContactPicture::Remote(url) => println!("Logo: {url}"),
        }
    }
    match &card.picture {
        Some(cera_core::contacts::ContactPicture::Data { mime, data }) => println!("Picture: {mime}, {} bytes", data.len()),
        Some(cera_core::contacts::ContactPicture::Remote(url)) => println!("Picture: {url}"),
        None => {}
    }
    match account.stored_contact_picture(id).await {
        Some(bytes) => println!("Picture kept: {} bytes", bytes.len()),
        None if card.picture.is_some() => println!("Picture kept: none yet (fill-cards fetches one on the web)"),
        None => {}
    }
    Ok(())
}

/// The contact `id`'s cards as Proton keeps them, each decrypted, with its kind.
async fn contact_cards(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    // Fetched the first time, as opening it in the window does.
    account.read_contact(id).await.map_err(|error| error.to_string())?;
    for (kind, text) in account.contact_vcards(id).await.map_err(|error| error.to_string())? {
        println!("-- {kind}");
        println!("{}", text.trim_end());
    }
    Ok(())
}

/// The contact `id`'s encryption as the card's section says it, from the store alone: whether each address is Proton's
/// (the store's `IsProton`), its pinned keys, and the words the card shows.
async fn contact_encryption(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    account.read_contact(id).await.map_err(|error| error.to_string())?;
    match account.contact_encryption(id).await.map_err(|error| error.to_string())? {
        None => println!("no encryption to show (the cards are not here, or one does not verify)"),
        Some(encryption) => {
            println!("signed: {}", encryption.signed);
            for (n, address) in encryption.addresses.iter().enumerate() {
                println!("address {}: proton={} keys={} encrypt={:?} sign={:?}", n + 1, address.proton, address.keys.len(), address.encrypt, address.sign);
                println!("  {}", address.summary());
            }
        }
    }
    Ok(())
}

/// A date as cera-dev takes one: `1915-12-10`, `--12-10` without a year, other words as they are.
fn dev_date(text: &str) -> Result<cera_core::contacts::Birthday, String> {
    let date = |text: &str| {
        let mut numbers = text.split('-').map(str::parse::<u16>);
        match (numbers.next(), numbers.next(), numbers.next(), numbers.next()) {
            (Some(Ok(year)), Some(Ok(month)), Some(Ok(day)), None) => Some((Some(year), month, day)),
            _ => None,
        }
    };
    let parsed = match text.strip_prefix("--") {
        Some(rest) => date(&format!("0-{rest}")).map(|(_, month, day)| (None, month, day)),
        None => date(text),
    };
    Ok(match parsed {
        Some((year, month, day)) => cera_core::contacts::Birthday::Date {
            year,
            month: u8::try_from(month).map_err(|_| format!("not a month: {month}"))?,
            day: u8::try_from(day).map_err(|_| format!("not a day: {day}"))?,
        },
        None => cera_core::contacts::Birthday::Text(text.to_owned()),
    })
}

/// The fields beyond the name and addresses a `save_contact` argument gives (`n:`, `title:`, `role:`, `org:`, `nick:`,
/// `url:`, `anniv:`, `gender:`, `lang:`, `tz:`), each list replacing the card's when given: whether `arg` was one.
fn more_field(arg: &str, more: &mut cera_core::contacts::ContactFields, given: &mut Vec<&'static str>) -> Result<bool, String> {
    use cera_core::contacts::{NameParts, Organization};
    let Some((key, value)) = arg.split_once(':') else { return Ok(false) };
    fn list(name: &'static str, value: &str, values: &mut Vec<String>, given: &mut Vec<&'static str>) {
        if !given.contains(&name) {
            values.clear();
            given.push(name);
        }
        values.push(value.to_owned());
    }
    match key {
        "n" => {
            let mut parts = value.split('|').map(str::to_owned);
            let mut part = || parts.next().unwrap_or_default();
            more.name_parts = NameParts { prefix: part(), first: part(), middle: part(), last: part(), suffix: part() };
            given.push("n");
        }
        "title" => list("title", value, &mut more.titles, given),
        "role" => list("role", value, &mut more.roles, given),
        "nick" => list("nick", value, &mut more.nicknames, given),
        "url" => list("url", value, &mut more.websites, given),
        "lang" => list("lang", value, &mut more.languages, given),
        "tz" => list("tz", value, &mut more.time_zones, given),
        "org" => {
            if !given.contains(&"org") {
                more.organizations.clear();
                given.push("org");
            }
            let (name, department) = value.split_once('|').unwrap_or((value, ""));
            more.organizations.push(Organization { name: name.to_owned(), department: department.to_owned() });
        }
        "anniv" => more.anniversary = Some(dev_date(value)?),
        "gender" => more.gender = Some(value.to_owned()).filter(|gender| !gender.is_empty()),
        _ => return Ok(false),
    }
    Ok(true)
}

/// Makes a contact, or changes `id`'s name and addresses, keeping what else its card says.
/// Saves a contact: each of `rest` an email address, `adr:street|postal code|city|region|country`, or
/// `bday:1915-12-10` (`bday:--12-10` without a year, other words as they are), or one of [`more_field`]'s. A change
/// keeps the card's addresses, birthday and the rest unless new ones are given.
async fn save_contact(which: &str, id: Option<u64>, name: &str, rest: &[&str]) -> Result<(), String> {
    use cera_core::contacts::{ContactFields, PostalAddress};
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let shown: Option<ContactFields> = match id {
        Some(id) => Some(account.contact(id).await.map_err(|error| error.to_string())?.into()),
        None => None,
    };
    let mut more = shown.clone().unwrap_or_default();
    let mut given = Vec::new();
    let mut fields = ContactFields { name: name.to_owned(), ..Default::default() };
    let mut addresses = Vec::new();
    let mut birthday = None;
    let mut picture = None;
    let mut card = String::new();
    let mut no_photo = false;
    for &arg in rest {
        if arg == "nophoto" {
            no_photo = true;
            continue;
        }
        if let Some(url) = arg.strip_prefix("photo-url:") {
            picture = Some(cera_core::contacts::ContactPicture::Remote(url.to_owned()));
            continue;
        }
        if let Some(path) = arg.strip_prefix("card:") {
            card = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
            continue;
        }
        if let Some(path) = arg.strip_prefix("photo:") {
            // As given: a window shrinks it to 180 pixels a side first, as the web app does.
            let data = std::fs::read(path).map_err(|error| format!("{path}: {error}"))?;
            picture = Some(cera_core::contacts::ContactPicture::Data { mime: "image/jpeg".to_owned(), data });
            continue;
        }
        if more_field(arg, &mut more, &mut given)? {
            continue;
        }
        if let Some(address) = arg.strip_prefix("adr:") {
            let mut parts = address.split('|').map(str::to_owned);
            let mut part = || parts.next().unwrap_or_default();
            addresses.push(PostalAddress { street: part(), postal_code: part(), city: part(), region: part(), country: part() });
        } else if let Some(day) = arg.strip_prefix("bday:") {
            birthday = Some(dev_date(day)?);
        } else {
            fields.emails.push(arg.to_owned());
        }
    }
    let ContactFields { name_parts, titles, roles, organizations, nicknames, websites, anniversary, gender, languages, time_zones, .. } = more;
    fields = ContactFields { name_parts, titles, roles, organizations, nicknames, websites, anniversary, gender, languages, time_zones, ..fields };
    match (id, shown) {
        (Some(id), Some(shown)) => {
            // As a window would: from the card as the store has it, which Cera checks against Proton's.
            if name == "-" {
                fields.name.clone_from(&shown.name);
            }
            fields.phones.clone_from(&shown.phones);
            fields.notes.clone_from(&shown.notes);
            fields.addresses = if addresses.is_empty() { shown.addresses.clone() } else { addresses };
            fields.birthday = birthday.or_else(|| shown.birthday.clone());
            fields.picture = if no_photo { None } else { picture.or_else(|| shown.picture.clone()) };
            account.update_contact(id, &shown, &fields).await.map_err(|error| error.to_string())?;
        }
        _ => {
            fields.addresses = addresses;
            fields.birthday = birthday;
            fields.picture = picture;
            println!("{}", account.create_contact_with(&fields, &card).await.map_err(|error| error.to_string())?);
        }
    }
    Ok(())
}

async fn groups(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for group in account.contact_groups().await.map_err(|error| error.to_string())? {
        println!("{}  {}  {}  ({} addresses)", group.id, group.color, group.name, group.members);
    }
    Ok(())
}

async fn create_group(which: &str, name: &str, colour: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    if !account.can_edit_contact_groups().await.map_err(|error| error.to_string())? {
        return Err("contact groups need a paid Mail plan".into());
    }
    println!("{}", account.create_contact_group(name, colour).await.map_err(|error| error.to_string())?);
    Ok(())
}

async fn set_group(which: &str, contact: u64, group: &str, member: bool) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let addresses: Vec<String> =
        account.contact_addresses(contact).await.map_err(|error| error.to_string())?.into_iter().map(|address| address.email).collect();
    account.set_contact_group(contact, group, &addresses, member).await.map_err(|error| error.to_string())?;
    for address in account.contact_addresses(contact).await.map_err(|error| error.to_string())? {
        println!("{}  {}", address.email, address.groups.join(", "));
    }
    Ok(())
}

async fn delete_group(which: &str, group: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.delete_contact_group(group).await.map_err(|error| error.to_string())
}

async fn delete_contact(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let pending = account.delete_contacts(&[id]).await.map_err(|error| error.to_string())?;
    pending.done(std::time::Duration::from_secs(30)).await.map_err(|error| error.to_string())
}

async fn calendar_changes(which: &str, calendar: &str, since: Option<&str>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let Some(since) = since else {
        println!("{}", account.calendar_latest(calendar).await.map_err(|error| error.to_string())?);
        return Ok(());
    };
    let changes = account.calendar_changes(calendar, since).await.map_err(|error| error.to_string())?;
    for (event, action) in &changes.events {
        let action = match action {
            0 => "deleted",
            1 => "created",
            2 => "updated",
            3 => "flags updated",
            _ => "changed",
        };
        println!("{event} {action}");
    }
    println!("Next: {}{}{}", changes.next, if changes.more { " (more)" } else { "" }, if changes.refresh { " (refresh)" } else { "" });
    Ok(())
}

async fn threads(which: &str, place: Option<u64>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    let threads = match place {
        Some(place) => account.threads_in(place, INBOX_ROWS, WAIT).await,
        None => account.threads(INBOX_ROWS, WAIT).await,
    };
    for thread in threads.map_err(|error| error.to_string())? {
        let unread = if thread.unread > 0 { "*" } else { " " };
        println!("{unread} {:>6}  {}  ({})  {}  {}", thread.id, thread.time, thread.messages, thread.senders.join(", "), thread.subject);
    }
    Ok(())
}

async fn thread(which: &str, id: u64) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for message in account.thread(id).await.map_err(|error| error.to_string())? {
        println!("{:>6}  {}  {}  {}", message.id, message.time, message.from, message.subject);
    }
    Ok(())
}

/// Each address's signature, or one set.
async fn signatures(which: &str, set: Option<(&str, &str)>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    if let Some((address, html)) = set {
        account.set_address_signature(address, html).await.map_err(|error| error.to_string())?;
        println!("Set.");
    }
    for signature in account.address_signatures().await.map_err(|error| error.to_string())? {
        println!("address {}  ({} characters of HTML)", signature.address_id, signature.html.len());
        println!("{}", signature.html);
    }
    Ok(())
}

/// How a reply or a forward begins: each block's kind and its start, then the HTML the document writes.
async fn reply_start(which: &str, id: u64, rest: &[&str]) -> Result<(), String> {
    use cera_core::composer::{Block, KeptKind};
    use cera_core::sending::Reply;
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let how = if rest.contains(&"forward") {
        Reply::Forward
    } else if rest.contains(&"reply-all") {
        Reply::All
    } else {
        Reply::Sender
    };
    let signature = !rest.contains(&"no-signature");
    let draft = account.reply_draft_with(id, how, signature).await.map_err(|error| error.to_string())?;
    let fields = draft.fields().await.map_err(|error| error.to_string())?;
    for (at, block) in fields.body.blocks.iter().enumerate() {
        match block {
            Block::Kept(kept) => {
                let kind = match kept.kind {
                    KeptKind::Signature => "signature",
                    KeptKind::Footer => "footer",
                    KeptKind::Quote => "quote",
                    KeptKind::Other => "kept",
                };
                let start: String = kept.html.chars().take(160).collect();
                println!("{at}: {kind} ({} characters) {start}", kept.html.len());
            }
            _ => println!("{at}: text"),
        }
    }
    println!("blank: {}", fields.body.is_blank());
    println!("as text, its first lines:");
    for line in fields.body.to_text().lines().take(14) {
        println!("  | {line}");
    }
    // Nothing was saved; the begun draft goes with the process.
    Ok(())
}

async fn reply(which: &str, id: u64, body: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    let sent = account.reply(id, body, WAIT).await.map_err(|error| error.to_string())?;
    println!("Replied.{}", undo_note(sent));
    Ok(())
}

async fn sign_out(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.sign_out().await.map_err(|error| error.to_string())?;
    println!("Signed out.");
    Ok(())
}

/// The account's "Collect usage diagnostics", changed first when asked.
/// One of the settings at Proton Preferences show, and its new value, as `mail-settings` takes them.
fn parse_proton_setting(name: &str, value: &str) -> Option<cera_core::settings::ProtonSetting> {
    use cera_core::settings::ProtonSetting;
    let on = match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    Some(match name {
        "conversations" => ProtonSetting::Conversations(on?),
        "sender-images" => ProtonSetting::SenderImages(on?),
        "sign-external" => ProtonSetting::SignExternal(on?),
        "attach-public-key" => ProtonSetting::AttachPublicKey(on?),
        "remote-content" => ProtonSetting::RemoteContent(on?),
        "embedded-images" => ProtonSetting::EmbeddedImages(on?),
        "block-trackers" => ProtonSetting::BlockTrackers(on?),
        "usage-diagnostics" => ProtonSetting::UsageDiagnostics(on?),
        "week-numbers" => ProtonSetting::WeekNumbers(on?),
        "undo-send" => ProtonSetting::UndoSendSeconds(value.parse().ok()?),
        _ => return None,
    })
}

/// The account's settings at Proton that Preferences show, caught up on Proton's events first; with `change`, that
/// one changed first, as Preferences change it.
async fn mail_settings(which: &str, change: Option<cera_core::settings::ProtonSetting>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    account.catch_up(WAIT).await.map_err(|error| error.to_string())?;
    if let Some(change) = change {
        account.set_proton(change).await.map_err(|error| error.to_string())?;
    }
    let settings = account.proton_settings().await.map_err(|error| error.to_string())?;
    let said = |on: bool| if on { "on" } else { "off" };
    println!("conversations: {}", said(settings.conversations));
    println!("sender-images: {}", said(settings.sender_images));
    println!("undo-send: {} seconds", settings.undo_send_seconds);
    println!("sign-external: {}", said(settings.sign_external));
    println!("attach-public-key: {}", said(settings.attach_public_key));
    println!("remote-content: {}", said(settings.remote_content));
    println!("embedded-images: {}", said(settings.embedded_images));
    println!("block-trackers: {}", said(settings.block_trackers));
    println!("usage-diagnostics: {}", said(settings.usage_diagnostics));
    println!("week-numbers: {}", settings.week_numbers.map_or("unread", said));
    Ok(())
}

async fn diagnostics(which: &str, collect: Option<bool>) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    if let Some(collect) = collect {
        account.set_usage_diagnostics(collect).await.map_err(|error| error.to_string())?;
    }
    let collect = account.usage_diagnostics().await.map_err(|error| error.to_string())?;
    println!("Collect usage diagnostics: {}", if collect { "on" } else { "off" });
    Ok(())
}

/// The event loop's pace Proton asks for (its `EventLoopInterval` flag, from the flags the SDK keeps), and the
/// intervals Cera takes from it.
async fn pace(which: &str) -> Result<(), String> {
    let core = open().await?;
    let account = open_account(&core, which).await?;
    for (whom, pace) in [("every client", core.proton_pace().await), ("this account", account.proton_pace().await)] {
        match pace {
            Some(pace) => println!("Proton asks of {whom}: {:?} in use, {:?} behind", pace.foreground, pace.background),
            None => println!("Proton asks of {whom} no pace"),
        }
    }
    let accounts = [&account];
    println!(
        "Cera polls: {:?} in use, {:?} behind",
        core.poll_interval_for(true, &accounts).await,
        core.poll_interval_for(false, &accounts).await
    );
    Ok(())
}

/// Keeps an account open while its event loop polls at each interval in turn, for that interval's length: patch 4
/// in a running loop (ROADMAP.md, M0). Proton sees no more polls than the person's own app would make.
async fn poll_interval(which: &str, steps: [(u64, u64); 2]) -> Result<(), String> {
    const LEAST: u64 = 20;
    if steps.iter().any(|&(every, _)| every < LEAST) {
        return Err(format!("an interval under {LEAST} s asks Proton more often than Cera would"));
    }
    let core = open().await?;
    let _account = open_account(&core, which).await?;
    let started = std::time::Instant::now();
    for (every, lasting) in steps {
        core.set_poll_interval(Duration::from_secs(every));
        println!("{:>5.1} s: polling every {every} s for {lasting} s", started.elapsed().as_secs_f64());
        tokio::time::sleep(Duration::from_secs(lasting)).await;
    }
    println!("{:>5.1} s: done", started.elapsed().as_secs_f64());
    Ok(())
}
