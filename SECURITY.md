# Security

## Reporting a vulnerability

Report it privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability** ([direct link](https://github.com/oskarinmix/altrbox/security/advisories/new)). Do not open a public issue.

Include what happens, the steps to reproduce it and the version or commit. Use made-up mail; never send real email content, addresses or passwords.

## Supported versions

Altrbox is at an early version (0.1.1). Fixes go to the main branch.

## What matters most

- Mail being deleted permanently, or moved without the user's confirmation or rule.
- Email content running code, reaching the app or loading remote content unasked.
- Requests to local network addresses through unsubscribe or images.
- Exposure of app passwords.

The local database is not encrypted by design; see [docs/privacy.md](docs/privacy.md).
