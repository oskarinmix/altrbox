# Grust, etapa 1: plan de implementación

> **Para agentes:** cada tarea la hace un agente en su propia copia del repositorio. Los pasos usan casillas (`- [ ]`).

**Objetivo:** aplicación de escritorio que agrupa el correo de Gmail por remitente, manda a la papelera en bloque y gestiona bajas.

**Arquitectura:** `core` fija tipos e interfaces. Seis módulos de Rust y tres partes de la interfaz se construyen a la vez contra versiones simuladas. Después se unen en `src-tauri`.

**Tecnología:** Rust 2024, Tauri 2, async-imap, rusqlite, reqwest, ammonia, keyring, Svelte 5, TypeScript, Vitest.

**Diseño:** `docs/superpowers/specs/2026-12-27-grust-design.md`

## Restricciones globales

- Solo se modifican los archivos de la propia tarea. `crates/core`, `ui/src/lib`, `Cargo.toml` raíz y `src-tauri` son del agente principal: si falta algo, se pide en el informe final sin cambiarlo.
- Prohibido `EXPUNGE` y `\Deleted`. Nunca borrar de forma definitiva.
- Prohibido usar cuentas reales, pedir contraseñas o leer el llavero del usuario.
- Los errores usan `GrustError`; `message` no contiene contraseñas, asuntos ni direcciones.
- Sin `unsafe`, sin `unwrap()` sobre datos externos fuera de pruebas.
- Pruebas primero. Las pruebas no salen a Internet.
- Varios agentes compilan a la vez: usar `CARGO_BUILD_JOBS=3` y compilar solo el módulo propio con `-p`.
- Commits pequeños en la rama propia, con `Co-Authored-By` del modelo. Sin push.

## Casos fáciles de olvidar

Cada uno tiene su prueba en la tarea indicada.

1. Asuntos y nombres codificados (`=?UTF-8?Q?…?=`) o con bytes inválidos: se muestran legibles y nunca detienen el análisis (tarea 1).
2. Correos borrados en Gmail por otra vía durante una operación: no la hacen fallar (tarea 2).
3. Contraseña de aplicación pegada con espacios, como la muestra Google: funciona (tarea 2).
4. `List-Unsubscribe` con varios enlaces, espacios o saltos de línea (tarea 3).
5. La lista se actualiza durante el análisis sin perder la selección ni la posición (tarea 4).

---

### Tarea 0: base común (agente principal)

- [x] `crates/core`, contrato de `Store`, versiones simuladas, armazón de `ui` y ventana de Tauri.

### Tarea 1: `crates/mail`

**Archivos:** `crates/mail/src/{lib,connect,session,parse}.rs`, `crates/mail/tests/`.

**Produce:** `pub struct GmailConnector; impl GmailConnector { pub fn new() -> Self }`, que implementa `MailConnector`. Internamente la sesión es genérica sobre el flujo, para probarla sin TLS contra un servidor simulado en memoria que apunta las órdenes recibidas.

