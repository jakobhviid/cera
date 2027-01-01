//! `serve` and `wire`: the core process as the Mac's apps reach it, and an app's end of it, on this machine with no
//! Mac (ARCHITECTURE.md, "The wire"). `serve` opens `cera-dev`'s own folders and kept accounts, never the app's.

use std::sync::Arc;
use std::time::Duration;

use cera_client::{Client, Event, Subscription};
use cera_core::core::Server;
use cera_core::remote::{Identity, Opening, Process};
use cera_wire::hello::App;
use cera_wire::messages::Command;
use cera_wire::views::{AccountRow, PlaceRow, Rows, Standing, View};

const WAIT: Duration = Duration::from_secs(10);

/// Starts the core process at `socket` and serves until Enter or the end of input, then quits cleanly.
pub async fn serve(socket: &str) -> Result<(), String> {
    let paths = crate::paths()?;
    let keyring = crate::keyring::LabFile::open(paths.data.join("keyring")).map_err(|error| error.to_string())?;
    let opening = Opening {
        paths,
        keyring: Arc::new(keyring),
        server: Server::Proton,
        socket: socket.into(),
        own_folder: true,
        identity: Identity::this(None),
        clock: Arc::new(|time: &jiff::Zoned| format!("{:02}:{:02}", time.hour(), time.minute())),
        peer: None,
        keeper: cera_core::keyring_page::Keeper::Keyring,
        background: None,
        agents: None,
        notices: None,
        spotlight: None,
        login: None,
        meet_app: None,
        agent_command: None,
        names: cera_calendar::view::DateNames::default(),
        meetings: cera_core::meeting::Meetings::default(),
        system: None,
    };
    let process = Process::start(opening).await.map_err(|error| error.to_string())?;
    if let Some(core) = process.core()
        && crate::REQUESTS.load(std::sync::atomic::Ordering::SeqCst)
    {
        let _ = crate::GUARD.set(Arc::clone(core.guard()));
    }
    if process.held() {
        println!("Held: {}", cera_core::remote::starts::HELD_WORDS);
    }
    println!("Serving at {socket}; Enter or the end of input ends it.");
    tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
    })
    .await
    .map_err(|error| error.to_string())?;
    process.quit();
    Ok(())
}

/// Connects to `socket` as a tool, prints the accounts and the places, and with `mark` marks messages read through
/// the wire first.
pub async fn show(socket: &str, mark: Option<(&str, Vec<u64>)>) -> Result<(), String> {
    let (client, mut heard) = Client::connect(socket.as_ref(), App::Tool, None).await.map_err(|error| error.to_string())?;
    if let Ok(Event::Holding(page)) = heard.try_recv() {
        let offers: Vec<&str> = page.offers.iter().map(|offer| offer.title.as_str()).collect();
        println!("{}: {} ({})", page.title.as_deref().unwrap_or("Held"), page.words, offers.join(", "));
    }
    let lost = |_| "the core process's connection ended".to_owned();
    let mut accounts = client.open(View::Accounts).await.map_err(lost)?;
    let mut places = client.open(View::Places).await.map_err(lost)?;
    let accounts_now = first(&mut accounts).await?;
    let mut places_now = first(&mut places).await?;
    print_accounts(&accounts_now);
    print_places(&places_now);
    let Some((which, ids)) = mark else { return Ok(()) };
    let Rows::Accounts(rows) = &accounts_now else { return Err("not the accounts".into()) };
    let account = rows
        .iter()
        .find(|row| row.key == which || row.label == which || row.address.as_deref() == Some(which))
        .ok_or_else(|| format!("no account is {which}"))?;
    let command = Command { name: "mark-read".into(), account: Some(account.key.clone()), ids, ..Command::default() };
    let (ask, outcome) = client.command(command).await.map_err(lost)?;
    println!();
    println!("Mark as Read: {outcome:?}");
    // The sidebar as it changes, and Proton's word if it refuses, for a few seconds.
    let ends = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(ends) => break,
            changed = places.changed() => places_now = changed.map_err(lost)?,
            Some(event) = heard.recv() => if let Event::Failed { ask: failed, words } = event && failed == ask {
                println!("{words}");
            },
        }
    }
    println!();
    print_places(&places_now);
    Ok(())
}

async fn first(view: &mut Subscription) -> Result<Rows, String> {
    match tokio::time::timeout(WAIT, view.changed()).await {
        Ok(Ok(rows)) => Ok(rows),
        Ok(Err(_)) => Err("the core process's connection ended".into()),
        Err(_) => Err("the core process sent nothing in time".into()),
    }
}

fn print_accounts(rows: &Rows) {
    let Rows::Accounts(rows) = rows else { return };
    println!("Accounts:");
    if rows.is_empty() {
        println!("  none");
    }
    for AccountRow { key, label, address, standing, .. } in rows {
        let standing = match standing {
            Standing::Open { notice: None } => "open".to_owned(),
            Standing::Open { notice: Some(notice) } => format!("open; {}", notice.words),
            Standing::SignedOut { words } => words.clone(),
        };
        println!("  {label}  {}  {key}  {standing}", address.as_deref().unwrap_or("-"));
    }
}

fn print_places(rows: &Rows) {
    let Rows::Places(rows) = rows else { return };
    println!("Places:");
    let depth = |row: &PlaceRow| {
        let mut depth = 0;
        let mut parent = row.parent.as_deref();
        while let Some(key) = parent {
            depth += 1;
            parent = rows.iter().find(|other| other.key == key).and_then(|other| other.parent.as_deref());
        }
        depth
    };
    for row in rows {
        let id = row.id.map(|id| format!("  ({id})")).unwrap_or_default();
        println!("  {}{}  {}{id}", "  ".repeat(depth(row)), row.name, row.count);
    }
}
