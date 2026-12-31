use regex::Regex;
use std::fmt;
use std::sync::LazyLock;

static MEETING_LINK_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9ABCDEFGHJKMNPQRSTVWXYZ]{10}$").unwrap());

#[derive(Debug, Clone)]
pub enum MeetingLinkNameError {
    InvalidFormat(String),
}

impl fmt::Display for MeetingLinkNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(s) => {
                write!(
                    f,
                    "Invalid meeting link name '{}': must be exactly 10 uppercase alphanumeric characters (excluding I, L, O, U)",
                    s
                )
            }
        }
    }
}

impl std::error::Error for MeetingLinkNameError {}

#[derive(Debug, Clone)]
pub struct MeetingLinkName(String);

impl MeetingLinkName {
    pub fn new(meeting_link_name: String) -> Result<Self, MeetingLinkNameError> {
        if !MEETING_LINK_REGEX.is_match(&meeting_link_name) {
            return Err(MeetingLinkNameError::InvalidFormat(meeting_link_name));
        }
        Ok(Self(meeting_link_name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MeetingLinkName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<&str> for MeetingLinkName {
    type Error = MeetingLinkNameError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_meeting_link_name() {
        let valid_names = vec!["ABCDEFGHJK", "0123456789", "A1B2C3D4E5", "ZYXWVTSRQP"];

        for name in valid_names {
            let result = MeetingLinkName::try_from(name);
            assert!(result.is_ok(), "Expected {} to be valid", name);
            assert_eq!(result.unwrap().as_str(), name);
        }
    }

    #[test]
    fn test_invalid_meeting_link_name_too_short() {
        let result = MeetingLinkName::try_from("ABC");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_meeting_link_name_too_long() {
        let result = MeetingLinkName::try_from("ABCDEFGHJK123");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_meeting_link_name_lowercase() {
        let result = MeetingLinkName::try_from("abcdefghjk");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_meeting_link_name_special_chars() {
        let result = MeetingLinkName::try_from("ABCD@FGHJK");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_meeting_link_name_excluded_chars() {
        let invalid_names = vec!["ABCDEFGHIJ", "ABCDEFGHL", "ABCDEFGHO", "ABCDEFGHU"];

        for name in invalid_names {
            let result = MeetingLinkName::try_from(name);
            assert!(result.is_err(), "Expected {} to be invalid", name);
        }
    }

    #[test]
    fn test_meeting_link_name_display() {
        let name = MeetingLinkName::try_from("ABCDEFGHJK").unwrap();
        assert_eq!(format!("{}", name), "ABCDEFGHJK");
    }

    #[test]
    fn test_meeting_link_name_from_str() {
        let name = MeetingLinkName::try_from("ABCDEFGHJK").unwrap();
        assert_eq!(name.as_str(), "ABCDEFGHJK");
    }
}
