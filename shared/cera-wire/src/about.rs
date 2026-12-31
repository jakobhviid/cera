//! The words About shows beyond the build's own: the non-affiliation notice (AGENTS.md, "Say that we are unofficial"),
//! the same in GNOME's About window, the Mac's About panel and the sign-in page, so no app words it itself.

/// The non-affiliation notice.
pub const NOTICE: &str = "Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or \
sponsored by Proton AG. \"Proton\", \"Proton Mail\" and \"Proton Calendar\" are used only to describe the service \
this software works with, and remain the marks of their owner.";

#[cfg(test)]
mod tests {
    #[test]
    fn the_notice_says_it_is_unofficial_and_not_affiliated() {
        assert!(super::NOTICE.contains("unofficial") && super::NOTICE.contains("not affiliated"));
    }
}
