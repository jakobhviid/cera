//! The first frame each way. **Its shape is fixed for good:** it is the one message two different builds read, so a
//! build can always tell another that they differ. Everything after it may change from one build to the next
//! ([`crate::messages`]), since the same build is at both ends or nothing is said.

use serde::{Deserialize, Serialize};

/// Which app is at the other end, for its words and for what is routed to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum App {
    Mail,
    Calendar,
    Contacts,
    /// A tool with no window (`cera-dev`): served views and commands, routed nothing.
    Tool,
}

/// A build: its version and build number, as About says them (AGENTS.md, "Versioning"). A build of one's own has
/// 0.0.0 and no number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    pub version: String,
    pub build: Option<String>,
}

impl Build {
    /// This build, as `cera_core::product` reads it: `CERA_VERSION` and `CERA_BUILD` at compile time, else Cargo's.
    pub fn this() -> Self {
        let version = match option_env!("CERA_VERSION") {
            Some(version) if !version.is_empty() => version,
            _ => env!("CARGO_PKG_VERSION"),
        };
        let build = option_env!("CERA_BUILD").filter(|build| !build.is_empty());
        Self { version: version.to_owned(), build: build.map(str::to_owned) }
    }
}

/// The app's hello.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// [`crate::PROTOCOL`] as the app was built with it.
    pub protocol: u32,
    pub app: App,
    #[serde(flatten)]
    pub build: Build,
    /// The bundle tree the app runs from (`/Applications/Cera Mail.app`); none where there is none (Linux, a tool).
    pub tree: Option<String>,
}

impl Hello {
    /// The hello of `app` of this build, running from `tree`.
    pub fn this(app: App, tree: Option<String>) -> Self {
        Self { protocol: crate::PROTOCOL, app, build: Build::this(), tree }
    }
}

/// The core's answer to a hello.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum Answer {
    /// The same build: what follows is [`crate::messages`].
    Welcome {
        protocol: u32,
        #[serde(flatten)]
        build: Build,
    },
    /// Not the same build, or not the same tree; the connection closes after it.
    Refused {
        why: Refusal,
        /// What the app says, the core's words.
        words: String,
        protocol: u32,
        #[serde(flatten)]
        build: Build,
        tree: Option<String>,
    },
}

/// Why a hello was refused, for what the app does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// The core is another build of the same tree: Cera was updated, and the app restarts once as the bundle on disk
    /// now is.
    OtherBuild,
    /// The core runs from another bundle tree (a second copy of Cera Mail): it is named, and nothing restarts.
    OtherTree,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_reads_as_its_fixed_shape() {
        let hello = Hello {
            protocol: 1,
            app: App::Mail,
            build: Build { version: "0.1.0".into(), build: Some("202612261800".into()) },
            tree: Some("/Applications/Cera Mail.app".into()),
        };
        let json = serde_json::to_value(&hello).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({
                "protocol": 1, "app": "mail", "version": "0.1.0", "build": "202612261800",
                "tree": "/Applications/Cera Mail.app"
            })
        );
        let welcome = Answer::Welcome { protocol: 1, build: hello.build.clone() };
        assert_eq!(
            serde_json::to_value(&welcome).expect("JSON"),
            serde_json::json!({ "answer": "welcome", "protocol": 1, "version": "0.1.0", "build": "202612261800" })
        );
    }

    #[test]
    fn a_hello_with_more_than_it_knows_still_reads() {
        // A later build may say more at hello; this one reads what it knows, so it can still refuse it in words.
        let later = serde_json::json!({ "protocol": 9, "app": "calendar", "version": "2.0.0", "build": null, "tree": null, "more": true });
        let hello: Hello = serde_json::from_value(later).expect("read");
        assert_eq!((hello.protocol, hello.app), (9, App::Calendar));
    }
}
