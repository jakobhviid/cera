//! The client identity Meet's core sends: Cera's own, as the SDK's (ARCHITECTURE.md, "Signing in"), never a Meet
//! app's (Proton's own tool joins as `macos-meet`).

/// What the core puts in `x-pm-appversion` and its `User-Agent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub app_version: String,
    pub user_agent: String,
}

impl Identity {
    /// Cera's: `linux-mail-cera@<version>` (`macos-mail-cera` on the Mac), the build's version.
    pub fn cera() -> Self {
        let version = cera_core::product::VERSION;
        Self {
            app_version: format!("{}@{version}", cera_core::identity::client_id()),
            user_agent: format!("Cera/{version} ({})", cera_core::identity::PLATFORM),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_is_ceras_own() {
        let identity = Identity::cera();
        assert!(identity.app_version.starts_with(&format!("{}@", cera_core::identity::client_id())));
        assert!(!identity.app_version.contains("meet"), "never a Meet app's");
        assert!(identity.user_agent.starts_with("Cera/"));
    }
}
