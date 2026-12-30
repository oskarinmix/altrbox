# Development

## Prerequisites

- A current stable Rust toolchain, with `rustfmt` and `clippy`.
- Node.js 22.22.2 or newer, or 24.15 or newer.
- Python 3, used by `scripts/check.sh`.
- The system dependencies of Tauri 2:

| System | Needed |
|---|---|
| macOS | Xcode Command Line Tools |
| Windows | Microsoft C++ Build Tools and the WebView2 runtime; Git Bash to run the check script |
| Debian or Ubuntu | `libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf` |

See [Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/). Only macOS has been used so far.

## Commands

From the repository root:

```bash
npm ci
npm ci --prefix ui
npm run tauri -- dev      # run the app
scripts/check.sh          # all checks
```

One crate:

```bash
cargo fmt --check
cargo clippy -p altrbox-engine --all-targets --all-features -- -D warnings
cargo test -p altrbox-engine --all-features
```

The interface, inside `ui/`:

```bash
npm run check
npm test
npm run build
```

## scripts/check.sh

Runs, in parallel: the format check, the search for `EXPUNGE` and `\Deleted` (`scripts/forbid-expunge.py`), Clippy and tests of the crates, and the interface's install, type check, tests and build. If all pass, it then checks `src-tauri`, which needs `ui/dist`. CI runs the same script, and is configured for Linux, macOS and Windows.

## Sample data

`npm run dev` inside `ui/` opens the interface in a browser at port 1420. Outside Tauri it uses the made-up mail in `ui/src/lib/demoBackend.ts`: no Rust, no account, nothing real.

## Test rules

- No real accounts, no real keychain, no password prompts. Mail tests use the simulated Gmail server in `crates/mail/tests/support/imap.rs`.
- The one test that touches the system keychain is marked `#[ignore]`.
- Subjects, full addresses and passwords never go to logs.
- Trying Altrbox against a real Gmail account is manual, and you type your password into the app yourself.

## Installers

```bash
CI=true npm run tauri -- build
```

Output goes to `target/release/bundle/`. `CI=true` stops Tauri from driving Finder to decorate the `.dmg` window.

Nothing is signed by a certificate:

- **macOS**: ad-hoc signed, not notarised. Gatekeeper blocks it at first; open it once and allow it in System Settings, Privacy and Security. Do not turn Gatekeeper off.
- **Windows**: unsigned; SmartScreen warns of an unknown publisher.
- **Linux**: the `.deb` and AppImage are unsigned. The AppImage must be made executable.

## The installers workflow

`.github/workflows/installers.yml` ("installers") builds the installers, starts the app for 15 seconds on each system and uploads these artifacts to the workflow run:

| Artifact | Contents |
|---|---|
| `macos-dmg` | Universal `.dmg` |
| `windows-msi-exe` | `.msi` and NSIS `.exe` |
| `linux-deb-appimage` | `.deb` and AppImage |

It runs when you start it from the Actions tab, push a `release/` branch (a rehearsal) or push a `v*` tag. Only a tag publishes a GitHub release.

To publish a version:

1. Set `version` in `Cargo.toml` and add its section to `CHANGELOG.md`.
2. Push a `release/<version>` branch and wait for the workflow to pass.
3. Merge it into `main`, then tag it: `git tag v<version>` and `git push origin v<version>`.

The release notes are `.github/release-install.md` followed by the version's section of the changelog.
