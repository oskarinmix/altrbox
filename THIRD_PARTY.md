# Bibliotecas de terceros

Altrbox se distribuye bajo Apache-2.0. Este archivo recoge las bibliotecas principales y su licencia. No hay código copiado de otros clientes de correo en esta etapa; si más adelante se reutiliza algo, conservará su aviso y se añadirá aquí.

Las versiones exactas están en `Cargo.lock`, `package-lock.json` y `ui/package-lock.json`.

## Rust

| Biblioteca | Licencia |
|---|---|
| ammonia | MIT OR Apache-2.0 |
| async-imap | MIT OR Apache-2.0 |
| async-trait | MIT OR Apache-2.0 |
| base64 | MIT OR Apache-2.0 |
| cssparser | MPL-2.0 |
| html5ever | MIT OR Apache-2.0 |
| keyring | MIT OR Apache-2.0 |
| mail-parser | Apache-2.0 OR MIT |
| psl | MIT/Apache-2.0 |
| reqwest | MIT OR Apache-2.0 |
| rusqlite | MIT |
| rustls-platform-verifier | MIT OR Apache-2.0 |
| serde, serde_json | MIT OR Apache-2.0 |
| tauri, tauri-plugin-opener | Apache-2.0 OR MIT |
| thiserror | MIT OR Apache-2.0 |
| tokio | MIT |
| tokio-rustls | MIT OR Apache-2.0 |
| tracing | MIT |
| url | MIT OR Apache-2.0 |
| uuid | Apache-2.0 OR MIT |

`keyring` 4 usa almacenes nativos: Keychain Services en macOS, Credential Manager en Windows y Secret Service en Linux.

`cssparser` y algunas dependencias transitivas (por ejemplo `selectors`, a través de Tauri) usan MPL-2.0. Esa licencia cubre esos archivos, no el código de Altrbox.

## Interfaz y herramientas

| Biblioteca | Licencia |
|---|---|
| @tauri-apps/api, @tauri-apps/cli | Apache-2.0 OR MIT |
| svelte, @sveltejs/vite-plugin-svelte | MIT |
| vite, vitest | MIT |
| typescript | Apache-2.0 |
| svelte-check | MIT |
| lightningcss (transitiva de Vite) | MPL-2.0 |

El resto de paquetes de npm de la interfaz son en su mayoría MIT, Apache-2.0, ISC o BSD. Consulta los archivos de bloqueo para el listado completo.
