//! `third_party/upstream.toml`: the sources Cera takes from, at which revision, and what each part of Cera uses.

use std::collections::BTreeMap;

use toml_edit::{Document, Item};

use crate::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub sources: BTreeMap<String, Source>,
    pub uses: Vec<Use>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub repository: String,
    /// A clone of `repository`, from Cera's root (or absolute).
    pub clone: String,
    /// The revision Cera's copy or ports are from.
    pub revision: String,
    /// For a source copied into Cera: where, its patches' folder, and the paths taken.
    pub vendored: Option<Vendored>,
    /// The word Cera's files cite this source by, if a check should hold them to it.
    pub cited_as: Option<String>,
    /// For a dependency of another source (Meet's git dependencies): `"<source>:<lock file>"`. What Proton ships is
    /// the revision that source's lock file pins, not the dependency's own newest, so that is where a report goes
    /// when no `--to` is given.
    pub pinned_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vendored {
    pub copy: String,
    pub patches: String,
    pub taken: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    /// The file or folder of Cera that uses the source.
    pub cera: String,
    pub source: String,
    /// "built on", "ported", "follows", "runs".
    pub how: String,
    /// The source's files and folders it uses.
    pub paths: Vec<String>,
}

impl Use {
    /// Whether `path`, one of the source's, is among this use's.
    pub fn covers(&self, path: &str) -> bool {
        self.paths.iter().any(|used| within(path, used))
    }
}

/// Whether `path` is `folder` or inside it.
pub fn within(path: &str, folder: &str) -> bool {
    path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, Error> {
        let document: Document<&str> = Document::parse(text).map_err(|error| Error::Manifest(error.to_string()))?;
        let root = document.as_table();
        let mut sources = BTreeMap::new();
        let source_table = root
            .get("sources")
            .and_then(Item::as_table_like)
            .ok_or_else(|| Error::Manifest("no [sources]".into()))?;
        for (key, item) in source_table.iter() {
            let table = item.as_table_like().ok_or_else(|| Error::Manifest(format!("sources.{key} is not a table")))?;
            let text = |field: &str| -> Result<String, Error> {
                table
                    .get(field)
                    .and_then(Item::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| Error::Manifest(format!("sources.{key} has no {field}")))
            };
            let vendored = match table.get("vendored") {
                None => None,
                Some(_) => Some(Vendored {
                    copy: text("vendored")?,
                    patches: text("patches")?,
                    taken: strings(table.get("taken"), &format!("sources.{key}.taken"))?,
                }),
            };
            sources.insert(
                key.to_owned(),
                Source {
                    name: text("name")?,
                    repository: text("repository")?,
                    clone: text("clone")?,
                    revision: text("revision")?,
                    vendored,
                    cited_as: table.get("cited_as").and_then(Item::as_str).map(str::to_owned),
                    pinned_by: table.get("pinned_by").and_then(Item::as_str).map(str::to_owned),
                },
            );
        }
        let mut uses = Vec::new();
        if let Some(item) = root.get("uses") {
            let array = item.as_array_of_tables().ok_or_else(|| Error::Manifest("uses is not [[uses]]".into()))?;
            for (index, table) in array.iter().enumerate() {
                let text = |field: &str| -> Result<String, Error> {
                    table
                        .get(field)
                        .and_then(Item::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| Error::Manifest(format!("uses #{} has no {field}", index + 1)))
                };
                let entry = Use {
                    cera: text("cera")?,
                    source: text("source")?,
                    how: text("how")?,
                    paths: strings(table.get("paths"), &format!("uses #{}.paths", index + 1))?,
                };
                if !sources.contains_key(&entry.source) {
                    return Err(Error::Manifest(format!("{} uses an unknown source {}", entry.cera, entry.source)));
                }
                uses.push(entry);
            }
        }
        for (key, source) in &sources {
            if let Some(pinned) = &source.pinned_by {
                let parent = pinned.split_once(':').map(|(parent, _)| parent);
                if !parent.is_some_and(|parent| parent != key && sources.contains_key(parent)) {
                    return Err(Error::Manifest(format!("sources.{key}.pinned_by {pinned:?} is not \"<other source>:<lock file>\"")));
                }
            }
        }
        Ok(Self { sources, uses })
    }

    pub fn source(&self, key: &str) -> Result<&Source, Error> {
        self.sources.get(key).ok_or_else(|| Error::Manifest(format!("no source {key}")))
    }

    pub fn uses_of<'a>(&'a self, source: &'a str) -> impl Iterator<Item = &'a Use> + 'a {
        self.uses.iter().filter(move |entry| entry.source == source)
    }
}

fn strings(item: Option<&Item>, what: &str) -> Result<Vec<String>, Error> {
    let array = item.and_then(Item::as_array).ok_or_else(|| Error::Manifest(format!("{what} is not a list")))?;
    array
        .iter()
        .map(|value| value.as_str().map(str::to_owned).ok_or_else(|| Error::Manifest(format!("{what} holds a non-string"))))
        .collect()
}

/// The crates a workspace manifest asks for itself (`[workspace.dependencies]`), from Cera's root `Cargo.toml`.
pub fn direct_dependencies(cargo_toml: &str) -> Vec<String> {
    let Ok(document) = Document::parse(cargo_toml) else { return Vec::new() };
    document
        .as_table()
        .get("workspace")
        .and_then(Item::as_table_like)
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(Item::as_table_like)
        .map(|dependencies| dependencies.iter().map(|(name, _)| name.to_owned()).collect())
        .unwrap_or_default()
}

