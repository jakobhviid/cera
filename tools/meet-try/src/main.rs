//! `meet-try`: a lab account joins its own Personal room natively, on Proton's Meet core in Cera (`cera-meet`) and
//! Cera's call engine (`cera-call`, Vox Nubis's engine on LiveKit's signalling), for native Meet's live tries
//! (docs/design/meet-native-spike.md, "MN1" and "MN3"). For the lab's accounts alone, on `cera-dev`'s kept sessions;
//! never a person's (AGENTS.md).
//!
//! What it does, every request counted and listed at the end:
//! 1. opens Cera's core on `cera-dev`'s stores and the account's kept session (Cera's own requests, by its guard);
//! 2. forks the session for Meet's core (`POST auth/v4/sessions/forks`, child `linux-mail-cera`, dependent), which the
//!    core takes; the key passphrase goes to the core in memory;
//! 3. reads the user and the upcoming meetings, where the Personal room is (`--stage api` stops here);
//! 4. joins it as Meet's apps do: the link's password proved, the LiveKit token, the MLS group (`--stage join` stays
//!    in the group alone for `--seconds`);
//! 5. joins the LiveKit room (`--stage media`, the default) as `cera_call::Room`: it sends a test pattern and a tone,
//!    sealed with each epoch's key as the core gives it, and opens every frame others send;
//! 6. leaves (LiveKit, then the MLS group) and ends the fork, always with `DELETE core/v4/auth?Child=1`.
//!
//! It stops at once when Meet's requests pass their limits (`cera_meet::Limits::JOIN`), and leaves cleanly.
//!
//! `--join-link F` is MN2's check instead: it joins the meeting whose link the file holds through Cera's own path
//! (`cera_core::meeting::Meetings`, `cera_meet::live::MeetHost`, `cera_meet::meeting::run`), as a window will, and
//! prints the meeting's state as it changes ([`through`]). `--stage api --link-file F` writes the Personal room's link
//! for it and leaves the file; remove it after.
//!
//! Build and run in the `cera` toolbox, from this folder (its own workspace, so the try stays out of Cera's lock):
//!
//! ```sh
//! cargo run -- "Jane Doe" --video clip.ivf --audio tone.ogg --seconds 60
//! ```
//!
//! The media, made once with ffmpeg (libvpx, libopus):
//!
//! ```sh
//! ffmpeg -f lavfi -i testsrc2=size=640x360:rate=15 -t 20 -c:v libvpx -b:v 600k -g 30 -auto-alt-ref 0 \
//!   -deadline realtime -cpu-used 8 -error-resilient 1 clip.ivf
//! ffmpeg -f lavfi -i sine=frequency=440:sample_rate=48000 -t 20 -ac 1 -c:a libopus -b:a 32k -frame_duration 20 \
//!   -application voip tone.ogg
//! ```

mod call;
#[path = "../../cera-dev/src/keyring.rs"]
mod keyring;
mod media;
mod through;
mod wire;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cera_core::core::{Core, Paths, Server};
use cera_meet::proton_meet_core::domain::user::models::meeting::MeetingType;
use cera_meet::proton_meet_core::infra::storage::StoreKey;
use cera_meet::{Identity, Limits, Meet, Requests};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::Layer as _;
use zeroize::Zeroizing;

/// The lab's accounts by their display names (AGENTS.md): the try runs on no other.
const LAB: [&str; 2] = ["Jane Doe", "John Smith"];
/// The most requests the core's `muon` may put on the wire in one try, its own included.
const WIRE_LIMIT: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Stage {
    Api,
    Join,
    Media,
}

