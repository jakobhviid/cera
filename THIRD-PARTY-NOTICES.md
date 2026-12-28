# Third-party notices

Code adapted from other projects under the MIT license keeps its notice here, once (AGENTS.md, "Hard rules"). Cera
itself is AGPL-3.0-only ([LICENSE](LICENSE)), which may include MIT code.

## Vox Nubis

Go To's engine (`shared/quickpick`, copied whole; `shared/quickpick/NOTICE.md` names the revision), the desktop's
clock format (`linux/cera/src/clock.rs`), the versioning and release scripts (`ci/version.sh`, `ci/release.sh`,
`ci/cask.py`) and the `release` skill, the restart as the new version after an update
(`shared/cera-core/src/update_restart.rs`, `linux/cera/src/restart.rs`, the cask's postflight step), the release
tarball's scripts (`linux/packaging/cera-tarball.sh`, `cera-launcher.sh`, `third-party-licenses.py`), and the website's
build and page script (`site/build.py`, its copy button and appearance switch) are adapted from [Vox Nubis](https://github.com/jakobhviid/vox-nubis),
by the same author, which adapted some of them from [Verso](https://github.com/jakobhviid/verso), by the same author,
both under the MIT license:

```text
MIT License

Copyright (c) 2026 Jakob Hviid

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Proton's SDK

Proton's Rust SDK, vendored and patched in `third_party/proton-sdk/` (`third_party/README.md`), is Proton AG's, under
the license in `third_party/proton-sdk/license/LICENSE`, with the notices in its files kept.

## OpenSSL

Linux's window has OpenSSL built in, for the SDK's SQLCipher (ARCHITECTURE.md, "Linux"): `openssl-sys` builds it from
the source the `openssl-src` crate ships (OpenSSL 4.1.0, as `Cargo.lock` has it) and links its `libcrypto` statically,
unchanged. OpenSSL is the OpenSSL Project's, under the Apache License 2.0
(<https://www.openssl.org/source/license.html>), which the AGPL-3.0 may include; the tarball carries its license text
in `share/doc/cera/THIRD-PARTY-LICENSES.md`, from that source's `LICENSE.txt`. The Mac's SQLCipher uses Apple's
CommonCrypto and has no OpenSSL.