- [ ] Servidor simulado con guion: responde a `LOGIN`, `CAPABILITY`, `LIST`, `SELECT`, `UID SEARCH`, `UID FETCH`, `UID STORE` y `UID MOVE`.
- [ ] `login_failure_is_auth_failed`: `NO [AUTHENTICATIONFAILED]` produce `AuthFailed`; "Too many simultaneous connections" y `[THROTTLED]`/`[OVERQUOTA]`, `RateLimited`; corte o tiempo agotado, `Network`.
- [ ] `finds_folders_by_attribute`: con nombres traducidos y UTF-7 devuelve los que tienen `\All` y `\Trash`; sin `\All`, `AllMailHidden`.
- [ ] `fetch_headers_reads_everything`: pide `UID X-GM-MSGID X-GM-LABELS FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST LIST-ID AUTHENTICATION-RESULTS)]` y rellena `RemoteMessage`. `in_inbox` sale de `\Inbox`; `outgoing` es `\Sent` o `\Draft` sin `\Inbox`.
- [ ] `decodes_names_and_subjects`: `=?UTF-8?Q?C=C3=B3digo?=` da "Código"; ISO-8859-1 y bytes inválidos no fallan; un `From` ausente da dirección vacía.
- [ ] `dkim_only_from_google`: solo vale el primer `Authentication-Results` cuyo servidor es `mx.google.com` con `dkim=pass`; uno añadido por el remitente se ignora.
- [ ] `list_uids_handles_empty_range`: `first > last` no envía nada; el resultado está ordenado y dentro del rango, aunque `n:*` devuelva uno fuera.
- [ ] `uid_sets_are_compact`: `[1,2,3,7]` se envía como `1:3,7`, y una lista vacía no envía orden.
- [ ] `trash_uses_only_move`: envía `UID MOVE`; sin la capacidad `MOVE`, `Unsupported`; entre las órdenes recibidas no aparece `EXPUNGE` ni `\Deleted`.
- [ ] `reading_never_marks_seen`: ninguna lectura usa `BODY[` sin `PEEK`; `mark_seen` usa `+FLAGS.SILENT (\Seen)` o `+FLAGS (\Seen)`.
- [ ] Conexión real con TLS y verificador del sistema. Tiempos: conectar 30 s, órdenes 60 s, descargas 120 s.
- [ ] Contraseñas con `"` y `\` se envían bien escapadas.

### Tarea 2: `crates/engine`

**Archivos:** `crates/engine/src/{lib,sync,operations,previews}.rs`, `crates/engine/tests/`.

**Consume:** solo `grust-core`; prueba con `grust_core::fakes`.

**Produce:**

```rust
pub struct Deps {
    pub store: Arc<dyn Store>, pub mail: Arc<dyn MailConnector>, pub secrets: Arc<dyn SecretStore>,
    pub renderer: Arc<dyn ContentRenderer>, pub web: Arc<dyn WebActions>, pub clock: Arc<dyn Clock>,
}
pub struct EngineConfig { pub undo: Duration, pub sync_interval: Duration, pub batch_size: usize,
    pub move_chunk: usize, pub preview_ttl: Duration, pub retry_base: Duration }
