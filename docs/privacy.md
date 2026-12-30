# Privacy

Altrbox has no server, no account system, no telemetry and no update check. Your mail goes between your computer and Gmail.

## What connects where

| Destination | When | What is sent |
|---|---|---|
| `imap.gmail.com:993` (TLS) | While the app is open, and for your actions | Your address, app password and IMAP commands |
| A sender's server | Only when you confirm a one-click unsubscribe | An HTTPS `POST` with `List-Unsubscribe=One-Click` to the address given in the email. That address usually identifies you to the sender |
| An image server | Only when you select **Load images** in an email | An HTTPS `GET`. The server sees your IP address and can tell that you opened the email |

Those requests use the user agent `Altrbox`, send no cookies and no referrer, and go directly, not through a proxy. Your system's DNS resolver sees the host names.

Links you click, and the pages offered for unsubscribing, open in **your** browser or mail program, under their rules.

## What is stored

| What | Where |
|---|---|
| App passwords | System keychain, service `app.altrbox.desktop`, one entry per address |
| Headers: sender, subject, date, size, read, starred, category, unsubscribe headers | Local database |
| Content of emails you opened (sanitised HTML, attachment names) | Local database, up to 500 MB |
| Accounts, operations, unsubscribe records, rules, pinned and protected senders, ids of trashed mail | Local database |
| Language choice | The web view's local storage |

Downloaded remote images and attachment files are not saved. Passwords are never written to the database. Altrbox writes no log files.

**The database is not encrypted.** On macOS and Linux the file is created readable by your user only. Anyone who can read your files can read it. Use your system's disk encryption.

Without a usable keychain, passwords stay in memory until you close the app.

## Where the database is

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/app.altrbox.desktop/` |
| Windows | `%APPDATA%\app.altrbox.desktop\` |
| Linux | `~/.local/share/app.altrbox.desktop/` (or under `$XDG_DATA_HOME`) |

The file is `altrbox.db`, with `altrbox.db-wal` and `altrbox.db-shm` beside it while in use. The system web view may create further folders of its own under the same identifier.

The keychain is Keychain Services on macOS, Credential Manager on Windows and Secret Service on Linux.

## Erase everything

1. In **Settings**, remove each account. This deletes its password from the keychain and its saved mail.
2. Close Altrbox and delete the folder above. This removes rules, pinned and protected senders, and any traces left in the database file.
3. If you used Grust, delete the `app.grust.desktop` folder next to it and any `app.grust.desktop` keychain entry.
4. Revoke the app password at <https://myaccount.google.com/apppasswords>.

None of this changes your mail in Gmail.
