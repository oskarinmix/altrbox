# Altrbox

Cliente de correo de escritorio centrado en remitentes. Diseño: `docs/superpowers/specs/`. Plan: `docs/superpowers/plans/`.

- `crates/core` define tipos (`types.rs`), interfaces (`ports.rs`), versiones simuladas (`fakes.rs`) y el contrato de `Store`. `ui/src/lib/api.ts` es su espejo para la interfaz: cambian juntos.
- Cada módulo depende solo de `core`. `engine` no conoce las implementaciones; `src-tauri` las une.
- Nunca se borra de forma definitiva: están prohibidos `EXPUNGE` y la marca `\Deleted`.
- Las pruebas no usan cuentas reales ni piden contraseñas. Asuntos, direcciones completas y contraseñas no van a los registros.
- Textos de interfaz en inglés y español con `t(en, es)` (`ui/src/lib/locale.svelte.ts`); el inglés es el idioma por defecto. Comentarios y documentación en español; identificadores en inglés.

Comprobaciones: `cargo fmt --check`, `cargo clippy -p <crate> --all-targets --all-features -- -D warnings`, `cargo test -p <crate> --all-features`. En `ui/`: `npm ci`, `npm run check`, `npm test`, `npm run build`. `npm run dev` abre la interfaz con datos de ejemplo.
