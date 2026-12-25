# third_party

## proton-sdk

Proton's Rust Mail SDK, the core Cera is built on (ARCHITECTURE.md, "Proton's SDK").

- **From:** [ProtonMail/clients](https://github.com/ProtonMail/clients), Proton's public mirror, revision `2ecb794`
  (2026-06-24).
- **License:** AGPL-3.0-only (`proton-sdk/project/mail/rust/LICENSE`), as Cera.
- **What was taken:** the paths the public crates need, and nothing else: `Cargo.toml`, `Cargo.lock`, `.cargo/`,
  `README.md`, `license/`, `tools/`, `project/contact/`, `project/core/`, `project/mail/rust/`. Taken with
  `git archive 2ecb794 <those paths>` from a clone of the mirror, unchanged before the patches.

### Cera's patches

Each is a file in `patches/`, applied in order from inside `proton-sdk/` with `git apply`. The tree here has them
applied. `proton-sdk/Cargo.lock` is the original as
Cargo prunes it after 0001 (no version moved), used only when the SDK is built on its own.

| Patch | What and why |
|---|---|
| `0001-trim-workspace-to-public-crates.patch` | Removes the workspace members and dependencies whose folders the mirror leaves out (Calendar's, accounts' and payments' internal crates). No public crate depends on them |
| `0002-no-internal-crates-io-proxy.patch` | Stops sending crates.io through Proton's internal proxy (`nexus.protontech.ch`) |
| `0003-fork-payload-with-associated-data.patch` | Decrypts fork payloads of every version Proton's sign-in page makes: 2 and 3 bind the associated data `"fork"`, which the SDK did not pass ("Signing in"). Its tests decrypt payloads made by Proton's own AES-GCM code (`tools/fork-vectors/`). A payload too short for a 16-byte IV is an error rather than a panic |
| `0004-changeable-event-loop-interval.patch` | Lets the event loop's interval change while it runs (`EventPollConfigService::set_automatic_interval`): the service holds it in a watch channel and each account's loop restarts its timer on a change, polling next one new interval from then. Cera polls less often with no window open (ARCHITECTURE.md, "Notifications and running in the background") |
| `0005-keep-every-exdate.patch` | Keeps every EXDATE line of an event (`VEvent::exdates`, a list): the parser kept the last and reported the rest as duplicates, though RFC 5545 allows several and Proton's web calendar writes one per excluded occurrence. The iCal crate's acceptance snapshots change only in that field's name and shape |

### Updating

1. Take the same paths from a newer mirror revision into a clean `proton-sdk/`.
2. Apply the patches in order; refresh any that no longer apply, and say why in the commit.
3. Copy the new `proton-sdk/Cargo.lock` over Cera's root `Cargo.lock`, then build, so Cera resolves as Proton does.
4. Run the gate and the contract checks. Inside `proton-sdk/`, run the tests of the crates the patches touch
   (`cargo test -p <crate>`, with `CARGO_TARGET_DIR` set to `target/sdk` in Cera's root). Clippy there fails on
   Proton's own code with a newer toolchain than Proton's, so check the patched files with
   `cargo clippy -p <crate> --all-targets -- --cap-lints warn` and read only what concerns them. The SDK's database migrations cannot be undone, so an update ships in a beta
   first (ARCHITECTURE.md, "Risks taken knowingly").

Cera's root `Cargo.toml` and `.cargo/config.toml` carry what the SDK's own root would give it from inside its
workspace: the `proton` registry and the `mail-muon` patch.
