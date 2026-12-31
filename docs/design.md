# Design

The original design was written and approved on 27 December 2026, under the project's first name, Grust. This is an English version, updated with stage 2 and the new name. Decisions marked **[proposal]** were made by the author of the document and can be changed; the rest came from discussion. The plan for splitting the work between agents is left out. For how the code works today, see [architecture](architecture.md).

## 1. What and why

Altrbox is a desktop app for cleaning and managing the mail of several accounts, on macOS, Windows and Linux.

The starting problem: Gmail cannot sort mail by sender. So it is hard to see who fills the mailbox, delete in bulk and cancel subscriptions. Altrbox puts the sender at the centre: first it shows who writes and how much, and you act from there.

Sending mail is secondary. The app is first for personal use, and may later be published as open source.

### Goals

- See every sender of one or more accounts, sorted by count, size, date or name.
- Move all mail from one or more senders to the trash in a few clicks.
- Cancel subscriptions from the same list.
- Later, filter and label with the help of an AI that each user chooses and pays for.
- Feel fast with tens of thousands of emails.

### Out of scope

- Calendar, contacts and tasks.
- A server of its own, Altrbox accounts or telemetry.
- A mobile app.

### What would make the project fail

- Deleting something the user did not see or confirm.
- Deleting something irreversibly.
- Sending mail data to a third party without explicit permission.
- Feeling slow or heavy like an Electron app.

## 2. Options considered

| Option | For | Against |
|---|---|---|
| **A. New app with Tauri and IMAP (chosen)** | Reads headers in batches, all logic in Rust, the base also serves Outlook | An app password with broad access; no permanent filters in Gmail |
| B. New app with the Gmail API | Narrower permissions and permanent filters | About 300 emails per minute; each user creates a Google project or the app must be verified |
| C. Fork of Velo | A complete client from the start | 3,000 lines of Rust against 42,000 of TypeScript, last year by default, no changes on its main branch since 11 March 2026 |

