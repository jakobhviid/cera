#[derive(Clone, Debug, Default)]
pub struct SearchOptions {
    pub keywords: Option<String>,
    /// Only messages whose sender matches (Proton's `From`): an address, or part of one.
    pub from: Option<String>,
    /// Only messages whose recipients in To match (Proton's `To`): an address, or part of one.
    pub to: Option<String>,
    /// Only messages whose subject matches (Proton's `Subject`).
    pub subject: Option<String>,
    /// Only messages with attachments (`true`) or without (`false`).
    pub attachments: Option<bool>,
    /// Only messages at or after this time (seconds since the Unix epoch).
    pub begin: Option<u64>,
    /// Only messages at or before this time (seconds since the Unix epoch).
    pub end: Option<u64>,
    /// Proton's search alone: the on-device index is not asked, for a client that searches it itself and shows
    /// where each result was found. The index's matches the store cannot resolve are then never fetched one by one.
    pub proton_only: bool,
}

impl SearchOptions {
    /// Whether the options ask for nothing but keywords: only then can the on-device index, which knows nothing of
    /// the other options, answer them.
    pub fn keywords_only(&self) -> bool {
        self.from.is_none() && self.to.is_none() && self.subject.is_none() && self.attachments.is_none() && self.begin.is_none() && self.end.is_none()
    }
}

impl<A: Into<String>> From<A> for SearchOptions {
    fn from(value: A) -> Self {
        Self {
            keywords: Some(value.into()),
            ..Self::default()
        }
    }
}
