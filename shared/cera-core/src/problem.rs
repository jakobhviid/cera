//! What went wrong with Proton, in terms a window can act on (ROADMAP.md, M1: "Errors the windows can act on"): the
//! SDK's errors say it as text, which a window can only show as it is.

use std::error::Error;

use core_event_loop::EventLoopError;
use mail_api_shared::ApiServiceError;
use mail_common::MailContextError;
use mail_contacts_common::error::ContactError;
use mail_core_common::actions::event_poll::ActionEventLoopError;
use mail_core_common::event_loop::event_provider::CoreEventProviderError;
use mail_muon::StatusErr;

/// Why Proton could not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    /// Proton could not be reached: no network, or the connection broke. Worth trying again once online.
    #[error("Proton could not be reached")]
    Offline,
    /// Proton no longer knows the session (it was signed out elsewhere, or the password changed): sign in again.
    #[error("the account is signed out")]
    SignedOut,
    /// Proton asked Cera to slow down, and the SDK's own waits for it ran out. Worth trying again later.
    #[error("Proton asked to slow down")]
    SlowDown,
    /// Proton's servers failed. Worth trying again later.
    #[error("Proton is not answering as it should")]
    Unavailable,
    /// Proton refused the request, with its code and its words for why.
    #[error("Proton refused ({code}): {message}")]
    Refused { code: u32, message: String },
    /// Cera's request guard refused it, unsent: its kind was asked far more often than a person's use asks, and it
    /// stays stopped a while (ARCHITECTURE.md, "The request guard"). A bug in Cera, not Proton's doing.
    #[error(transparent)]
    Stopped(#[from] crate::guard::Stopped),
}

/// The error inside one of the SDK's errors that hide it from `source()`: those that wrap it transparently (whose
/// `source()` is the wrapped error's own cause; a contact's fetch is one), and the event loop's, which shows it without naming it a cause.
fn inside<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a (dyn Error + 'static)> {
    if let Some(MailContextError::Api(api)) = error.downcast_ref() {
        return Some(api);
    }
    if let Some(ActionEventLoopError::EventLoop(event_loop)) = error.downcast_ref() {
        return Some(event_loop);
    }
    if let Some(CoreEventProviderError::Api(api)) = error.downcast_ref() {
        return Some(api);
    }
    if let Some(ContactError::Api(api)) = error.downcast_ref() {
        return Some(api);
    }
    match error.downcast_ref::<EventLoopError>()? {
        EventLoopError::Provider(provider) => Some(&**provider),
        EventLoopError::Subscriber(_, subscriber) | EventLoopError::Refresh(_, subscriber) => Some(&**subscriber),
        _ => None,
    }
}

impl Problem {
    /// Whether the same request may succeed later as it is.
    pub fn worth_retrying(&self) -> bool {
        matches!(self, Self::Offline | Self::SlowDown | Self::Unavailable)
    }