// Default: 10 s, 300 s, 500, 200, 600 s, 2 s
#[derive(Clone)] pub struct Engine { /* Arc interno */ }
impl Engine {
    pub async fn start(deps: Deps, config: EngineConfig) -> Result<Engine>;
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent>;
    pub async fn shutdown(&self);
    pub async fn add_account(&self, email: &str, password: Secret) -> Result<Account>;
    pub async fn reconnect_account(&self, id: AccountId, password: Secret) -> Result<()>;
    pub async fn list_accounts(&self) -> Result<Vec<Account>>;
    pub async fn remove_account(&self, id: AccountId) -> Result<()>;
    pub async fn sync_now(&self) -> Result<()>;            // lanza y vuelve enseguida
    pub async fn list_senders(&self, query: SenderQuery) -> Result<SenderPage>;
    pub async fn list_messages(&self, query: MessageQuery) -> Result<MessagePage>;
    pub async fn open_message(&self, id: MessageId) -> Result<OpenedMessage>;
    pub async fn load_remote_images(&self, id: MessageId) -> Result<String>;
    pub async fn preview_trash(&self, selection: TrashSelection) -> Result<TrashPreview>;
    pub async fn confirm_trash(&self, preview_id: &str, accept_transactional: bool) -> Result<Operation>;
    pub async fn undo_operation(&self, id: OperationId) -> Result<Operation>;
    pub async fn resume_operation(&self, id: OperationId) -> Result<Operation>;
    pub async fn list_operations(&self) -> Result<Vec<Operation>>;
    pub async fn preview_unsubscribe(&self, account_ids: Option<Vec<AccountId>>, group_by: GroupBy, keys: Vec<String>) -> Result<UnsubscribePreview>;
    pub async fn confirm_unsubscribe(&self, preview_id: &str) -> Result<Vec<UnsubscribeResult>>;
    pub async fn set_sender_protected(&self, addresses: Vec<String>, protected: bool) -> Result<()>;
}
```

**Cuentas**

- [ ] `add_account_checks_before_saving`: quita espacios de la contraseña y normaliza la dirección; si `connect` o `folders` falla, no queda nada en `store` ni en `secrets`. Si falla `secrets`, tampoco queda la cuenta.
- [ ] `remove_account_leaves_no_trace`: borra datos y contraseña, detiene su sincronización y emite `SendersChanged`.
- [ ] `auth_failure_marks_only_that_account`: pasa a `NeedsReconnect`, emite el evento y las demás siguen. `reconnect_account` la recupera y sincroniza.

**Sincronización**

- [ ] `scans_newest_first_and_resumes`: lotes de `batch_size` desde el UID más alto hacia abajo, con `save_batch` por lote y `SyncProgress`. Tras un corte continúa bajo `lowest_uid` sin repetir lo guardado.
- [ ] `picks_up_changes`: trae los UID mayores que `highest_uid`, elimina los desaparecidos con `list_uids` y `remove_missing`, y actualiza estados.
- [ ] `uid_validity_change_resets`: llama a `reset_account`, emite `OperationChanged` de las afectadas y vuelve a analizar.
- [ ] `retries_with_backoff`: errores `is_retryable` esperan `retry_base`, el doble cada vez, hasta 5 minutos. Con `tokio::time::pause`.
- [ ] Máximo dos conexiones por cuenta: sincronización, y acciones con lectura.

**Papelera**

- [ ] `confirms_exactly_what_was_shown`: un correo que llega entre la vista previa y la confirmación no se mueve. La vista previa vale una vez y caduca: `PreviewExpired`. Una selección vacía al confirmar da `InvalidInput`.
- [ ] `transactional_needs_acceptance`: sin aceptar, `ConfirmationRequired`, y la vista previa sigue siendo válida.
- [ ] `undo_before_deadline_touches_nothing`: ninguna llamada `move_to_trash`. Después del plazo, deshacer da `InvalidState`. La carrera se resuelve con `transition_operation`.
- [ ] `executes_after_deadline`: comprueba UIDVALIDITY, llama a `skip_ineligible_items`, mueve en grupos de `move_chunk` por cuenta y anota cada grupo.
- [ ] `cut_after_move_is_not_a_failure`: con `drop_after_move`, al reconectar usa `list_uids`; los que ya no están cuentan como `Moved` y no se repiten.
- [ ] `externally_deleted_messages_are_fine`: también cuentan como `Moved`.
- [ ] `partial_failure_reports_and_resumes`: una cuenta falla y otra no: `Partial`, con `error` igual al código en snake_case. `resume_operation` reintenta solo lo fallido. `Unsupported` no se reintenta solo.
- [ ] `restart_pauses_waiting_operations`: al arrancar, `Waiting` pasa a `Paused`; `Running` se comprueba con el servidor y continúa.
- [ ] `resume_operation` vale en `Paused`, `Partial` y `Failed`; `undo_operation`, en `Waiting` y `Paused`.

**Lectura y bajas**

- [ ] `open_message_caches_and_marks_seen`: la segunda vez no descarga. Si falla marcar como leído, el correo se muestra igual.
- [ ] `load_remote_images_skips_failures`: descarga como máximo 6 a la vez; una imagen que falla no impide las demás.
- [ ] `unsubscribe_runs_each_account`: `OneClick` llama a la web y da `Requested` o `Failed`; `Browser` y `Mail` devuelven `OpenBrowser` y `NeedsMail` sin conectar. Se registra cada resultado y un fallo no detiene el resto.
- [ ] `Store` se llama siempre desde `spawn_blocking`.

### Tarea 3: `crates/unsub`

**Archivos:** `crates/unsub/src/{lib,headers,safe_http}.rs`.

**Produce:** `pub struct WebClient; impl WebClient { pub fn new() -> Result<Self> }`, que implementa `WebActions`.

- [ ] `parses_header_variants`: varios `<…>`, saltos de línea, espacios y mayúsculas. Orden de preferencia: un clic, navegador, correo, `None`.
- [ ] `one_click_needs_everything`: enlace HTTPS, `List-Unsubscribe-Post: List-Unsubscribe=One-Click` y `dkim_pass`. Si falta algo, `Browser`. `Browser` admite http y https; otros esquemas se ignoran. De `mailto:` se devuelve solo la dirección.
- [ ] `domain` es el host real: `https://banco.com@malo.com/` se rechaza por llevar credenciales. Los dominios internacionales se muestran en punycode.
- [ ] `sends_exact_request`: `POST`, `Content-Type: application/x-www-form-urlencoded`, cuerpo `List-Unsubscribe=One-Click`, sin cookies ni `Referer`, y un `User-Agent` genérico "Grust". Éxito: 2xx.
- [ ] `blocks_private_addresses`: HTTPS y puerto 443 obligatorios. `BlockedUrl` para loopback, privadas, link-local, CGNAT, multicast, reservadas, IPv6 ULA e IPv4 dentro de IPv6, tanto literales como resueltas por DNS. Basta una IP prohibida para rechazar.
- [ ] `connects_to_the_checked_ip`: se resuelve una vez y se fija esa IP en la conexión.
- [ ] `redirects`: en bajas no se siguen: `BlockedUrl`. En imágenes, hasta 3, revalidando cada salto.
- [ ] Imágenes: solo HTTPS, tipo `image/*` salvo SVG, hasta 5 MB contados al leer. Tiempo límite total de 15 s.
- [ ] Las pruebas usan un servidor local mediante un resolutor sustituible solo en pruebas; el constructor público no permite saltarse las reglas.

