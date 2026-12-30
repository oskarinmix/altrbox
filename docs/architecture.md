# Architecture

Altrbox is a Tauri 2 app. All logic is in Rust; the Svelte 5 interface draws data and sends commands.

## Crates

| Path | Crate | Does | Does not |
|---|---|---|---|
| `crates/core` | `altrbox-core` | Types, interfaces, sender and rule logic, fakes, the `Store` contract | Input or output |
| `crates/store` | `altrbox-store` | SQLite schema, migrations, queries | Network |
| `crates/mail` | `altrbox-mail` | IMAP with Gmail extensions, header parsing | Save data |
| `crates/content` | `altrbox-content` | Parse messages and sanitise HTML | Network |
| `crates/unsub` | `altrbox-unsub` | Choose the unsubscribe method; the only web requests | Decide which sender |
| `crates/secrets` | `altrbox-secrets` | System keychain | Log secrets |
| `crates/engine` | `altrbox-engine` | Sync, operation queue, rules, events | Speak IMAP or SQL itself |
| `src-tauri` | `altrbox` | Wire the implementations together and expose commands | Logic of its own |
| `ui` | | Interface | Network access |

```mermaid
flowchart LR
    UI["ui (Svelte)"] <-->|commands and events| T["src-tauri"]
    T --> E["engine"]
    E -->|Store| S["store"]
    E -->|MailConnector| M["mail"]
    E -->|ContentRenderer| C["content"]
    E -->|WebActions| U["unsub"]
    E -->|SecretStore| K["secrets"]
    S --> DB[("SQLite")]
    M -->|IMAP over TLS| G["imap.gmail.com:993"]
    U -->|HTTPS| W["sender servers"]
    K --> KC["system keychain"]
```

## Ports and fakes

`crates/core/src/ports.rs` defines `MailConnector`, `MailSession`, `SecretStore`, `ContentRenderer`, `WebActions`, `Clock` and `Store`. Every module depends only on `core`. `engine` sees only these interfaces; `src-tauri/src/main.rs` chooses the implementations.

`fakes.rs` provides in-memory versions, so the engine can be tested without network, disk or keychain. `store_contract.rs` states the exact behaviour of `Store`, and both the fake and SQLite run it.

The interface has the same idea: `ui/src/lib/api.ts` mirrors the Rust types and commands, with `tauriBackend.ts` for the app and `mockBackend.ts` for sample data and tests. They change together with `core`.

## Data flow

### Sync

One sync per account runs at a time, started at launch, every 5 minutes, after adding or reconnecting an account and on **Refresh**.

1. Connect, open the All Mail folder (found by its `\All` attribute) and compare `UIDVALIDITY`. If it changed, drop the account's saved mail, cancel its pending items and start again.
2. List the UIDs. Ask Gmail for categories with `X-GM-RAW "category:…"`.
3. First scan: fetch headers in batches of 500, newest first, with `BODY.PEEK`, so nothing is marked as read. Each batch and the progress are saved in one transaction, so a scan resumes where it stopped.
4. Fetch new mail, then refresh read, starred and inbox state (recent mail every time, the rest hourly).
5. Remove what is no longer there, save the progress and run the rules.

Network and rate-limit errors are retried with pauses from 2 seconds up to 5 minutes.

### Trash queue

1. `preview_trash` selects the messages and freezes their ids under a preview id that expires after 10 minutes.
2. `confirm_trash` accepts only that id, checks that the messages are still eligible and creates an operation in state `waiting`.
3. After 10 seconds it becomes `running`. Undo is possible only while `waiting` or `paused`.
4. Messages move with `UID MOVE` in chunks of 200. Before each chunk the engine checks which still exist and skips those now protected or starred. Each confirmed chunk is recorded.
5. It ends `done`, `partial` or `failed`. An operation interrupted while waiting comes back `paused`; one interrupted while running resumes.

Nothing uses `EXPUNGE` or the `\Deleted` flag. A server without `MOVE` makes the operation fail. `scripts/forbid-expunge.py` checks the production code.

### Rules

Messages that appear after the first scan are saved as "not yet examined", except those Altrbox had trashed (so rescued mail is left alone). At the end of a sync the engine applies organising rules, then puts every trash match into a single operation and marks the messages examined. A label Gmail rejects skips that rule; other failures leave the queue for the next sync. Explicitly applying a rule (`apply_rule`) looks at all visible mail.

## Locks

The engine takes its locks in this order, skipping those it does not need:

1. `accounts` (adding and removing accounts)
2. the account's `sync` lock (one sync at a time)
3. the account's `session` lock (the account's data; sync releases it between batches)
4. `queue` (deadlines of waiting operations)
5. `policy` (so protection cannot change between the check and the move)
6. `previews`

The store has its own internal mutex, always innermost. Blocking store and keychain calls run on Tokio's blocking pool.

## Database

SQLite in WAL mode, schema version 4 (`PRAGMA user_version`). A database from a newer version is refused.

| Table | Contents |
|---|---|
| `accounts` | Address, server, status, folder names |
| `sync_state` | `UIDVALIDITY`, highest and lowest UID, last sync |
| `messages` | Headers, sender, subject, date, size, state, category, unsubscribe headers |
| `bodies` | Sanitised HTML of opened emails; at most 500 MB, least recently used removed first |
| `operations`, `operation_items` | Trash operations and each message's result |
| `unsubscribes` | Accepted one-click requests |
| `protected_senders`, `pinned_senders` | Shared by all accounts |
| `rules` | Rule definitions as JSON and how many emails each handled |
| `trashed_gmail_ids` | What Altrbox trashed, so rules do not take it again |

## Showing email HTML

Email is untrusted. It passes several layers.

1. **Rust** (`crates/content`) rewrites the HTML: drops scripts, forms, frames, SVG and similar, limits nesting, keeps a short list of CSS properties with nothing that loads a resource, turns remote image addresses into `data-remote-src`, then runs `ammonia`.
2. **Interface** (`mailDocument.ts`) removes `href` and keeps allowed destinations (`http`, `https`, `mailto`) in `data-href`, so nothing can navigate.
3. **Frame**: the result is shown in an `iframe` with `sandbox="allow-scripts"` and no `allow-same-origin`, so it has an origin of its own and cannot reach the app. Its Content-Security-Policy allows only inline styles, `data:` images and one script identified by hash, which reports link clicks to the app.
4. **App**: the window's CSP allows no remote content, and `open_external` accepts only `http`, `https` and `mailto`.

## Web requests

Unsubscribe requests and remote images are the only web requests, both in `crates/unsub`. The protections against reaching your local network (SSRF):

- HTTPS on port 443 only, no credentials in the URL.
- The host is resolved first; if any address is private, loopback, link-local or otherwise reserved, the request is refused. The connection is pinned to the checked addresses.
- No proxy, cookies, referrer or automatic redirects. Unsubscribe follows none; images follow at most three, each checked again.
- 15 second limit; images at most 5 MB, `image/*` only, no SVG.

## The interface's permissions

The Tauri capability grants only event listening, besides the app's own commands.