    /// The problem behind an SDK error, when an answer from Proton (or none) is behind it: the first API error in its
    /// chain of causes.
    pub fn of(error: &(dyn Error + 'static)) -> Option<Self> {
        std::iter::successors(Some(error), |&error| inside(error).or_else(|| error.source())).find_map(|error| {
            if let Some(stopped) = error.downcast_ref::<crate::guard::Stopped>() {
                return Some(Self::Stopped(stopped.clone()));
            }
            if let Some(api) = error.downcast_ref::<ApiServiceError>() {
                return Self::from_api(api);
            }
            if let Some(StatusErr(status, response)) = error.downcast_ref::<StatusErr>() {
                return Some(Self::from_status(status.as_u16(), response.body()));
            }
            // A request Cera made itself that never reached Proton: `muon`'s own error, read as the SDK reads it for
            // its requests (`From<mail_muon::Error> for ApiServiceError`). An answer inside it is the next cause.
            if let Some(muon) = error.downcast_ref::<mail_muon::Error>() {
                use mail_muon::error::ErrorKind;
                let timed_out = muon.source().is_some_and(|source| source.is::<mail_muon::common::Timeout>());
                let unreached = matches!(
                    muon.kind(),
                    ErrorKind::Tls | ErrorKind::Resolve | ErrorKind::Dial | ErrorKind::Connect | ErrorKind::Send
                );
                if timed_out || unreached {
                    return Some(Self::Offline);
                }
            }
            match error.downcast_ref::<EventLoopError>() {
                // Proton's events from a product whose error type the SDK keeps private: whether the network
                // failed is all it says.
                Some(EventLoopError::Provider(provider)) if provider.is_network_failure() => Some(Self::Offline),
                _ => None,
            }
        })
    }

    /// The problem in an answer to a request Cera made itself (`muon`'s `ok()`): the status, and Proton's code and
    /// words in the body, as the SDK reads them for its own requests.
    fn from_status(status: u16, body: &[u8]) -> Self {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Answer {
            code: Option<u32>,
            error: Option<String>,
        }
        let answer = serde_json::from_slice::<Answer>(body).ok();
        let (code, message) = answer.map(|answer| (answer.code, answer.error)).unwrap_or_default();
        match (status, code) {
            // `muon` refreshed the session after a first 401 and asked again: a second one with Proton's code is
            // Proton refusing this request (the session reaches everything else), not the session ending.
            (401, None) => Self::SignedOut,
            (429, _) => Self::SlowDown,
            (500..=599, _) => Self::Unavailable,
            _ => Self::Refused { code: code.unwrap_or(u32::from(status)), message: message.unwrap_or_default() },
        }
    }

    fn from_api(error: &ApiServiceError) -> Option<Self> {
        // The SDK keeps only the text of an error it did not make (`From<mail_muon::Error>`), the guard's among them.
        if let ApiServiceError::UnknownError(text) = error
            && let Some(stopped) = crate::guard::Stopped::read(text)
        {
            return Some(Self::Stopped(stopped));
        }
        if error.is_network_failure() {
            return Some(Self::Offline);
        }
        match error {
            ApiServiceError::Unauthorized(..) => Some(Self::SignedOut),
            ApiServiceError::TooManyRequests(..) => Some(Self::SlowDown),
            _ if error.is_server_failure() => Some(Self::Unavailable),
            _ => error
                .to_proton_error()
                .map(|info| Self::Refused { code: info.code, message: info.error.unwrap_or_default() }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_api_shared::ApiErrorInfo;

    fn refusal(code: u32) -> Option<ApiErrorInfo> {
        Some(ApiErrorInfo { code, error: Some("No".to_owned()), details: None })
    }

    #[test]
    fn each_answer_is_a_problem_a_window_knows() {
        let cases = [
            (ApiServiceError::ConnectionError("refused".into()), Some(Problem::Offline)),
            (ApiServiceError::Timeout("slow".into()), Some(Problem::Offline)),
            (ApiServiceError::Unauthorized("401".into(), None), Some(Problem::SignedOut)),
            (ApiServiceError::TooManyRequests("429".into(), None), Some(Problem::SlowDown)),
            (ApiServiceError::ServiceUnavailable("503".into(), None), Some(Problem::Unavailable)),
            (
                ApiServiceError::UnprocessableEntity("422".into(), refusal(2001)),
                Some(Problem::Refused { code: 2001, message: "No".into() }),
            ),
            (ApiServiceError::ResponseError("garbled".into()), None),
        ];
        for (error, problem) in cases {
            assert_eq!(Problem::of(&error), problem, "{error}");
        }
    }

    #[test]
    fn the_sdks_own_error_gives_up_the_answer_inside() {
        let error = MailContextError::Api(ApiServiceError::Unauthorized("401".into(), None));
        assert_eq!(Problem::of(&error), Some(Problem::SignedOut));
    }

    #[test]
    fn an_answer_to_cera_s_own_request_gives_protons_words() {
        let refused = Problem::from_status(403, br#"{"Code":2011,"Error":"Upgrade to use contact groups"}"#);
        assert_eq!(refused, Problem::Refused { code: 2011, message: "Upgrade to use contact groups".to_owned() });
        assert_eq!(Problem::from_status(400, b"not JSON"), Problem::Refused { code: 400, message: String::new() });
        assert_eq!(Problem::from_status(401, b""), Problem::SignedOut);
        let scoped = Problem::from_status(401, br#"{"Code":9101,"Error":"Not allowed"}"#);
        assert_eq!(scoped, Problem::Refused { code: 9101, message: "Not allowed".to_owned() });
        assert_eq!(Problem::from_status(429, b""), Problem::SlowDown);
        assert_eq!(Problem::from_status(503, b""), Problem::Unavailable);
    }

    #[test]
    fn only_passing_problems_are_worth_retrying() {
        assert!(Problem::Offline.worth_retrying());
        assert!(Problem::SlowDown.worth_retrying());
        assert!(Problem::Unavailable.worth_retrying());
        assert!(!Problem::SignedOut.worth_retrying());
        assert!(!Problem::Refused { code: 2001, message: String::new() }.worth_retrying());
    }
}
