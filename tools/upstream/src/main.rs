//! `cera-upstream`: follows Proton's changes (third_party/README.md, "Following Proton's changes").

use std::path::Path;
use std::process::ExitCode;

use cera_upstream::manifest::{Manifest, direct_dependencies, with_moves, with_revision};
use cera_upstream::{Error, MANIFEST, check, find_root, report};

const USAGE: &str = "\
Usage:
  cera-upstream check [--clones]
      Holds third_party/upstream.toml to the tree; with --clones, also every used path at its recorded revision.
  cera-upstream report <source> [--to <revision>] [--all]
      What changed from the recorded revision to <revision> (the remote's newest if left out), by the part of
      Cera that uses it; for a vendored source, whether Cera's patches still apply and which crates moved.
  cera-upstream todo <source> [--to <revision>]
      The checklist an update to <revision> takes, item by item (the follow-proton skill works it).
  cera-upstream diff <source> <cera path> [--to <revision>] [--imports | --named]
      The upstream change under what <cera path> uses; with --imports, in the unrecorded helpers its files import;
      with --named, in the files defining what Cera's code names from a vendored crate.
  cera-upstream bump <source> <revision>
      Records <revision> as the one Cera now follows, and the new place of every recorded path Proton moved.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("cera-upstream: {error}");
            ExitCode::FAILURE
        }
    }
}

fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1)).map(String::as_str)
}

fn run(args: &[String]) -> Result<ExitCode, Error> {
    let current = std::env::current_dir()?;
    let root = find_root(&current)
        .or_else(|| find_root(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .ok_or_else(|| Error::Manifest("not inside Cera".into()))?;
    let text = std::fs::read_to_string(root.join(MANIFEST))?;
    let manifest = Manifest::parse(&text)?;
    let positional: Vec<&str> = {
        let mut positional = Vec::new();
        let mut skip = false;
        for arg in args {
            if skip {
                skip = false;
            } else if arg == "--to" {
                skip = true;
            } else if !arg.starts_with("--") {
                positional.push(arg.as_str());
            }
        }
        positional
    };
    match positional.as_slice() {
        ["check"] => {
            let mut problems = check::check(&root, &manifest);
            if args.iter().any(|arg| arg == "--clones") {
                problems.extend(check::check_clones(&root, &manifest));
            }
            for problem in &problems {
                println!("{problem}");
            }
            if problems.is_empty() {
                println!("The record is true.");
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
        ["report", source] => {
            let report = report::report(&root, &manifest, source, option(args, "--to"))?;
            print!("{}", report.to_markdown(args.iter().any(|arg| arg == "--all")));
            Ok(ExitCode::SUCCESS)
        }
        ["todo", source] => {
            let report = report::report(&root, &manifest, source, option(args, "--to"))?;
            let cargo = std::fs::read_to_string(root.join("Cargo.toml"))?;
            print!("{}", report.to_todo(&direct_dependencies(&cargo)));
            Ok(ExitCode::SUCCESS)
        }
        ["diff", source, cera] => {
            let part = if args.iter().any(|arg| arg == "--imports") {
                report::Part::Imports
            } else if args.iter().any(|arg| arg == "--named") {
                report::Part::Named
            } else {
                report::Part::Recorded
            };
            print!("{}", report::diff_for_use(&root, &manifest, source, cera, option(args, "--to"), part)?);
            Ok(ExitCode::SUCCESS)
        }
        ["bump", source, revision] => {
            let moves = report::moves(&root, &manifest, source, revision)?;
            std::fs::write(root.join(MANIFEST), with_moves(&with_revision(&text, source, revision)?, &moves))?;
            for (old, new) in &moves {
                println!("Moved in the record: {old} → {new}");
            }
            println!("{source} now follows {revision}. Commit it with the changes it brought.");
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            eprintln!("{USAGE}");
            Ok(ExitCode::from(2))
        }
    }
}