/// The manifest's text with `source`'s revision set to `revision`, the rest untouched.
pub fn with_revision(text: &str, source: &str, revision: &str) -> Result<String, Error> {
    let manifest = Manifest::parse(text)?;
    let old = &manifest.source(source)?.revision;
    let line = format!("revision = \"{old}\"");
    if text.matches(&line).count() != 1 {
        return Err(Error::Manifest(format!("{line} is not found exactly once")));
    }
    if !revision.chars().all(|character| character.is_ascii_alphanumeric() || "._-/@".contains(character)) {
        return Err(Error::Manifest(format!("{revision:?} is not a revision")));
    }
    Ok(text.replacen(&line, &format!("revision = \"{revision}\""), 1))
}

/// The manifest's text with paths Proton moved rewritten to where they went (`old → new`), wherever the record
/// names them in quotes: a use's paths, or what a vendored source takes. Comments and layout stay as they are.
pub fn with_moves(text: &str, moves: &BTreeMap<String, String>) -> String {
    let mut text = text.to_owned();
    for (old, new) in moves {
        text = text.replace(&format!("\"{old}\""), &format!("\"{new}\""));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[sources.up]
name = "Upstream"
repository = "https://example.com/up"
clone = "../up"
revision = "aaa"
vendored = "third_party/up"
patches = "third_party/patches"
taken = ["src", "Cargo.lock"]

[sources.web]
name = "Web"
repository = "https://example.com/web"
clone = "../web"
revision = "bbb"

[[uses]]
cera = "shared/a"
source = "up"
how = "built on"
paths = ["src/a"]

[[uses]]
cera = "shared/b.rs"
source = "web"
how = "ported"
paths = ["lib/b.ts", "lib/c"]
"#;

    #[test]
    fn reads_sources_and_uses() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        let up = manifest.source("up").unwrap();
        assert_eq!(up.revision, "aaa");
        assert_eq!(
            up.vendored,
            Some(Vendored {
                copy: "third_party/up".into(),
                patches: "third_party/patches".into(),
                taken: vec!["src".into(), "Cargo.lock".into()]
            })
        );
        assert_eq!(manifest.source("web").unwrap().vendored, None);
        assert_eq!(manifest.uses_of("web").map(|entry| entry.cera.as_str()).collect::<Vec<_>>(), ["shared/b.rs"]);
        let ported = &manifest.uses[1];
        assert!(ported.covers("lib/b.ts"));
        assert!(ported.covers("lib/c/d.ts"));
        assert!(!ported.covers("lib/cd.ts"));
        assert!(!ported.covers("lib/b.ts.orig"));
    }

    #[test]
    fn refuses_what_is_incomplete() {
        assert!(Manifest::parse("").is_err());
        assert!(Manifest::parse(&SAMPLE.replace("revision = \"bbb\"\n", "")).is_err());
        assert!(Manifest::parse(&SAMPLE.replace("source = \"web\"", "source = \"elsewhere\"")).is_err());
        assert!(Manifest::parse(&SAMPLE.replace("paths = [\"src/a\"]", "paths = \"src/a\"")).is_err());
        let pinned = SAMPLE.replace("revision = \"bbb\"\n", "revision = \"bbb\"\npinned_by = \"up:Cargo.lock\"\n");
        assert_eq!(Manifest::parse(&pinned).unwrap().source("web").unwrap().pinned_by.as_deref(), Some("up:Cargo.lock"));
        assert!(Manifest::parse(&SAMPLE.replace("revision = \"bbb\"\n", "revision = \"bbb\"\npinned_by = \"nowhere:Cargo.lock\"\n")).is_err());
        assert!(Manifest::parse(&SAMPLE.replace("revision = \"bbb\"\n", "revision = \"bbb\"\npinned_by = \"web:Cargo.lock\"\n")).is_err());
    }

    #[test]
    fn sets_a_revision_and_nothing_else() {
        let changed = with_revision(SAMPLE, "web", "ccc").unwrap();
        assert_eq!(changed, SAMPLE.replace("revision = \"bbb\"", "revision = \"ccc\""));
        assert_eq!(Manifest::parse(&changed).unwrap().source("web").unwrap().revision, "ccc");
        assert!(with_revision(SAMPLE, "web", "c\"cc").is_err());
        assert!(with_revision(SAMPLE, "nowhere", "ccc").is_err());
    }

    #[test]
    fn lists_the_crates_cera_asks_for() {
        let cargo = include_str!("../../../Cargo.toml");
        let direct = direct_dependencies(cargo);
        assert!(direct.iter().any(|name| name == "kuchikiki"), "{direct:?}");
        assert!(direct.iter().any(|name| name == "jiff"));
    }

    #[test]
    fn reads_cera_own_manifest() {
        let text = include_str!("../../../third_party/upstream.toml");
        let manifest = Manifest::parse(text).unwrap();
        assert!(manifest.source("sdk").unwrap().vendored.is_some());
        assert!(manifest.uses_of("webclients").count() > 0);
        // Meet's dependencies are followed by the mobile app's lock; its core and its submodule have no pin.
        assert_eq!(manifest.source("meet-common").unwrap().pinned_by.as_deref(), Some("meet:rust/Cargo.lock"));
        assert_eq!(manifest.source("meet").unwrap().pinned_by, None);
        assert_eq!(manifest.source("meet-client").unwrap().pinned_by, None);
    }
}
