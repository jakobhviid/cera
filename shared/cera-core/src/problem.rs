//! What went wrong with Proton, in terms a window can act on (ROADMAP.md, M1: "Errors the windows can act on"): the
//! SDK's errors say it as text, which a window can only show as it is.

use std::error::Error;

use mail_api_shared::ApiServiceError;
use mail_common::MailContextError;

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
}

impl Problem {
    /// Whether the same request may succeed later as it is.
    pub fn worth_retrying(&self) -> bool {
        matches!(self, Self::Offline | Self::SlowDown | Self::Unavailable)
    }

    /// The problem behind an SDK error, when an answer from Proton (or none) is behind it: the first API error in its
    /// chain of causes.
    pub fn of(error: &(dyn Error + 'static)) -> Option<Self> {
        std::iter::successors(Some(error), |&error| error.source()).find_map(|error| {
            if let Some(api) = error.downcast_ref::<ApiServiceError>() {
                return Self::from_api(api);
            }
            // The SDK's own error wraps the API error transparently, so its cause skips over it.
            match error.downcast_ref::<MailContextError>() {
                Some(MailContextError::Api(api)) => Self::from_api(api),
                _ => None,
            }
        })
    }

    fn from_api(error: &ApiServiceError) -> Option<Self> {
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
    fn only_passing_problems_are_worth_retrying() {
        assert!(Problem::Offline.worth_retrying());
        assert!(Problem::SlowDown.worth_retrying());
        assert!(Problem::Unavailable.worth_retrying());
        assert!(!Problem::SignedOut.worth_retrying());
        assert!(!Problem::Refused { code: 2001, message: String::new() }.worth_retrying());
    }
}
