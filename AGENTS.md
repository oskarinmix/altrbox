# Altrbox

Desktop email client for cleaning up Gmail by sender. Docs: `docs/architecture.md`, `docs/design.md`, `docs/development.md`, `docs/usage.md`.

- `crates/core` defines types (`types.rs`), interfaces (`ports.rs`), fakes (`fakes.rs`) and the `Store` contract. `ui/src/lib/api.ts` mirrors it for the interface: they change together.
- Each module depends only on `core`. `engine` does not know the implementations; `src-tauri` joins them.
- Never delete permanently: `EXPUNGE` and the `\Deleted` flag are forbidden.
- Tests use no real accounts and ask for no passwords. Subjects, full addresses and passwords never go to logs.
- Interface texts are bilingual through `t(en, es)` (`ui/src/lib/locale.svelte.ts`), with English as the default. Code comments, documentation and commit messages are in English; identifiers too.
- Brand (name, logo, colours, font): follow `brand/README.md` and use the assets and tokens in `brand/`.

Checks: `cargo fmt --check`, `cargo clippy -p <crate> --all-targets --all-features -- -D warnings`, `cargo test -p <crate> --all-features`. In `ui/`: `npm ci`, `npm run check`, `npm test`, `npm run build`. `npm run dev` opens the interface with sample data. Everything at once: `scripts/check.sh`.
