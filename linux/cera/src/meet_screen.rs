//! A screen shared in a meeting on GNOME (the feature `meet`): the ScreenCast portal's chooser, its PipeWire stream and
//! the pipeline that scales it to what Meet's share is sent at. Taken from Vox Nubis's `vox_linux::media`
//! (`choose_screen`, `screen_frames`; MIT, the maintainer's own; `shared/cera-call/NOTICE.md`), with its lessons: the
//! portal's session lasts while its task waits, and ends when the share is dropped or the system ends it (GNOME's Stop in
//! its top bar); and a screen's pixels are square, which GNOME's screencast does not say (1/2147483647, which the scaler
//! cannot work with), so a converter and a caps setter stand in front of it.

use std::os::fd::{AsRawFd, OwnedFd};

use cera_wire::meeting::Trouble;

/// What a shared screen is sent at: Meet's own share is 16:9 without simulcast (`useCurrentScreenShare.ts`), here at
/// 720p and 10 frames a second, the screen's shape kept by borders.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub const FPS: u32 = 10;

/// Tells the portal the app's ID, once, before any other portal call. A program outside a sandbox has no app ID the
/// portal can read unless the desktop started it in a scope named for the app; then GNOME's dialog says "An app" wants to
/// share the screen. The portal's host registry takes the ID from the program itself. In a Flatpak, and where the portal
/// is older, it does nothing; a failure is ignored.
pub async fn introduce() {
    static INTRODUCED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    INTRODUCED
        .get_or_init(|| async {
            let Ok(app_id) = ashpd::AppID::try_from(cera_linux::APP_ID) else { return };
            if let Err(error) = ashpd::register_host_app(app_id).await {
                tracing::info!("the portal does not know the app's name: {error}");
            }
        })
        .await;
}

/// A screen being shared through the ScreenCast portal: the PipeWire stream it gave, kept open while this lives.
pub struct ScreenShare {
    /// The PipeWire remote and the stream's node; none for a test pattern.
    stream: Option<(OwnedFd, u32)>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    closed: Option<tokio::sync::oneshot::Receiver<()>>,
}

impl ScreenShare {
    /// Resolves when the system ended the share by itself, once.
    pub fn take_closed(&mut self) -> Option<tokio::sync::oneshot::Receiver<()>> {
        self.closed.take()
    }

    /// The pipeline's start: the stream, as pictures of square pixels.
    pub fn source(&self) -> String {
        match &self.stream {
            Some((fd, node)) => format!(
                "pipewiresrc fd={} path={node} do-timestamp=true keepalive-time=1000 ! videoconvert ! capssetter caps=\"video/x-raw,pixel-aspect-ratio=1/1\"",
                fd.as_raw_fd()
            ),
            None => "videotestsrc is-live=true pattern=smpte ! videoconvert".to_owned(),
        }
    }
}

impl Drop for ScreenShare {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// What came of asking for a screen: the share, or why not. A person who closes the chooser chose nothing, which is
/// no trouble (`Ok(None)`).
pub async fn choose() -> Result<Option<ScreenShare>, Trouble> {
    use ashpd::desktop::PersistMode;
    use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
    // In a build of one's own with the test sources on, a test pattern stands for the screen (the lab's VMs have no one to
    // answer the chooser).
    if crate::meet_devices::test_sources() {
        return Ok(Some(ScreenShare { stream: None, stop: None, closed: None }));
    }
    introduce().await;
    let proxy = Screencast::new().await.map_err(|_| Trouble::Failed)?;
    let session = proxy.create_session(Default::default()).await.map_err(|_| Trouble::Failed)?;
    proxy
        .select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_cursor_mode(CursorMode::EMBEDDED)
                .set_sources(SourceType::MONITOR | SourceType::WINDOW)
                .set_multiple(false)
                .set_persist_mode(PersistMode::DoNot),
        )
        .await
        .map_err(|_| Trouble::Failed)?;
    let started = proxy.start(&session, None, Default::default()).await.map_err(|_| Trouble::Failed)?;
    let response = match started.response() {
        Ok(response) => response,
        // The person closed the chooser.
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => return Ok(None),
        Err(ashpd::Error::Response(_)) => return Err(Trouble::Refused),
        Err(_) => return Err(Trouble::Failed),
    };
    let stream = response.streams().first().ok_or(Trouble::Failed)?;
    let node = stream.pipe_wire_node_id();
    let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await.map_err(|_| Trouble::Failed)?;
    // The portal's session lasts while its task waits; dropping the share ends it. The system may end it too (its
    // Closed signal), which the share's owner hears.
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (tell_closed, closed) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        use futures::StreamExt;
        let ended_by_system = async {
            match session.receive_closed().await {
                Ok(signals) => {
                    let mut signals = std::pin::pin!(signals);
                    signals.next().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = stopped => {
                let _ = session.close().await;
            }
            _ = ended_by_system => {
                let _ = tell_closed.send(());
            }
        }
        drop(proxy);
    });
    Ok(Some(ScreenShare { stream: Some((fd, node)), stop: Some(stop), closed: Some(closed) }))
}