struct Args {
    account: String,
    stage: Stage,
    seconds: u64,
    video: Option<PathBuf>,
    audio: Option<PathBuf>,
    /// Where to put the room's guest link, for the web client on the lab's VM to join by: a file only its owner
    /// reads, removed when the try ends (left by `--stage api`, for `--join-link`); never printed.
    link_file: Option<PathBuf>,
    /// MN2's check: join the meeting whose link this file holds through Cera's own path (`cera_core::meeting`,
    /// `cera_meet::live::MeetHost`, `cera_meet::meeting::run`) instead of the try's own steps. The file is left as it
    /// is (the caller removes it).
    join_link: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let account = args.next().ok_or("meet-try <lab account> [--stage api|join|media] [--seconds N] [--video F.ivf] [--audio F.ogg] [--link-file F] [--join-link F]")?;
    let mut parsed = Args { account, stage: Stage::Media, seconds: 30, video: None, audio: None, link_file: None, join_link: None };
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| format!("{flag} wants a value"))?;
        match flag.as_str() {
            "--stage" => {
                parsed.stage = match value.as_str() {
                    "api" => Stage::Api,
                    "join" => Stage::Join,
                    "media" => Stage::Media,
                    _ => return Err(format!("no stage {value}")),
                }
            }
            "--seconds" => parsed.seconds = value.parse().map_err(|_| "--seconds wants a number")?,
            "--video" => parsed.video = Some(PathBuf::from(value)),
            "--audio" => parsed.audio = Some(PathBuf::from(value)),
            "--link-file" => parsed.link_file = Some(PathBuf::from(value)),
            "--join-link" => parsed.join_link = Some(PathBuf::from(value)),
            _ => return Err(format!("no flag {flag}")),
        }
    }
    parsed.seconds = parsed.seconds.min(120);
    Ok(parsed)
}

/// `cera-dev`'s stores, as it finds them.
fn paths() -> Result<Paths, String> {
    if let Some(home) = std::env::var_os("CERA_DEV_HOME") {
        let home = PathBuf::from(home);
        return Ok(Paths { data: home.join("data"), cache: home.join("cache") });
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no HOME")?;
    let xdg = |name: &str, fallback: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| home.join(fallback));
    Ok(Paths { data: xdg("XDG_DATA_HOME", ".local/share").join("cera-dev"), cache: xdg("XDG_CACHE_HOME", ".cache").join("cera-dev") })
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tokio::main]
async fn main() {
    let wire = wire::Wire::new();
    let only_muon = tracing_subscriber::filter::Targets::new().with_target("muon", tracing::Level::DEBUG);
    tracing_subscriber::registry().with(wire.clone().with_filter(only_muon)).init();
    let code = match run(wire).await {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("meet-try: {why}");
            1
        }
    };
    std::process::exit(code);
}

