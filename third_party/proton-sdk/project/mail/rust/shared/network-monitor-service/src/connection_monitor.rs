use crate::{Dues, NetworkMonitorService, NetworkStatusObserver, RequestNetworkStatus};
use tokio::sync::watch;

#[derive(Debug, Clone)]
enum ConnectionMonitorMode {
    Standalone,
    Monitored(watch::Sender<RequestNetworkStatus>, Dues),
}

#[derive(Clone)]
pub struct ConnectionMonitor {
    request_network_status: watch::Sender<RequestNetworkStatus>,
    mode: ConnectionMonitorMode,
}

impl ConnectionMonitor {
    /// In standalone mode the connection monitor is not registered with a network monitor
    /// service and only monitors the network connection it is attached to. This
    /// is mostly a compatability method
    #[must_use]
    pub fn standalone() -> Self {
        let (sender, _) = watch::channel(RequestNetworkStatus::Online);
        Self {
            request_network_status: sender,
            mode: ConnectionMonitorMode::Standalone,
        }
    }

    #[must_use]
    pub fn monitored(monitor: &NetworkMonitorService) -> Self {
        Self {
            request_network_status: monitor.request_watcher(),
            mode: ConnectionMonitorMode::Monitored(monitor.subscriber_watcher(), monitor.dues()),
        }
    }

    #[must_use]
    pub fn network_status_observer(&self) -> NetworkStatusObserver {
        let receiver = match &self.mode {
            ConnectionMonitorMode::Standalone => self.request_network_status.subscribe(),
            ConnectionMonitorMode::Monitored(sender, _) => sender.subscribe(),
        };
        NetworkStatusObserver::new(receiver)
    }

    pub fn update_request_status(&self, status: RequestNetworkStatus) {
        self.request_network_status.send_if_modified(|old_value| {
            if *old_value == status {
                return false;
            }
            // Cera, patch 0040: a request that finds the network gone makes the service's check due, counted from
            // here, before the request itself ends, until the background task has started the check.
            if status.is_offline()
                && let ConnectionMonitorMode::Monitored(_, dues) = &self.mode
            {
                dues.make_due();
            }
            *old_value = status;
            true
        });
    }
}
