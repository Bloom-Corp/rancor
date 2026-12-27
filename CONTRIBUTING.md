# Contributing to Rancor

Read [docs/DESIGN.md](docs/DESIGN.md) first. It maps out how the program fits together and the rules every change must respect.

## Building

You need [Rust](https://rustup.rs), Git and the Visual Studio C++ build tools. Before the first build, run `bash tools/ghostty.sh` once in Git Bash to build Ghostty's terminal engine from source (takes a few minutes).

```
cargo build -p rancor-shell --profile fast     builds in seconds, runs like the release
target\fast\rancor.exe --try                   beside your taskbar, no keys taken
```

Run with `--try` during development. If you test with the taskbar hidden and something goes wrong, `rancor --restore` brings it back.

## Before you submit a change

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

- **Keep logic in `core` with tests.** Any testable bug fix should include a test that failed before the fix.
- **Attach screenshots for UI changes.** Render the view with `rancor --render home out.png` in dark mode, light mode, and once with `pl`, since Polish labels tend to run longer.
- **Keep idle cost at zero.** Nothing should run when nothing is happening. If you touch timers or animations, check the CPU time while Rancor sits idle.
- **Expect abrupt termination near the taskbar.** Anything touching the taskbar has to survive `taskkill /F` at any point.
- **Contain `unsafe`.** Keep it in `platform`, `compose`, and the small set of window files in `shell`, right next to the call that requires it.
- **Translate UI text.** Pass interface strings through `tr("…")`. English text is the lookup key; Polish lives line by line in `crates/core/src/pl.txt`. Adding another language means adding one more file like it.
- **Justify new dependencies.** The dependency tree is kept small on purpose.

## Website

`site/` is plain HTML, CSS, and a single small script—no build step required. Pushing to `main` publishes it. Its panel graphics are rendered directly by Rancor:
`rancor --render layers folder centre:840 search home quick scale=2 accent=#ffb08a`.

## Releasing

1. Add a `## x.y.z` section at the top of [CHANGELOG.md](CHANGELOG.md). This becomes both the GitHub release body and the update notice shown to users. Stick to headings, lists, and plain sentences; the updater does not render anything else.
2. Update the version in `Cargo.toml` and run `cargo check` so `Cargo.lock` stays in sync. If dependencies changed, run `node tools/licences.js` as well.
3. Commit, create tag `vx.y.z`, and push both: `git push origin main vx.y.z`.
4. After the workflow creates the release, download `rancor.exe`, sign it, and upload the signature. Existing installations will not offer the update until the signature is present.

   ```
   cargo run -p rancor-platform --example sign -- <key file> x.y.z rancor.exe
   gh release upload vx.y.z rancor.exe.sig
   ```

Keep the private signing key with whoever cuts releases—never commit it to the repository or add it to CI workflows. Forks should generate their own key pair by running the sign example with `new <key file>` and passing the public key to builds via `RANCOR_KEY`.

The [release workflow](.github/workflows/release.yml) verifies that the tag, `Cargo.toml`, and `CHANGELOG.md` agree, runs the tests, builds, and publishes. It also bakes the repository name into the binary (`RANCOR_REPO`), so forks check their own releases for updates. Installed copies check for a new release within six hours, so test the build before tagging. To pull a bad release, delete it on GitHub and publish a higher version number; clients never downgrade.

## Reporting a bug

Include your Windows build (`winver`), monitor count and display scaling, and whether the issue reproduces under `--try`. If Rancor crashed, attach `%LOCALAPPDATA%\Rancor\crash.txt`.

## Licence

Contributions to `motion`, `shapes`, and `compose` are licensed under MIT or Apache-2.0, at the user's option. Everything else is GPL-3.0.
