# Altrbox

Altrbox es un cliente de correo de escritorio para macOS, Windows y Linux. Agrupa el correo de Gmail por remitente para ver quién llena el buzón, mandar a la papelera en bloque, archivar, bloquear remitentes y gestionar bajas. Las reglas etiquetan, archivan o borran solas lo que llega; solo funcionan con Altrbox abierto.

No borra nada de forma definitiva: los correos van a la papelera de Gmail, que los conserva 30 días.

## Privacidad

- Altrbox solo se conecta a Gmail, a los dominios de baja que confirmes y a las imágenes remotas que pidas.
- No hay cuentas de Altrbox, servidor propio ni telemetría.
- Las contraseñas de aplicación se guardan en el llavero del sistema (Llavero de macOS, Administrador de credenciales de Windows o Secret Service en Linux). Nunca se escriben en la base local ni en los registros.
- Si el llavero no está disponible, la contraseña queda solo en memoria hasta cerrar la aplicación. En el siguiente inicio hay que volver a escribirla. Nunca se guarda en texto plano.
- **La base local no va cifrada.** Contiene cabeceras y, de los correos que abras, el contenido. La protege el cifrado de disco del sistema y los permisos de tu usuario. Quien pueda leer tus archivos puede leer ese correo.

## Contraseña de aplicación

Gmail no acepta la contraseña normal de la cuenta. Hace falta una [contraseña de aplicación](https://support.google.com/accounts/answer/185833):

1. Activa la verificación en dos pasos en tu cuenta de Google.
2. Abre [https://myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords).
3. Crea una contraseña y pégala en Altrbox. Los espacios que muestra Google no importan.

Algunas cuentas de empresa no permiten contraseñas de aplicación. En ese caso Altrbox no puede conectar.

Quitar una cuenta borra su contraseña del llavero y los datos locales. No cambia nada en Gmail.

## Desarrollo

Hace falta Rust estable, Node.js LTS y las [dependencias de Tauri 2](https://v2.tauri.app/start/prerequisites/) de tu sistema.

```bash
npm ci
npm ci --prefix ui
scripts/check.sh
```

`scripts/check.sh` revisa el formato, Clippy, las pruebas de Rust y de la interfaz, y que el código de producción no use `EXPUNGE` ni `\Deleted`.

```bash
npm run tauri -- dev
```

El instalador se crea con `CI=true npm run tauri -- build`; `CI=true` evita que Tauri controle Finder para decorar la ventana del `.dmg`.

`npm run dev` en `ui/` abre la interfaz con datos de ejemplo, sin Rust.

Las pruebas automáticas no usan cuentas reales ni el llavero del usuario. La prueba del llavero real está marcada con `#[ignore]`.

## Instalar sin firma

Los instaladores de esta etapa no van firmados.

- **macOS:** Gatekeeper puede bloquear la aplicación. Intenta abrirla una vez y permite la excepción en Ajustes del Sistema → Privacidad y seguridad. No desactives Gatekeeper.
- **Windows:** SmartScreen puede avisar de un editor desconocido. Comprueba que el archivo sale de este repositorio antes de continuar.
- **Linux:** el `.deb` no está firmado por un repositorio apt. El AppImage hay que marcarlo como ejecutable. Descárgalos solo de las publicaciones de este proyecto.

Una cuenta de desarrollador de Apple haría falta para evitar el aviso en macOS. No afecta al uso personal.

## Licencia

Apache-2.0. El texto completo está en [LICENSE](LICENSE). Las bibliotecas de terceros se enumeran en [THIRD_PARTY.md](THIRD_PARTY.md).
