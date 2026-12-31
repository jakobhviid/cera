#!/usr/bin/env python3
"""Fails when Cargo.lock holds one crate at one version from two sources (crates.io and a git fork, say).

A build takes both, but `cargo vendor`, which the Flatpak's sources are made with (linux/flatpak/source-archive.sh),
refuses them, so the release failed at its last step while every gate had passed (email_address, 2026-12-31). The
cure is a `[patch]` in the workspace's Cargo.toml sending every reference to one source. The gate runs this.
"""
import collections
import pathlib
import sys
import tomllib

lock = tomllib.loads((pathlib.Path(__file__).resolve().parent.parent / "Cargo.lock").read_text())
sources = collections.defaultdict(set)
# A crate of the workspace's own (a path, no source) is not vendored, so it may share a version with a downloaded one.
for package in lock.get("package", []):
    if "source" in package:
        sources[(package["name"], package["version"])].add(package["source"])
twice = {key: found for key, found in sources.items() if len(found) > 1}
for (name, version), found in sorted(twice.items()):
    print(f"{name} {version} comes from {len(found)} sources, which `cargo vendor` refuses: {', '.join(sorted(found))}")
sys.exit(1 if twice else 0)