async fn run(wire: wire::Wire) -> Result<(), String> {
    let args = args()?;
    let paths = paths()?;
    let keyring: Arc<dyn cera_core::keyring::Keyring> = Arc::new(keyring::LabFile::open(paths.data.join("keyring")).map_err(error)?);
    let core = Core::open(&paths, keyring, Server::Proton).await.map_err(error)?;
    let kept = core.accounts().await.map_err(error)?;
    let account = kept
        .iter()
        .find(|kept| kept.display_name.as_deref() == Some(args.account.as_str()))
        .ok_or_else(|| format!("no kept account is named {}", args.account))?;
    if !LAB.contains(&args.account.as_str()) {
        return Err("meet-try runs on the lab's accounts alone".to_owned());
    }
    let open = core.open_account(&account.user_id, false).await.map_err(error)?;
    println!("Account: {} (kept session)", args.account);
    if let Some(file) = &args.join_link {
        return through(&core, open, &account.user_id, &args, file, &wire).await;
    }
    let session = open.lab_session();

    // The key passphrase, for the core's keys, in memory alone.
    let secret = session.expose_key_secret().await.ok_or("the session has no key passphrase")?;
    let passphrase = Zeroizing::new(std::str::from_utf8(secret.expose_secret().as_bytes()).map_err(error)?.to_owned());
    drop(secret);

    // The fork, for the core: one request, from Cera's session (Cera's guard counts it).
    let body = serde_json::json!({ "ChildClientID": cera_core::identity::client_id(), "Independent": 0 });
    let fork = HttpReq::new(Method::POST, "/auth/v4/sessions/forks").body_json(body).map_err(error)?;
    let answer: serde_json::Value = fork.send_with(session).await.map_err(error)?.ok().map_err(error)?.into_body_json().map_err(error)?;
    let selector = answer["Selector"].as_str().ok_or("Proton's fork had no selector")?.to_owned();
    println!("Fork made for {}.", cera_core::identity::client_id());

    let stores = paths.cache.join("meet-try");
    std::fs::create_dir_all(&stores).map_err(error)?;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(error)?;
    let requests = Requests::new(Limits::JOIN);
    let identity = Identity::cera();
    let meet = Meet::open(&identity, &stores, StoreKey::new(key), &account.user_id, passphrase, requests.clone()).await.map_err(error)?;

    let mut stats = None;
    let mut joined = false;
    let mut taken = false;
    let outcome = async {
        meet.take_fork(&selector).await.map_err(error)?;
        taken = true;
        println!("Fork taken by Meet's core, as {}.", identity.app_version);
        let app = meet.app().clone();
        app.fetch_user_state(account.user_id.clone(), true).await.map_err(error)?;
        let upcoming = app.get_upcoming_meetings().await.map_err(error)?;
        let personal = upcoming.into_iter().find(|meeting| meeting.meeting_type == MeetingType::Personal);
        println!("Upcoming meetings read; a Personal room: {}.", if personal.is_some() { "yes" } else { "no" });
        let personal = personal.ok_or("the account has no Personal room")?;
        println!("The Personal room has a waiting room: {}.", personal.waiting_room.unwrap_or(0) == 1);
        if let Some(path) = &args.link_file {
            use std::io::Write as _;
            use std::os::unix::fs::OpenOptionsExt as _;
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(error)?;
            writeln!(file, "https://meet.proton.me/join/id-{}#pwd-{}", personal.meeting_link_name, personal.meeting_password).map_err(error)?;
            println!("The guest link is in the link file.");
        }
        if args.stage == Stage::Api {
            return Ok(());
        }
        let info = app
            .authenticate_meeting_link(personal.meeting_link_name.clone(), personal.meeting_password.clone(), format!("{} (Cera)", args.account))
            .await
            .map_err(error)?;
        println!("The link's password proved; LiveKit token given; {} in the meeting.", info.participants_count);
        app.join_meeting_from_info2(&info, personal.meeting_password.clone(), None, false).await.map_err(error)?;
        joined = true;
        let (group_key, epoch) = app.get_group_key().await.map_err(error)?;
        println!("Joined the MLS group at epoch {epoch}.");
        // Each epoch's group key goes to the room as the core gives it; the room derives the frame key.
        let (key_tx, key_rx) = tokio::sync::mpsc::unbounded_channel::<(String, u64)>();
        let _ = key_tx.send((group_key, epoch));
        let handler_app = app.clone();
        app.set_mls_group_update_handler(move |_room, _reason| {
            let (app, keys) = (handler_app.clone(), key_tx.clone());
            Box::pin(async move {
                if let Ok((group_key, epoch)) = app.get_group_key().await {
                    println!("The MLS group moved to epoch {epoch}; its key goes to the room.");
                    let _ = keys.send((group_key, epoch));
                }
            })
        })
        .await;
        // The web client's guest, admitted from the waiting room as the host's app would; two at most, so a loop of
        // requests cannot follow.
        let admitted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (admit_app, link_name) = (app.clone(), personal.meeting_link_name.clone());
        app.set_join_request_handler(move |change, request_id, _participant, _expires| {
            let (app, link_name, admitted) = (admit_app.clone(), link_name.clone(), admitted.clone());
            Box::pin(async move {
                // The change's type is the core's, private to it: told by its name.
                if format!("{change:?}") == "Added" && admitted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 {
                    match app.admit_waiting_room_join_request(link_name, request_id).await {
                        Ok(()) => println!("A guest asked to join; admitted."),
                        Err(why) => println!("A guest asked to join; admitting failed: {why}"),
                    }
                }
            })
        })
        .await;
        let stop = || {
            requests.stopped().or_else(|| (wire.count() > WIRE_LIMIT).then(|| format!("more than {WIRE_LIMIT} requests on muon's wire")))
        };
        if args.stage == Stage::Join {
            for _ in 0..args.seconds {
                if let Some(why) = stop() {
                    return Err(format!("stopped: {why}"));
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            return Ok(());
        }
        let read = |path: &Option<PathBuf>| path.as_ref().map(std::fs::read).transpose().map_err(error);
        let video = read(&args.video)?;
        let video_size = video.as_deref().and_then(media::ivf_size).unwrap_or((640, 360));
        let media = call::Media {
            video: video.map(|bytes| media::ivf_frames(&bytes)).transpose()?.unwrap_or_default(),
            audio: read(&args.audio)?.map(|bytes| media::ogg_opus_packets(&bytes)).transpose()?.unwrap_or_default(),
            video_size,
        };
        println!("Joining LiveKit's room; sending {} video frames and {} audio packets in a loop for {} s.", media.video.len(), media.audio.len(), args.seconds);
        stats = Some(call::run(&info.websocket_url, &info.access_token, key_rx, media, args.seconds, stop).await?);
        Ok::<(), String>(())
    }
    .await;

    // Leaving, whatever happened: the MLS group, then the fork, always with Child=1.
    if joined {
        match meet.app().leave_meeting().await {
            Ok(()) => println!("Left the meeting."),
            Err(why) => println!("Leaving the meeting failed: {why}"),
        }
    }
    if taken {
        match meet.end_fork().await {
            Ok(()) => println!("Fork ended (DELETE core/v4/auth?Child=1)."),
            Err(why) => println!("THE FORK WAS NOT ENDED: {why}"),
        }
    } else {
        println!("The fork was not taken; it lapses unused.");
    }
    drop(meet);
    let _ = std::fs::remove_dir_all(&stores);
    // `--stage api` leaves the link for `--join-link`, whose caller removes it.
    if let (Some(path), false) = (&args.link_file, args.stage == Stage::Api) {
        let _ = std::fs::remove_file(path);
    }

    report(&core, &account.user_id, &requests, &wire, stats.as_ref());
    outcome
}

/// MN2's check, through Cera's own path ([`through`]), and its report.
async fn through(core: &Core, open: cera_core::core::OpenAccount, user_id: &str, args: &Args, file: &std::path::Path, wire: &wire::Wire) -> Result<(), String> {
    let link = std::fs::read_to_string(file).map_err(error)?;
    let link = link.lines().next().unwrap_or_default().trim().to_owned();
    let read = |path: &Option<PathBuf>| path.as_ref().map(std::fs::read).transpose().map_err(error);
    let video = read(&args.video)?;
    let video_size = video.as_deref().and_then(media::ivf_size).unwrap_or((640, 360));
    let media = call::Media {
        video: video.map(|bytes| media::ivf_frames(&bytes)).transpose()?.unwrap_or_default(),
        audio: read(&args.audio)?.map(|bytes| media::ogg_opus_packets(&bytes)).transpose()?.unwrap_or_default(),
        video_size,
    };
    let stores = paths()?.cache.join("meet-try-meetings");
    let name = format!("{} (Cera)", args.account);
    let stop = || (wire.count() > WIRE_LIMIT).then(|| format!("more than {WIRE_LIMIT} requests on muon's wire"));
    let outcome = through::run(Arc::new(open), user_id, &link, &name, media, args.seconds, "Hello from Cera (MN2)", stores.clone(), stop).await;
    let _ = std::fs::remove_dir_all(&stores);
    let (seen, requests, last) = outcome?;
    println!("\n== The meeting's timeline");
    for line in &seen.timeline {
        println!("  {line}");
    }
    println!("\n== How it ended: {:?}", last.phase);
    let requests = requests.unwrap_or_else(|| Requests::new(Limits::JOIN));
    let stats = seen.stats.map(|stats| call::Report { stats, ..call::Report::default() });
    report(core, user_id, &requests, wire, stats.as_ref());
    Ok(())
}

fn report(core: &Core, user_id: &str, requests: &Requests, wire: &wire::Wire, stats: Option<&call::Report>) {
    println!("\n== Cera's own requests (its guard), by kind");
    for account in core.guard().accounts() {
        let label = if account == user_id { "the account" } else { "another key" };
        for (kind, count) in core.guard().sent(&account) {
            println!("  {label}: {count} x {kind}");
        }
    }
    println!("\n== Meet's core, as it asked (observer): its API through muon, the MLS service, the MLS WebSocket");
    for seen in requests.seen() {
        let mark = if seen.refused { " (refused)" } else { "" };
        println!("  +{:>6} ms  {} {}{mark}", seen.after.as_millis(), seen.method, seen.path);
    }
    println!("\n== On muon's wire (the core's muon, its own requests included)");
    for seen in wire.seen() {
        println!("  +{:>6} ms  {} {} {}", seen.after_ms, seen.method, seen.host, seen.path);
    }
    if let Some(stats) = stats {
        println!("\n== LiveKit (cera_call::Room: one signalling WebSocket)\n  {stats:#?}");
    }
}
