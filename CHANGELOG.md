# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.1] - 2026-12-31

### Added

- A **Move to trash** button above the sender list. It takes everything ticked on both sides.

### Fixed

- With senders ticked on the left and emails ticked on the right, actions reached only the emails. Now they take the whole senders plus those emails.

## [0.1.0] - 2026-12-29

The first version.

### Added

- Gmail accounts over IMAP with app passwords, stored in the system keychain.
- Senders grouped by address or domain, with sorting, search, period tabs, categories and counters.
- Bulk move to trash with preview, 10 second undo and protection of starred, protected and receipt-like mail.
- Unsubscribe, including one-click.
- Reading with sanitised HTML and remote images blocked.
- Archive, add labels, mark as opened or not opened, pin and protect senders.
- Rules, blocking and the "Rarely opened" filter.
- English and Spanish interface.

### Changed

- The app was renamed from Grust to Altrbox. On first start it moves the old local data and saved passwords; close Grust first.
