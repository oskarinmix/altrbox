# Third-party software

Altrbox is distributed under Apache-2.0. This file lists the main libraries and their licences. No code has been copied from other mail clients; if any is reused, it keeps its notice and is added here.

Exact versions are in `Cargo.lock`, `package-lock.json` and `ui/package-lock.json`.

## Font

| Font | Licence |
|---|---|
| Manrope, Copyright 2018 The Manrope Project Authors | OFL-1.1. Licence text: [`brand/fonts/OFL.txt`](brand/fonts/OFL.txt) and [`ui/src/fonts/OFL.txt`](ui/src/fonts/OFL.txt) |

## Rust

| Library | Licence |
|---|---|
| ammonia | MIT OR Apache-2.0 |
| async-imap | MIT OR Apache-2.0 |
| async-trait | MIT OR Apache-2.0 |
| base64 | MIT OR Apache-2.0 |
| chrono | MIT OR Apache-2.0 |
| cssparser | MPL-2.0 |
| html5ever | MIT OR Apache-2.0 |
| keyring | MIT OR Apache-2.0 |
| log | MIT OR Apache-2.0 |
| mail-parser | Apache-2.0 OR MIT |
| psl | MIT OR Apache-2.0 |
| reqwest | MIT OR Apache-2.0 |
| rusqlite | MIT |
| rustls-platform-verifier | MIT OR Apache-2.0 |
| serde, serde_json | MIT OR Apache-2.0 |
| tauri, tauri-build, tauri-plugin-opener | Apache-2.0 OR MIT |
| tempfile (tests) | MIT OR Apache-2.0 |
| thiserror | MIT OR Apache-2.0 |
| tokio | MIT |
| tokio-rustls | MIT OR Apache-2.0 |
| tracing | MIT |
| url | MIT OR Apache-2.0 |
| uuid | Apache-2.0 OR MIT |

`keyring` uses native stores: Keychain Services on macOS, Credential Manager on Windows and Secret Service on Linux.

`cssparser` and some transitive dependencies (for example `selectors`, through Tauri) use MPL-2.0. That licence covers those files, not Altrbox's code.

## Interface and tools

| Library | Licence |
|---|---|
| @tauri-apps/api, @tauri-apps/cli | Apache-2.0 OR MIT |
| svelte, @sveltejs/vite-plugin-svelte | MIT |
| vite, vitest | MIT |
| typescript | Apache-2.0 |
| svelte-check | MIT |
| @testing-library/*, jsdom (tests) | MIT |
| lightningcss (through Vite) | MPL-2.0 |

See the lock files for the full list.
