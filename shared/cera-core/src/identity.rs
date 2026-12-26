//! The client identity Cera sends Proton (ARCHITECTURE.md, "Signing in"): honest, never Proton's own apps'.

use mail_core_common::datatypes::AppDetails;

/// The platform Cera runs on. Proton refuses the `external` platform for Mail (5002, "Invalid app version", checked
/// 2026-12-25), so Cera names its real platform, and its own section keeps it apart from Proton's `linux-mail`.
#[cfg(target_os = "macos")]
pub const PLATFORM: &str = "macos";
#[cfg(not(target_os = "macos"))]
pub const PLATFORM: &str = "linux";

/// Mail, with Cera's section: one session serves Mail, Calendar and Contacts.
pub const PRODUCT: &str = "mail-cera";

/// What the SDK puts in `x-pm-appversion` (`linux-mail-cera@<version>`) and the fork's client ID. The version is the
/// build's own (`product::VERSION`), never Cargo's 0.0.0, so Proton can tell one release from another.
pub fn app_details() -> AppDetails {
    AppDetails {
        platform: PLATFORM.to_owned(),
        product: PRODUCT.to_owned(),
        version: crate::product::VERSION.to_owned(),
    }
}

/// The client ID Proton's sign-in page and API see: `linux-mail-cera` or `macos-mail-cera`.
pub fn client_id() -> String {
    format!("{PLATFORM}-{PRODUCT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_id_is_one_protons_page_accepts_for_mail() {
        assert_eq!(client_id(), format!("{PLATFORM}-mail-cera"));
        assert!(crate::sign_in::is_mail_client_id(&client_id()));
    }

    #[test]
    fn muon_parses_the_identity() {
        for version in [crate::product::VERSION, "0.1.0", "1.12.3"] {
            let version = format!("{}@{}", client_id(), version);
            assert!(mail_muon::App::new(&version).is_ok(), "{version}");
        }
    }

    #[test]
    fn the_identity_carries_the_builds_version() {
        assert_eq!(app_details().version, crate::product::VERSION);
    }
}
