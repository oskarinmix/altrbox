<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo-light.svg" alt="Altrbox" width="360">
  </picture>
</p>

<p align="center"><strong>Not your ordinary inbox.</strong></p>

Altrbox is a desktop app for cleaning up Gmail by sender. It groups your mail so you can see who fills your mailbox, then trash, archive, label, block or unsubscribe in bulk. It talks to Gmail directly from your computer: there is no Altrbox server and no Altrbox account. It never deletes mail permanently.

![Altrbox in dark mode: senders on the left, their emails on the right](docs/images/app-dark.png)

## Features

**See what fills your mailbox**

- One list of senders across your Gmail accounts, grouped by address or by domain.
- Sort by count, size, date or name. Search senders by name or address.
- Tabs for Today, 1 day, 3 days and 1 week, and Gmail's categories, each with a counter.
- "Rarely opened": senders with 5 or more emails, 9 in 10 never opened.

**Clean up in bulk**

- Move to trash everything, all but the most recent, or anything older than a date.
- A preview shows the exact count first. You have 10 seconds to undo.
- Starred, protected, and receipt, order or code emails are held back by default.
- Narrow a list by words in the subject or sender (Contains / Does not contain).

**Organise**

- Archive (with undo), add Gmail labels, mark as opened or not opened.
- Pin senders to the top. Protect senders from bulk trashing.

**Stop it coming back**

- Unsubscribe, with one click when the sender supports it.
- Block a sender: new mail from them goes to trash.
- Rules that label, archive, mark or trash new mail, while Altrbox is open.

**Read safely**

- Email HTML is sanitised and shown in an isolated frame. Remote images stay blocked until you ask.

The interface is in English and Spanish.

## Quick start

Download the installer for your system from [Releases](https://github.com/oskarinmix/altrbox/releases/latest). The installers are not signed by Apple or Microsoft, so your system warns you the first time: the release notes say what to do.

### Build from source

You need a current stable Rust toolchain, Node.js (22.22.2 or newer, or 24.15 or newer) and the [Tauri 2 system dependencies](https://v2.tauri.app/start/prerequisites/) for your system.

```bash
git clone https://github.com/oskarinmix/altrbox
cd altrbox
npm ci
npm ci --prefix ui
npm run tauri -- dev
```

To build an installer:

```bash
CI=true npm run tauri -- build
```

The result is under `target/release/bundle/`. `CI=true` stops Tauri from driving Finder to decorate the macOS `.dmg` window. Installers are ad-hoc signed on macOS (not notarised) and unsigned elsewhere, so your system will warn you. See [development](docs/development.md#installers).

To look around without an account, run `npm run dev` inside `ui/`: the interface opens in a browser with sample data.

## First use

Altrbox signs in with a Google **app password**, not your normal password.

1. Turn on [2-Step Verification](https://myaccount.google.com/security) for your Google account.
2. Open [App passwords](https://myaccount.google.com/apppasswords), create one and copy it.
3. In Altrbox, type your Gmail address, paste the password and select **Connect**. The spaces Google shows do not matter.

Some work and school accounts do not allow app passwords. Those cannot be connected. More in [Google's help](https://support.google.com/accounts/answer/185833).

The first scan lists newest mail first, so you can start while it runs.

## Clean your inbox in five minutes

1. Sort by **Count** and set **Group by** to **Domain**. The biggest sources are now at the top.
2. Pin or protect what matters, such as your bank.
3. Turn on **Rarely opened**. These are the easy wins.
4. Tick a few senders, then select **Move to trash**. Read the preview and confirm. Use **Undo** if you change your mind.
5. For newsletters you no longer want, select **Unsubscribe**.
6. For senders that will not stop, select **Block**.
7. For mail you want to keep out of the way, select **Rule**, choose a label and tick **Archive**.

![The rule dialog, with a preview of the emails that match](docs/images/rule.png)

![Altrbox in light mode](docs/images/app-light.png)

The full guide is in [docs/usage.md](docs/usage.md).

## Privacy

- Altrbox connects to `imap.gmail.com`, to the unsubscribe addresses you confirm, and to the servers of remote images you choose to load. Links you click open in your browser.
- No telemetry and no Altrbox servers.
- App passwords go in the system keychain. Without a keychain they stay in memory only, and you type them again on the next start.
- **The local database is not encrypted.** It holds message headers and the content of emails you have opened. Anyone who can read your files can read it, so use disk encryption.

Details, file locations and how to erase everything are in [docs/privacy.md](docs/privacy.md).

## Status

Altrbox is an early version (0.1.1).

- Gmail only, over IMAP with an app password.
- Tested with automated tests on macOS and against a simulated Gmail server.
- The rules and archive features have **not** been tried on a real mailbox.
- Windows and Linux versions are built and started automatically, but **no person has used them yet**.

It never deletes permanently: mail goes to Gmail's trash, which keeps it for 30 days.

## Roadmap

Not available yet:

- Writing, replying, forwarding and sending mail, including unsubscribe by email.
- Downloading attachments.
- Removing labels.
- Outlook and other providers.
- AI that suggests labels for senders.
- Calendar is out of scope.

## Documentation

| Document | What is in it |
|---|---|
| [Usage guide](docs/usage.md) | Every task, step by step, and troubleshooting |
| [Privacy](docs/privacy.md) | What connects where, what is stored, how to erase it |
| [Architecture](docs/architecture.md) | Crates, data flow, database, security measures |
| [Development](docs/development.md) | Setup, checks, installers |
| [Design](docs/design.md) | The design and the reasons behind it |
| [Changelog](CHANGELOG.md) | What changed |

## Contributing

Bug reports and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## Licence and name

The code is licensed under [Apache-2.0](LICENSE). The bundled Manrope font is under the [SIL Open Font License 1.1](ui/src/fonts/OFL.txt). Other libraries are listed in [THIRD_PARTY.md](THIRD_PARTY.md).

The Altrbox name and logo identify this project.
