//! The product's version, the same on every platform (AGENTS.md, "Versioning"): a version and a build number,
//! nothing else, no channel, as the same files go to beta and to stable.

/// This build's version: the release it is a candidate for (`CERA_VERSION`, from `ci/version.sh`, which
/// `ci/release.sh build` sets), else Cargo's, 0.0.0 for a build of one's own.
pub const VERSION: &str = match option_env!("CERA_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

/// This build's number (`CERA_BUILD`): the build's UTC time to the minute (202612261800); none for a build of one's
/// own.
pub const BUILD: Option<&str> = match option_env!("CERA_BUILD") {
    Some(build) if !build.is_empty() => Some(build),
    _ => None,
};

/// The version and the build number as About and `--version` show them: `0.1.0 (build 202612261800)`.
pub fn version_line() -> String {
    with_build(VERSION, BUILD)
}

fn with_build(version: &str, build: Option<&str>) -> String {
    match build {
        Some(build) => format!("{version} (build {build})"),
        None => version.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_says_its_number_and_one_of_ones_own_does_not() {
        assert_eq!(with_build("0.1.0", Some("202612261800")), "0.1.0 (build 202612261800)");
        assert_eq!(with_build("0.0.0", None), "0.0.0");
    }
}