### Tarea 4: lista de remitentes

**Archivos:** `ui/src/senders/`.

**Consume:** `useSession()`, `Backend`, `format.ts`. **Produce:** `SendersPanel.svelte`, que escribe `session.focused`, `session.selected`, `session.groupBy` y `session.inboxOnly`.

- [ ] Barra: búsqueda con 200 ms de espera, agrupar por remitente o dominio, orden (cantidad, tamaño, fecha, nombre) y dirección, y "Solo recibidos".
- [ ] Fila: casilla, nombre, dirección, cantidad, no leídos, tamaño, última fecha, "baja" si `canUnsubscribe`, "baja solicitada" con fecha, ⚠ con texto accesible y candado si está protegido. `key` vacío se muestra como "Remitente desconocido".
- [ ] Clic en la fila la enfoca; la casilla la marca. Hay "marcar todos los cargados" y "quitar marcas". Nada empieza marcado.
- [ ] Botón para proteger o dejar de proteger, con `setSenderProtected(group.addresses, …)`.
- [ ] Páginas de 100 al acercarse al final. Con miles de filas solo se dibujan las visibles.
- [ ] `mantiene selección y posición al refrescar`: al subir `session.revision` se vuelven a pedir las páginas cargadas; se actualizan los datos de `selected` y `focused` por `key`, y se quitan los que ya no existen.
- [ ] Cambiar cuenta, agrupación o "Solo recibidos" limpia la selección.
- [ ] Respuestas que llegan desordenadas: solo cuenta la última petición.
- [ ] Estados: cargando, vacío, sin resultados y error con "Reintentar". Uso completo con teclado.

### Tarea 5: cuentas, bajas y operaciones

**Archivos:** `ui/src/accounts/`, `ui/src/unsubscribe/`, `ui/src/operations/`.

**Produce:** `Welcome.svelte`, `AccountBar.svelte`, `OperationsBar.svelte` y `UnsubscribeDialog.svelte` con las propiedades ya declaradas en su archivo.

- [ ] Alta: dirección y contraseña de aplicación, pasos breves y enlaces a `https://myaccount.google.com/apppasswords` y a la ayuda de Google con `openExternal`. Explica que requiere verificación en dos pasos y que algunas cuentas de empresa no lo permiten.
- [ ] La contraseña usa `type="password"`, se borra del estado al terminar o fallar y nunca se escribe en consola.
- [ ] Error de alta: muestra `errorText`, conserva la dirección. El botón se bloquea mientras se conecta. Al terminar llama a `session.reloadAccounts()`.
- [ ] `AccountBar`: selector "Todas" y cada cuenta, progreso del análisis, actualizar, añadir, quitar con confirmación que aclara que Gmail no se toca, y "Reconectar" en `needsReconnect`.
- [ ] `OperationsBar`: carga `listOperations()` y sigue `operationChanged`. En espera: "N correos irán a la papelera en S s" con "Deshacer". `running`: progreso. `paused`: "Continuar" y "Descartar". `partial` y `failed`: cuántos se movieron, motivo y "Reintentar". `done`: aviso que se cierra solo a los 6 s. `cancelled`: explicación.
- [ ] Los cambios se anuncian con `aria-live="polite"`, sin anunciar cada segundo.
- [ ] `UnsubscribeDialog`: pide la vista previa y agrupa por método, mostrando cada dominio que se contactará. Confirma, muestra resultados como "solicitada", nunca "conseguida". `openBrowser` da un botón "Abrir página" por remitente. Al final ofrece "Mandar también lo antiguo a la papelera", que llama a `onclose(true)`.
- [ ] Sin remitentes con baja, lo dice y no permite confirmar. Usa `<dialog>` modal, Escape y foco correcto.

