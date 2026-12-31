# Usage guide

Names in **bold** are the ones the English interface shows.

- [Connect an account](#connect-an-account)
- [Find your way around](#find-your-way-around)
- [Senders](#senders)
- [Emails](#emails)
- [Move to trash](#move-to-trash)
- [Archive, label, opened](#archive-label-and-mark-as-opened)
- [Protect and pin](#protect-and-pin)
- [Unsubscribe](#unsubscribe)
- [Rules](#rules)
- [Block and unblock](#block-and-unblock)
- [Settings](#settings)
- [Coming from Grust](#coming-from-grust)
- [Troubleshooting](#troubleshooting)

## Connect an account

1. Turn on 2-Step Verification in your Google account. Google does not offer app passwords without it.
2. Create an app password at <https://myaccount.google.com/apppasswords>.
3. In Altrbox, fill in **Gmail address** and **App password**, then select **Connect**.

To add another account, open **Settings** and select **Add account**.

The first scan reads the headers of all your mail, newest first, and shows **Scanning** with a percentage. Spam, trash, drafts and sent mail are not included. After that Altrbox checks for changes when it starts, every 5 minutes, and when you select **Refresh**.

### Reconnect

If Gmail stops accepting a password (for example, you revoked it), a notice appears with a **Reconnect** button. Create a new app password and paste it. Mail already saved stays visible in the meantime.

### Remove an account

Open **Settings**, select the trash icon next to the account, then **Remove from Altrbox**. Nothing changes in Gmail.

This deletes from your computer the account's password, saved headers, opened message contents, scan progress and unsubscribe records. It does **not** delete your rules, pinned senders or protected senders, which apply to all accounts. To erase everything, see [privacy](privacy.md#erase-everything).

## Find your way around

The top bar has the tabs:

| Tab | Shows |
|---|---|
| **All mail** | Everything, including archived mail |
| **Today** | Received since midnight and still in the inbox |
| **1 day**, **3 days**, **1 week** | Received in the last 24, 72 or 168 hours and still in the inbox |

In a period tab, actions only reach the emails of that period.

**Category** limits the view to **Primary**, **Promotions**, **Social**, **Updates** or **Forums**, as Gmail classifies them. **All** shows every category. Every tab and category has a counter: the number of emails you would see by selecting it.

**Inbox only** hides archived mail in **All mail**. Period tabs always show the inbox only.

## Senders

The left side lists who writes to you: count, unread, size, latest date, and badges for **unsub** (an unsubscribe option exists) and **unsubscribed** (you already asked). A warning sign means some emails look like receipts, orders or codes.

- **Group by** **Sender** (exact address) or **Domain**. A domain with several addresses can be expanded, and each address selected on its own. Personal mail domains such as `gmail.com` are never merged, because each address is a different person.
- **Sort** by **Count**, **Size**, **Date** or **Name**; the arrow reverses the order.
- **Search senders** matches names and addresses.
- **Rarely opened** lists senders with at least 5 emails of which 9 in 10 were never opened. Pinned and protected senders are left out.
- Tick senders to act on several at once. **Select all loaded** ticks the rows loaded so far, not necessarily the whole list. **Clear selection** unticks them.

## Emails

Select a sender to see their emails. In a period tab or a category you also see the emails of all senders without choosing one.

Select an email to read it. Altrbox downloads it and marks it as opened in Gmail. Remote images are blocked; **Load images** fetches them for that email. Links open in your browser, and the destination is shown when you point at one. Attachments are listed by name and size; downloading them is not available yet.

### Search within a list

The box **Search by subject or sender** narrows the list you are looking at. Choose **Contains** or **Does not contain**. All the words must match; capitals and accents are ignored. It searches the subject, sender name and address, **not the body** of the emails.

While a filter is on and no email is ticked, actions on the right apply only to what was found.

### Select emails

Tick emails one by one, or use **Select all** (**Select all matches** when filtering). It covers the whole list, including rows not loaded yet, and leaves starred emails unticked. **Unselect** clears the ticks.

Ticks on both sides add up: with two senders ticked on the left and two emails of a third ticked on the right, every action takes both senders whole plus those two emails. The button shows the total. If you tick emails of a sender that was ticked whole, its own tick is removed and only those emails count; ticking the sender again takes it whole. Opening another sender clears the emails you had ticked.

## Move to trash

1. Choose senders or emails, then select **Move to trash**. The button on the left takes everything ticked on both sides, even while you read an email or search.
2. For whole senders, choose which emails: **All**, **All except the most recent of each sender** (or domain), or **Older than a date** (only in **All mail**). Tick **Include starred** if you want starred ones too.
3. Check the total and the list of senders.
4. Confirm.

Held back by default:

- **Receipts, orders and codes.** Detected from words in the subject, in English and Spanish. They go only if you tick the **Also include…** box. The detection is a guess: it can miss some and flag others.
- **Starred emails**, when acting on whole senders. Emails you tick one by one are included even if starred.
- **Protected senders**, always.

The list is fixed when you confirm: mail that arrives later is not included.

You then have **10 seconds** to select **Undo**; nothing is sent to Gmail before that. If you close Altrbox during the wait, the operation is paused and you choose **Continue** or **Discard** next time. If moving fails partway, **Retry** takes care of the rest.

After that, restore mail from Gmail's trash, which keeps it for 30 days. Altrbox never deletes permanently.

## Archive, label and mark as opened

These act on the same selection as trashing. They delete nothing, so they also reach starred and protected mail.

- **Archive** removes the emails from the inbox; they stay in All Mail. The notice offers **Undo**.
- **Label** adds an existing Gmail label, or creates a new one. `Parent/Child` makes a nested label. Altrbox cannot remove labels yet and does not show which labels an email has: do that in Gmail.
- The envelope buttons **Mark as opened** and **Mark as not opened** change Gmail's read state.

## Protect and pin

Each sender row has two buttons.

- **Pin** keeps the sender at the top whatever the order. It protects nothing.
- **Protect** (the lock) keeps the sender's mail out of bulk trashing, trash rules and unsubscribe requests. Archive, label and mark still apply.

## Unsubscribe

Select **Unsubscribe** with one or more senders chosen. Altrbox first shows what will happen for each sender. It decides from the newest email that carries unsubscribe information.

| Group shown | What happens when you confirm |
|---|---|
| **Altrbox will send the request to** | The sender supports one-click unsubscribe ([RFC 8058](https://www.rfc-editor.org/rfc/rfc8058)) and Gmail reports a passing DKIM signature. Altrbox sends one HTTPS `POST` with the body `List-Unsubscribe=One-Click` to the address in the email. No cookies, no redirects followed. |
| **In your browser** | Nothing is sent. You get a button to open the sender's page. |
| **By email only** | Nothing is sent. Altrbox shows the address; it cannot send mail yet. |

"**Requested**" means the sender's server accepted the request, not that mail will stop. Requests are made per account. Afterwards you can move the old emails to trash too, with the usual preview.

## Rules

A rule acts on mail that arrives. Rules run **only while Altrbox is open**, at the end of each sync, for all accounts. Mail that arrives while it is closed is handled the next time you open it. The first scan of a new account applies no rules.

### Create a rule

Select **Rule** with senders chosen, or open **Settings** and select **New rule**.

- **Senders**: addresses or domains, one per line. A domain covers its addresses and subdomains.
- **Subject or sender text (optional)**, with **Contains** or **Does not contain**. A rule needs a sender or a "contains" text.
- **What to do**: **Organize** (**Add label**, **Archive**, **Mark as opened**, in any combination) or **Move to trash**.

The dialog shows how many emails you already have that match, with examples. **Also apply to the ones already here** (or **Also trash the ones already here**) is optional and off by default.

Trash rules never take starred or protected mail. **Keep receipts, orders and codes** is on by default. A whole personal domain such as `gmail.com` cannot be sent to trash. Trashing by rule has the same 10 second undo.

If you bring a trashed email back in Gmail, automatic rules leave it alone. Applying a rule yourself to the emails already here can reach it again.

### Example: a "Banks" label

1. **Settings**, **New rule**.
2. In **Senders**, one domain per line:

   ```
   mybank.com
   otherbank.com
   cardcompany.com
   ```

3. Keep **Organize**, type `Banks` in **Add label**, and tick **Archive** if you want them out of the inbox.
4. Tick **Also apply to the … already here**, then **Save rule**.

### Add a sender to an existing rule

Choose the sender in the list, select **Rule**, pick the rule under **Add to**, and save. The rule keeps its own text condition.

### Manage rules

In **Settings**, under **Rules**: the checkbox turns a rule off or on, **Edit** changes it, and the trash icon deletes it. Deleting a rule leaves what it already did. A changed rule is not re-run on mail it has already seen.

## Block and unblock

**Block** makes a trash rule for the chosen senders. By default it also trashes the mail already here, **including receipts**: tick **Keep receipts, orders and codes** if you want to keep them. Starred and protected mail stays. Grouped by domain, you block the whole domain.

The **Undo** in the bottom bar brings back the trashed mail but **does not remove the block**. To unblock, open **Settings**, find the entry under **Rules** and select **Unblock**.

A block made while a text filter is on keeps that text, and is listed as an ordinary rule: remove it with the trash icon.

## Settings

- **Language**: English (default) or Español. Also available on the welcome screen.
- **Show mail from**: with several accounts, view one or all.
- **Accounts** and **Rules**, described above.

## Coming from Grust

Altrbox used to be called Grust. **Close Grust first.** On first start Altrbox moves Grust's local database to its own folder, and moves each saved password to its own keychain entry the first time it reads it. If Grust is still running, Altrbox does not start and nothing is moved. You may need to choose your language again.

## Troubleshooting

**The app password is refused.** Check that it is an app password, not your account password, that 2-Step Verification is on and that the address is right. Create a new one if in doubt: changing your Google password revokes app passwords. Some work and school accounts do not allow them.

**"Turn on “Show in IMAP” for “All Mail”".** In Gmail on the web, open Settings, Labels, and enable **Show in IMAP** for All Mail.

**"This computer has no keychain available".** Altrbox keeps the password in memory only, so you reconnect on each start. On Linux, install and unlock a Secret Service provider such as GNOME Keyring or KWallet.

**"Gmail asks to wait. Altrbox will retry."** Gmail is limiting access, for example because of too many connections. Altrbox retries with growing pauses of up to 5 minutes. Closing other mail programs can help.

**A label name is rejected.** Gmail's system names (`Inbox`, `Trash`, `Spam`, `Sent`, `[Gmail]/…` and similar) are refused, as are backslashes, empty parts between slashes and names over 225 characters. Gmail may refuse others.

**A category is empty.** Categories are filled during a sync. If Gmail refuses the category search, mail is synced without them and shows only under **All**.

**"Gmail reorganized the mailbox".** Pending actions on that account are cancelled and it is scanned again. Choose the emails again when the scan ends.
