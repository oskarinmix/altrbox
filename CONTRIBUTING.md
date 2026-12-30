# Contributing

Thanks for helping. Altrbox handles people's mail, so correctness comes before features.

## Before you start

For anything larger than a small fix, open an issue first. Report security problems as described in [SECURITY.md](SECURITY.md), not in an issue.

Never put real email content, addresses or passwords in issues, pull requests, tests or screenshots.

## Setup and checks

See [docs/development.md](docs/development.md). Before opening a pull request, run:

```bash
scripts/check.sh
```

## Rules

- Never delete permanently. `EXPUNGE` and the `\Deleted` flag are forbidden.
- Modules depend only on `crates/core`; see [docs/architecture.md](docs/architecture.md). `ui/src/lib/api.ts` mirrors `core` and changes with it.
- Tests use no real accounts and ask for no passwords.
- Subjects, full addresses and passwords never go to logs.
- Interface texts are written in English and Spanish with `t(en, es)`.
- Code comments, documentation and commit messages are in English.
- Add tests for what you change, and update the documentation and [CHANGELOG.md](CHANGELOG.md).

Contributions are licensed under [Apache-2.0](LICENSE). Code copied from elsewhere keeps its notice and is listed in [THIRD_PARTY.md](THIRD_PARTY.md).
