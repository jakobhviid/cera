//! The client identity Cera sends Proton (ARCHITECTURE.md, "Signing in"): honest, never Proton's own apps'.

use mail_core_common::datatypes::AppDetails;

/// The API's platform for clients that are not Proton's own.
pub const PLATFORM: &str = "external";

/// Mail, with Cera's section: one session serves Mail, Calendar and Contacts.
pub const PRODUCT: &str = "mail-cera";

/// What the SDK puts in `x-pm-appversion` (`external-mail-cera@<version>`) and the fork's client ID.
pub fn app_details() -> AppDetails {
    AppDetails {
        platform: PLATFORM.to_owned(),
        product: PRODUCT.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// The client ID Proton's sign-in page and API see: `external-mail-cera`.
pub fn client_id() -> String {
    format!("{PLATFORM}-{PRODUCT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_id_is_one_protons_page_accepts_for_mail() {
        assert_eq!(client_id(), "external-mail-cera");
        assert!(crate::sign_in::is_mail_client_id(&client_id()));
    }

    #[test]
    fn muon_parses_the_identity() {
        let version = format!("{}@{}", client_id(), env!("CARGO_PKG_VERSION"));
        assert!(mail_muon::App::new(&version).is_ok(), "{version}");
    }
}