### Tarea 6: correos, lector y papelera

**Archivos:** `ui/src/messages/`.

**Produce:** `MessagesPanel.svelte`, con `Reader.svelte` y `TrashDialog.svelte`.

- [ ] Cabecera: si hay `session.selected`, resume cuántos remitentes y correos; si no, `session.focused`. Acciones: "A la papelera", y "Darse de baja" si alguno lo permite. Sin nada elegido, un estado vacío que explica qué hacer.
- [ ] Lista de correos del remitente enfocado, páginas de 100: casilla, asunto, fecha, ⚠ y destacado. Con casillas marcadas la acción pasa a "Mandar N a la papelera" y usa `target: messages`.
- [ ] Se recarga al cambiar `session.revision` y conserva las casillas de los correos que siguen.
- [ ] `TrashDialog`: todos, todos menos los últimos N, o anteriores a una fecha; "Incluir destacados", desmarcado. Cada cambio pide una vista previa nueva y muestra total, tamaño, desglose por cuenta y remitente, y cuántos destacados y protegidos se excluyen.
- [ ] Solo se confirma la última vista previa recibida. Con `transactional > 0` hay una casilla aparte obligatoria. Con total 0 no se puede confirmar. `preview_expired` pide otra sin cerrar.
- [ ] Tras confirmar, limpia la selección. Tras `onclose(true)` de `UnsubscribeDialog`, abre `TrashDialog` con los mismos remitentes.
- [ ] `Reader`: HTML en `<iframe sandbox="allow-same-origin" srcdoc>`, sin `allow-scripts`. Incluye una CSP `default-src 'none'; img-src data:; style-src 'unsafe-inline'`. Los clics en enlaces se interceptan y llaman a `openExternal`; nunca navegan dentro.
- [ ] Al pasar por un enlace o enfocarlo se ve su destino real. Botón "Cargar imágenes" solo si `remoteImages` no está vacío. Adjuntos con nombre y tamaño, sin descarga.
- [ ] Volver del lector conserva la posición. Cambiar rápido de correo no muestra el anterior.

### Tarea 7: `crates/store`

**Archivos:** `crates/store/src/`, `crates/store/tests/{contract,perf}.rs`.

**Produce:** `SqliteStore::open(path: &Path) -> Result<Self>`, `SqliteStore::open_in_memory() -> Result<Self>` y `with_body_limit(self, bytes: u64) -> Self` (por defecto 500 MB). Implementa `Store`.

- [ ] `tests/contract.rs`: `store_contract::run_all` con archivos temporales.
- [ ] Migraciones con `PRAGMA user_version`; abrir dos veces no cambia nada; una versión más nueva que la conocida da `Storage` sin tocar el archivo.
- [ ] WAL, claves foráneas y `busy_timeout`. En Unix el archivo se crea con permisos 0600.
- [ ] `gmail_id` ocupa 64 bits sin signo: `u64::MAX` se guarda y se recupera.
- [ ] Buscar ignora mayúsculas también con acentos (`"PÉREZ"` encuentra `"Pérez"`), y `%` y `_` son texto.
- [ ] `save_batch` es atómico: si falla un correo, no cambia ni el avance.
- [ ] Listas de más de 40.000 identificadores no superan el límite de parámetros de SQLite.
- [ ] `bodies_are_evicted`: al pasar el límite se borran los usados hace más tiempo; leer cuenta como uso.
- [ ] `perf.rs`: 50.000 correos, 2.000 remitentes y 2 cuentas. `list_senders` por dirección y dominio, y con búsqueda, en menos de 200 ms con `--release`. `save_batch` de 500 y `select_trash_targets` de 10.000 se miden y se informan.