A was chosen. Separate parts of [Velo](https://github.com/avihaymenahem/velo) (Apache-2.0) can be reused, and the security ideas of [Hush](https://github.com/justlinuxnoob/hush) (MIT) followed.

## 3. Stages

Each stage ends with a usable app.

1. **Cleanup.** Gmail accounts, senders, bulk trash, unsubscribe and basic reading.
2. **Order.** Rules, sender blocking and AI labels.
3. **Full client.** Reply, send, attachments and Outlook.

## 4. Stage 1: what it does

### 4.1 Main screen

```
┌──────────────────────────────────────────────────────────────────────────┐
│ [All] [Today] [1 day] [3 days] [1 week]   62% ▓▓▓░    [⟳ Refresh]  [⚙]  │
├──────────────────────────────────────┬───────────────────────────────────┤
│ Group: (•) Sender ( ) Domain         │ Example Shop · 812 emails         │
│ Sort: [Count ▾]                      │ [Move to trash ▾]  [Unsubscribe]  │
│                                      │                                   │
│ ☑ Example Shop      812   95 MB unsub│ ☑ Winter sale             26 Dec  │
│ ☐ Social Network    640   41 MB unsub│ ☑ Today only: 2 for 1     24 Dec  │
│ ☐ My Bank           203   12 MB  ⚠   │ ☐ Your order 1234 ⚠       20 Dec  │
│ ☐ Ann Smith          58    9 MB      │ ☑ What is new             19 Dec  │
├──────────────────────────────────────┴───────────────────────────────────┤
│ 812 emails will be moved to trash in 8 s                          [Undo] │
└──────────────────────────────────────────────────────────────────────────┘
```

- The list shows name, address, count, unread, size, date of the last email and whether unsubscribing is possible.
- One or more senders can be selected, and single emails of another one. Both add up: every action takes the whole senders plus the single emails. A sender is selected whole or by its emails, never both; the last choice wins. "Move to trash" is on both sides.
- "All accounts" merges them. A sender present in several appears once, with the breakdown per account.
- **[proposal]** Grouping is by exact address. The domain view joins, for example, `news@shop.com` and `offers@shop.com`. Personal mail domains such as `gmail.com` are never joined.
- A domain with more than one address expands into subgroups. They are selected, protected and trashed separately. Selecting the domain equals selecting all; removing one leaves the rest.
- **[proposal]** All mail counts, archived too, with an "Inbox only" switch. Spam, trash, drafts and sent are not included.
- A sender, domain or address can be pinned: it comes first in any order. Pinning does not protect.
- Accounts are added, reconnected, removed and chosen in Settings. If only one of several is shown, the top bar says so.
- "Refresh" shows that it is working, the time it last finished and the reason if it fails.
- A group's email list can be filtered by words of the subject or sender: those containing all of them or, with "Does not contain", exactly the others. With a filter and no email selected, the right side's "Move to trash" sends only what was found; the store applies it. The text of emails is not searched, because it is not saved. "Select all" covers the whole list, including rows not loaded, and leaves out starred ones.
- What can be trashed can also be labelled, with an existing label or a new one created in Gmail. Labelling neither moves nor deletes: it also reaches starred and protected mail, and repeating it duplicates nothing. System names (`\Trash`, `[Gmail]/…`) are rejected because they would move mail. Altrbox neither stores nor shows each email's labels.
- Opened emails have a shaded background and dimmed text; unopened ones are bold with a dot. It is Gmail's read flag, so both agree. The same selection can be marked opened or not opened in Gmail. Marking the email being read as not opened returns to the list.
- Gmail's categories (Primary, Promotions, Social, Updates, Forums) limit both lists and every action, in periods and in all mail, with any grouping. Without a chosen sender, the right side lists everyone's mail. Gmail does not give them as labels: they are requested with `X-GM-RAW "category:…"` on each sync, and whatever is in none is Primary. What is not yet classified only shows in "All". If Gmail rejects the query, sync continues without categories.
- Period tabs show received mail still in the inbox, read or not: "Today" since local midnight; "1 day", "3 days" and "1 week", the last 24, 72 and 168 hours. The start moves forward by itself without dropping selections that are still inside. Their trash actions carry the date limit in the selection itself, which the store applies: they never reach older mail.
- The list appears and grows while the mailbox is analysed, newest first.

### 4.2 Adding an account

1. The user types a Gmail address.
2. Altrbox explains how to create an [app password](https://support.google.com/accounts/answer/185833) and opens Google's page. It needs 2-Step Verification.
3. The user pastes the password. Altrbox tests the connection before saving it.
4. Analysis starts.

Some business accounts do not allow app passwords, and Altrbox says so. Removing an account deletes its password from the keychain and its local data; nothing in Gmail changes.

### 4.3 Moving to trash

- Options: all, all but the last N, or those before a date.
- The confirmation shows senders, accounts and the exact number of emails.
- On confirmation the exact list is saved. Later arrivals are not included.
- **[proposal]** There are 10 seconds to undo. Until they pass, nothing is sent to Gmail.
- **[proposal]** Starred emails are excluded unless the user selects them.
- Mail goes to Gmail's trash, which keeps it for 30 days. Altrbox never deletes permanently.

### 4.4 Unsubscribing

| The email offers | What Altrbox does |
|---|---|
| One-click ([RFC 8058](https://www.rfc-editor.org/rfc/rfc8058)) and a DKIM signature Gmail reports valid | Sends the request |
| Only a link, or one-click without a valid signature | Shows the domain and opens the browser if the user accepts |
| Only an email address | Says so. Automatic sending comes in stage 3 |
| Nothing | Offers no unsubscribe |

- Before sending, Altrbox shows which senders and domains it will contact.
- It can be combined with trashing old mail.
- The result is recorded as "requested", not "done", because it depends on the sender.
- With several accounts, each is requested separately.

### 4.5 Protections

- Senders with subjects that look like receipts, invoices, orders or codes carry a warning. Those emails are kept unless a separate box is ticked. Detection covers Spanish and English.
- The user can **protect** a sender. While protected, no bulk trash action affects it.
- Nothing is preselected.

### 4.6 Basic reading

- Opening an email downloads it, shows it and marks it as read.
- Remote images are blocked, since they are often used for tracking. A button loads them for that email.
- Links open in the system browser.
- Attachments are listed by name and size. Downloading comes in stage 3.

## 5. Architecture

All logic is in Rust. The interface only draws data and sends commands. **[proposal]** It uses Svelte with TypeScript, for lightness.

```
ui/ (Svelte)  ──commands and events──  src-tauri/  ──  engine
                                                       ├── store    (SQLite)
                                                       ├── mail     (IMAP)
                                                       ├── content  (safe HTML)
                                                       ├── unsub    (unsubscribe)
                                                       └── secrets  (keychain)
                   all depend on  core  (types, interfaces and rules)
```

| Module | Responsibility | Does not |
|---|---|---|
| `core` | Types, interfaces, grouping, address normalisation, receipt detection | Input or output |
| `store` | SQLite schema, migrations and queries | Network |
| `mail` | IMAP connection, parsing, changes, moving to trash, marking read, downloading | Save data |
| `content` | Interpret mail and clean its HTML | Network |
| `unsub` | Read unsubscribe headers and send the safe request | Decide whom |
| `secrets` | Save, read and delete passwords in the keychain | Log secrets |
| `engine` | Coordinate sync, operation queue and events | Speak IMAP or SQL directly |
| `src-tauri` | Expose `engine` to the interface | Logic of its own |

Each module is used through an interface defined in `core`, with a fake for tests.

### 5.1 Local data

SQLite, in the app's data folder.

| Table | Contents |
|---|---|
| `accounts` | Address, server, status, detected All Mail and Trash folders |
| `sync_state` | `UIDVALIDITY`, highest and lowest UID analysed, last sync |
| `messages` | Account, UID, Gmail id, sender, domain, subject, date, size, read, starred, inbox, unsubscribe headers |
| `bodies` | Content of opened emails |
| `operations` | Actions pending, running, finished or failed |
| `operation_items` | Exact emails of each action and their result |
| `unsubscribes` | Account, sender and date of the request |
| `protected_senders` | Protected senders |

Later versions added pinned senders, categories, rules and the ids of trashed mail.

- Headers of all mail are saved, and the content only of opened emails.
- **[proposal]** `bodies` is limited to 500 MB; the least used are removed.
- The database is not encrypted; the system's disk encryption protects it.
- The password is never stored in SQLite, files or logs.

### 5.2 Sync with Gmail

1. Connect to `imap.gmail.com:993` with TLS.
2. Find folders by their `\All` and `\Trash` attributes, not by name, which changes with the language. If `\All` is missing, explain how to enable it in Gmail's IMAP settings.
3. Read in batches, newest first, without marking anything read. Per email: UID, `X-GM-MSGID`, `X-GM-LABELS`, flags, date, size and the headers `From`, `Subject`, `Date`, `List-Unsubscribe`, `List-Unsubscribe-Post`, `List-Id` and `Authentication-Results`.
4. Save each batch and its progress in one transaction, to resume after a shutdown.
5. **[proposal]** Check for changes on opening, every 5 minutes and on request. Disappeared mail and state changes are detected too.

Rules:

- **[proposal]** At most two connections per account: one for sync, one for actions and reading.
- If `UIDVALIDITY` changes, saved UIDs are no longer valid. Pending operations are cancelled, the user is told and the account is analysed again.
- `Authentication-Results` is believed only if Google added it.

### 5.3 Operation queue

Each action goes `waiting` (10 s), `running`, then `done`, `partial` or `failed`. Undo exists only while waiting or paused.

- Mail moves to the trash with `UID MOVE`, in batches, recording each confirmed batch.
- After an interruption, what is still in place is checked before retrying.
- `EXPUNGE` and the `\Deleted` flag are forbidden. Without `MOVE` the operation fails with a message.
- Waiting mail is hidden from the list and returns if undone or failed.
- If the app closes during the wait, the operation is paused and the user is asked on reopening.
- Protected and starred status is checked when the operation is created and again just before it runs.

### 5.4 Contract with the interface

Commands: accounts (`add_account`, `reconnect_account`, `list_accounts`, `remove_account`, `passwords_persist`), mail (`sync_now`, `list_senders`, `list_messages`, `count_messages`, `open_message`, `load_remote_images`), actions (`preview_trash`, `confirm_trash`, `undo_operation`, `resume_operation`, `list_operations`, `list_labels`, `add_label`, `set_seen`, `set_in_inbox`), rules (`list_rules`, `save_rule`, `delete_rule`, `preview_rule`, `apply_rule`), senders (`preview_unsubscribe`, `confirm_unsubscribe`, `set_sender_protected`, `set_sender_pinned`) and `open_external`.

Events: sync progress, sync status, senders changed, operation changed, account status changed.

`preview_trash` and `preview_unsubscribe` return an identifier for a frozen list, and the matching `confirm_*` accepts only that identifier, so exactly what was shown is run. Lists are paged. Errors carry a stable code.

## 6. Security and privacy

- Altrbox connects only to Gmail, to confirmed unsubscribe domains and to images the user asks for.
- The interface has no network access. Rust makes the connections, including remote images.
- HTML is cleaned in Rust and shown in an isolated frame without the email's scripts or forms.
- Unsubscribe requests use HTTPS only, without cookies, without following redirects and with a time limit. Local network addresses are rejected, and the checked IP is the one connected to.
- Subjects, names and links are always treated as untrusted text.
- Logs contain no subjects, full addresses or passwords.
- Without a keychain, the password is asked for on each start. It is never stored in plain text.

## 7. Errors

| Situation | Behaviour |
|---|---|
| Password rejected or revoked | The account asks to reconnect; local data stays visible |
| No connection | Saved data is shown and operations wait |
| Too many connections or Gmail limit | Growing pauses between retries |
| Interrupted analysis | Continues where it stopped |
| Partial operation | Says how many moved and allows retrying the rest |
| One account fails | The others keep working |
| Badly formed email | Counted anyway, under "Unknown sender" if needed |

## 8. Tests and acceptance criteria

Automated tests use a simulated IMAP server and never a real account. The interface is tested with a simulated backend. Testing with real Gmail is done by the user, who types the password into the app.

Stage 1 is ready when:

1. Two Gmail accounts can be added and their senders seen together or separately.
2. Counts match Gmail on a sample of five senders.
3. The mail sent to trash is exactly what was confirmed, and appears in Gmail's trash.
4. Undoing during the wait changes nothing in Gmail.
5. An interruption halfway through analysis or an operation loses, duplicates or moves nothing extra.
6. A one-click unsubscribe sends the right request, and redirects and local addresses are rejected.
7. With 50,000 emails the sender list answers in under 200 ms.
8. Searching production code for `EXPUNGE` and `\Deleted` finds nothing.
9. Installers are produced for macOS, Windows and Linux.

**Risk to measure:** analysing 20,000 emails is expected to take under 3 minutes, but that is an estimate. If it takes over 10 minutes on a real account, the strategy is revisited.

## 9. Later stages

### Stage 2: rules and AI

**Done: rules, blocking, archiving, suggestions and counters**

- **Rule.** Conditions: senders (addresses, or domains with their subdomains; any one is enough) and text that the subject or sender contains or does not contain. With both, both must hold. A rule with only "does not contain" and no senders is rejected: it would reach almost everything.
- **Action.** Either move to trash, or organise: label, archive and mark as opened, in any combination. It applies to all accounts.
- **Automatic trash.** Never takes starred or protected mail. By default it keeps what looks like a receipt, order or code; each rule can turn that off. A whole personal domain is not allowed. It goes through the same queue as manual deletion, with its undo window.
- **Blocking** a sender is creating a trash rule for it, and also sending what is already there if left ticked. Unblocking is deleting the rule.
- **When.** At the end of each sync, with Altrbox open, and only on mail that arrived since the previous one. What arrives while closed is examined on opening. An account's first analysis applies no rules. Each email is examined once: changing a rule does not affect what was already examined.
- **Existing mail.** When saving a rule you see how many it would affect, with examples, and choose whether to apply it to them.
- **Rescues.** Altrbox remembers the Gmail id of what it trashed. If the user takes it out, automatic rules do not touch it again (applying a rule by hand to existing mail can).
- **Failures.** An interruption repeats the rule on the next sync; labelling, archiving and marking can be repeated. If Gmail rejects the label, the rule is skipped and the mail syncs anyway.
- **Archiving** removes `\Inbox` with `X-GM-LABELS`; the mail stays in All Mail. It can be undone from the notice.
- **Suggestions.** A filter on the sender list: at least 5 emails and 9 in 10 unopened, excluding pinned and protected. No AI and nothing deleted.
- **Counters.** Every tab and category shows how many emails it would show, with the other filters as they are.

**Pending: AI**

- AI classifies **senders**, not each email, which greatly reduces cost. It receives name, address, count and some subjects, never the content.
- AI only labels and suggests. It cannot delete, archive or unsubscribe. A malicious email could at most cause a wrong label.
- It is enabled per account and first shows what will be sent and to whom.
- Providers considered: OpenAI-compatible services (including local models with Ollama), Claude with an API key and the [user's ChatGPT plan](https://developers.openai.com/siwc/token-sharing-open-source) for open source apps. [Anthropic does not permit](https://code.claude.com/docs/en/legal-and-compliance) offering Claude login in third-party apps.
- For permanent filters in Gmail, Google sign-in would be added as an option.

### Stage 3: full client

Reply, forward, compose, download attachments, unsubscribe by email and Outlook accounts, which need their own sign-in.

## 10. Publication

- **[proposal]** Apache-2.0 licence, the same as Velo, to simplify reuse. Any copied code keeps its notice and is listed in `THIRD_PARTY.md`.
- Interface in English by default; Spanish is chosen in settings or on the welcome screen and remembered.
- On macOS an Apple developer account would be needed to avoid the install warning. It does not affect personal use.