### Tarea 8: `crates/content`

**Archivos:** `crates/content/src/`.

**Produce:** `pub struct HtmlRenderer; impl HtmlRenderer { pub fn new() -> Self }`, que implementa `ContentRenderer`.

- [ ] `removes_active_content`: sin `script`, `iframe`, `object`, `embed`, `form`, `input`, `button`, `meta`, `base`, `link`, `svg`, `math`, atributos `on*`, ni URL `javascript:` o `data:` en enlaces.
- [ ] `no_remote_requests`: el HTML resultante no provoca ninguna conexión. `src`, `srcset`, `background`, `poster` y `url(…)` o `@import` en CSS se eliminan o neutralizan, también con escapes CSS. Las `img` http(s) quedan con `data-remote-src` y su URL aparece una vez en `remote_images`.
- [ ] `with_images` cambia solo las recibidas, escapa la URL y usa `data:<mime>;base64,…`. Rechaza tipos que no sean `image/*` o sean SVG.
- [ ] Imágenes `cid:` incluidas como `data:`. Hasta 10 MB en total; el resto se omite.
- [ ] Enlaces: solo `http`, `https` y `mailto`, con `rel="noopener noreferrer"`.
- [ ] Texto sin HTML: escapado, con párrafos y enlaces http(s) detectados. Se prefiere HTML si existen ambos.
- [ ] Conserva tablas, colores, tamaños y alineación, para que los boletines se reconozcan.
- [ ] Adjuntos: nombre decodificado y sin rutas ni caracteres de control, tipo y tamaño. Sin nombre: "adjunto".
- [ ] Entrada vacía, truncada, con charset desconocido, HTML muy anidado y 10 MB de HTML: sin pánico y en menos de 5 s con `--release`.

### Tarea 9: `crates/secrets`, instaladores y comprobaciones

**Archivos:** `crates/secrets/`, `.github/workflows/`, `scripts/`, `README.md`, `LICENSE`, `THIRD_PARTY.md`.

**Produce:** `pub struct Keychain; impl Keychain { pub fn new() -> Self }`, que implementa `SecretStore` con servicio `app.grust.desktop` y la dirección como usuario.

- [ ] Llaveros nativos en macOS, Windows y Linux (Secret Service), con las opciones correctas de `keyring` 4 por sistema.
- [ ] `falls_back_to_memory`: si el llavero no está disponible, la contraseña queda solo en memoria hasta cerrar y `is_persistent()` da `false`. Nunca se escribe en disco. Cancelar el permiso no equivale a "no existe": da `SecretsUnavailable`.
- [ ] `get` sin guardar da `NotFound`; `delete` repetido no falla. Se prueba con un llavero simulado; el real, solo en una prueba `#[ignore]`.
- [ ] `scripts/check.sh`: formato, clippy, pruebas de Rust y de la interfaz, y una búsqueda que falla si `crates/*/src` usa `expunge(` o `\Deleted` fuera de comentarios. Lanza a la vez lo independiente y devuelve error si algo falla.
- [ ] CI en `ubuntu`, `macos` y `windows` con `npm ci` y caché. `permissions: contents: read`, acciones fijadas por versión.
- [ ] Flujo de instaladores manual y por etiqueta `v*`: dmg universal, msi o exe, deb y AppImage, subidos como artefactos. Sin firma y sin secretos.
- [ ] `README.md`: qué hace, privacidad (la base local no va cifrada), cómo obtener la contraseña de aplicación, desarrollo y avisos de seguridad al instalar sin firma. `LICENSE` Apache-2.0 completa.

### Tarea 10: unión (agente principal)

- [ ] Revisar e integrar cada rama. Revisión de `engine`, `unsub` y `content` por un modelo distinto del autor.
- [ ] `src-tauri`: órdenes de `tauriBackend.ts`, evento `engine`, reloj real, base en la carpeta de datos y cierre ordenado. `open_external` valida `http`, `https` y `mailto`.
- [ ] Prueba de principio a fin con `mail` contra el servidor simulado, `store` real y `engine`.
- [ ] Todas las comprobaciones, instalador de macOS y arranque de la app.
- [ ] Prueba del usuario con Gmail: criterios 1 a 4 del diseño y tiempo de análisis.
