# Grust: diseño

Fecha: 27 de diciembre de 2026. Estado: aprobado.
"Grust" es un nombre provisional, tomado de la carpeta del proyecto.

Las decisiones marcadas con **[propuesta]** las tomó quien redacta y se pueden cambiar. El resto salió de la conversación.

## 1. Qué es y por qué

Grust es una aplicación de escritorio para limpiar y gestionar el correo de varias cuentas. Funciona en macOS, Windows y Linux.

El problema de partida es que Gmail no permite ordenar los correos por remitente. Por eso cuesta ver quién llena el buzón, borrar en bloque y cancelar suscripciones. Grust pone al remitente en el centro: primero muestra quién escribe y cuánto, y desde ahí se actúa.

Enviar correo es secundario. Primero será de uso personal y después podría publicarse como código abierto.

### Objetivos

- Ver todos los remitentes de una o varias cuentas, ordenados por cantidad, tamaño, fecha o nombre.
- Mandar a la papelera todos los correos de uno o varios remitentes en pocos clics.
- Cancelar suscripciones desde la misma lista.
- Más adelante, filtrar y etiquetar con ayuda de una IA que elige y paga cada usuario.
- Que se sienta rápida con decenas de miles de correos.

### Fuera de alcance

- Calendario, contactos y tareas.
- Servidor propio, cuentas de Grust o telemetría.
- Aplicación móvil.

### Lo que haría fracasar el proyecto

- Borrar algo que el usuario no vio ni confirmó.
- Borrar algo de forma irreversible.
- Enviar datos del correo a un tercero sin permiso explícito.
- Sentirse lenta o pesada como una aplicación de Electron.

## 2. Formas de construirlo que se consideraron

| Opción | A favor | En contra |
|---|---|---|
| **A. App nueva con Tauri e IMAP (elegida)** | Lee cabeceras por lotes, toda la lógica está en Rust y la base sirve para Outlook | Contraseña de aplicación con acceso amplio; sin filtros permanentes en Gmail |
| B. App nueva con la API de Gmail | Permisos más limitados y filtros permanentes | Unos 300 correos por minuto; cada usuario crea un proyecto de Google o hay que verificar la app |
| C. Fork de Velo | Cliente completo desde el principio | 3.000 líneas de Rust frente a 42.000 de TypeScript, último año por defecto, sin cambios en su rama principal desde el 11 de marzo de 2026 |

Se eligió A. Se pueden reutilizar partes sueltas de [Velo](https://github.com/avihaymenahem/velo) (Apache-2.0) y seguir las ideas de seguridad de [Hush](https://github.com/justlinuxnoob/hush) (MIT).

## 3. Etapas

Cada etapa termina en una aplicación que se puede usar. Las etapas 2 y 3 tendrán su propio diseño detallado; aquí se fija solo su alcance.

1. **Limpieza (este diseño).** Cuentas de Gmail, remitentes, papelera en bloque, bajas y lectura básica.
2. **Orden.** Filtros, bloqueo de remitentes y etiquetas con IA.
3. **Cliente completo.** Responder, enviar, adjuntos y Outlook.

## 4. Etapa 1: qué hace

### 4.1 Pantalla principal

```
┌──────────────────────────────────────────────────────────────────────────┐
│ [Todo] [Hoy] [1 día] [3 días] [1 semana]  62 % ▓▓▓░  [⟳ Actualizar] [⚙]  │
├──────────────────────────────────────┬───────────────────────────────────┤
│ Agrupar: (•) Remitente ( ) Dominio   │ Tienda Ejemplo · 812 correos      │
│ Orden: [Cantidad ▾]                  │ [A la papelera ▾]  [Darse de baja]│
│                                      │                                   │
│ ☑ Tienda Ejemplo    812   95 MB  baja│ ☑ Rebajas de invierno     26 dic  │
│ ☐ Red Social        640   41 MB  baja│ ☑ Solo hoy: 2x1           24 dic  │
│ ☐ Mi Banco          203   12 MB  ⚠   │ ☐ Tu pedido 1234 ⚠        20 dic  │
│ ☐ Ana Pérez          58    9 MB      │ ☑ Novedades               19 dic  │
├──────────────────────────────────────┴───────────────────────────────────┤
│ 812 correos irán a la papelera en 8 s                         [Deshacer] │
└──────────────────────────────────────────────────────────────────────────┘
```

- La lista muestra nombre, dirección, cantidad, no leídos, tamaño, fecha del último correo y si admite baja.
- Se puede seleccionar uno o varios remitentes, y dentro de cada uno, correos sueltos.
- "Todas" une las cuentas. Un remitente presente en varias aparece una vez, con el desglose por cuenta.
- **[propuesta]** Se agrupa por dirección exacta. La vista por dominio une, por ejemplo, `news@tienda.com` y `ofertas@tienda.com`. Los dominios de correo personal, como `gmail.com`, nunca se unen.
- Cada dominio con más de una dirección se despliega para verlas como subgrupos (`alertas@tienda.com`, `info@tienda.com`). Se marcan, protegen y borran por separado. Marcar el dominio equivale a marcar todas; quitar una deja las demás.
- **[propuesta]** Cuenta todo el correo, también el archivado, con un interruptor "Solo recibidos". No incluye spam, papelera, borradores ni enviados.
- Un remitente, un dominio o una dirección de un dominio se puede fijar: sale primero con cualquier orden. Fijar no protege.
- Las cuentas se añaden, reconectan, quitan y eligen en "Ajustes". Si solo se ve una de varias, la barra superior lo indica.
- "Actualizar" muestra que está trabajando, la hora de la última vez que terminó y el motivo si falla.
- La lista de correos de un grupo se filtra por palabras del asunto o el remitente: los que las contienen todas o, con "No contiene", justo los demás. Con filtro, "A la papelera" manda solo lo encontrado; lo aplica el almacén. El texto de los correos no se busca, porque no se guarda. "Marcar todos" abarca la lista entera, también lo no cargado, y deja fuera los destacados.
- Lo que se puede mandar a la papelera también se puede etiquetar, con una etiqueta existente o una nueva, que se crea en Gmail. Etiquetar no mueve ni borra: alcanza también a destacados y protegidos, y repetirlo no duplica nada. Los nombres de sistema (`\Trash`, `[Gmail]/…`) se rechazan, porque moverían el correo. Grust no guarda ni muestra las etiquetas de cada correo.
- Los correos abiertos salen con fondo sombreado y texto atenuado; los que están sin abrir, en negrita y con un punto. Es la marca de leído de Gmail, así que coincide en los dos sitios. La misma selección que se etiqueta se puede marcar como abierta o no abierta en Gmail; tampoco mueve ni borra. Marcar como no abierto el correo que se está leyendo vuelve a la lista.
- Las categorías de Gmail (Principal, Promociones, Social, Notificaciones, Foros) limitan las dos listas y todas las acciones, en los periodos y en todo el correo, con cualquier agrupación. Sin remitente elegido, la derecha lista los correos de todos. Gmail no las da como etiquetas: se piden con `X-GM-RAW "category:…"` en cada sincronización, y lo que no está en ninguna es Principal. Lo aún no clasificado solo sale en "Todas". Si Gmail rechaza la consulta, se sincroniza sin categorías.
- Las pestañas de periodo muestran lo recibido que sigue en Recibidos, leído o no, agrupado igual: "Hoy" desde la medianoche local; "1 día", "3 días" y "1 semana", las últimas 24, 72 y 168 horas. Ese inicio avanza solo, sin quitar lo marcado que siga dentro. Sin remitente elegido, la derecha lista los correos de todos. Sus acciones de papelera llevan el límite de fecha en la propia selección, que aplica el almacén: nunca alcanzan correos anteriores.
- La lista aparece y crece mientras se analiza el buzón, empezando por los correos más nuevos.

### 4.2 Añadir una cuenta

1. El usuario escribe su dirección de Gmail.
2. Grust explica cómo crear una [contraseña de aplicación](https://support.google.com/accounts/answer/185833) y abre la página de Google. Requiere verificación en dos pasos.
3. El usuario pega la contraseña. Grust prueba la conexión antes de guardarla.
4. Empieza el análisis.

Algunas cuentas de empresa no permiten contraseñas de aplicación. En ese caso Grust lo dice con claridad. Quitar una cuenta borra su contraseña del llavero y todos sus datos locales; no toca nada en Gmail.

### 4.3 Mandar a la papelera

- Opciones: todos, todos menos los últimos N, o los anteriores a una fecha.
- La confirmación muestra remitentes, cuentas y número exacto de correos.
- Al confirmar se guarda la lista exacta de correos. Los que lleguen después no se incluyen.
- **[propuesta]** Hay 10 segundos para deshacer. Hasta que pasan, no se envía nada a Gmail.
- **[propuesta]** Los correos destacados se excluyen salvo que el usuario los marque.
- Los correos van a la papelera de Gmail, que los conserva 30 días. Grust nunca borra de forma definitiva.

### 4.4 Darse de baja

| El correo ofrece | Qué hace Grust |
|---|---|
| Baja con un clic ([RFC 8058](https://www.rfc-editor.org/rfc/rfc8058)) y firma DKIM válida según Gmail | Envía la petición directamente |
| Solo un enlace, o un clic sin firma válida | Muestra el dominio y abre el navegador si el usuario acepta |
| Solo una dirección de correo | Lo indica. El envío automático llega en la etapa 3 |
| Nada | No ofrece baja |

- Antes de enviar, Grust muestra qué remitentes y a qué dominios contactará.
- Se puede combinar con mandar a la papelera lo antiguo.
- El resultado queda anotado como "solicitada", no como "conseguida", porque depende del remitente.
- Con varias cuentas, la baja se pide por separado en cada una.

### 4.5 Protecciones

- Los remitentes con asuntos que parecen recibos, facturas, pedidos o códigos llevan un aviso ⚠. Esos correos se conservan salvo que se marque una casilla aparte. La detección cubre español e inglés.
- El usuario puede **proteger** un remitente. Mientras lo esté, ninguna acción en bloque lo afecta.
- Nada aparece preseleccionado.

### 4.6 Lectura básica

- Al abrir un correo se descarga, se muestra y se marca como leído.
- Las imágenes remotas están bloqueadas, porque suelen servir para rastrear. Un botón las carga en ese correo.
- Los enlaces se abren en el navegador del sistema.
- Los adjuntos se listan con nombre y tamaño. Descargarlos llega en la etapa 3.

## 5. Arquitectura

Toda la lógica está en Rust. La interfaz solo pinta datos y envía órdenes. **[propuesta]** La interfaz usa Svelte con TypeScript, por ser ligera.

```
ui/ (Svelte)  ──órdenes y eventos──  src-tauri/  ──  engine
                                                       ├── store    (SQLite)
                                                       ├── mail     (IMAP)
                                                       ├── content  (HTML seguro)
                                                       ├── unsub    (bajas)
                                                       └── secrets  (llavero)
                     todos dependen de  core  (tipos, interfaces y reglas)
```

| Módulo | Responsabilidad | No hace |
|---|---|---|
| `core` | Tipos, interfaces, agrupación, normalización de direcciones y detección de recibos | Entrada ni salida |
| `store` | Esquema, migraciones y consultas SQLite | Red |
| `mail` | Conexión IMAP, análisis, novedades, mover a la papelera, marcar como leído y descargar | Guardar datos |
| `content` | Interpretar el correo y limpiar su HTML | Red |
| `unsub` | Leer cabeceras de baja y enviar la petición segura | Decidir a quién |
| `secrets` | Guardar, leer y borrar contraseñas en el llavero | Registrar secretos |
| `engine` | Coordinar sincronización, cola de operaciones y eventos | Hablar IMAP o SQL directamente |
| `src-tauri` | Exponer `engine` a la interfaz | Lógica propia |

Cada módulo se usa mediante una interfaz definida en `core`, con una versión simulada para pruebas. Así se puede trabajar en todos a la vez.

Bibliotecas previstas: `tauri` 2, `tokio`, `async-imap`, `mail-parser`, `ammonia`, `rusqlite`, `reqwest`, `keyring`. El constructor puede cambiar una si justifica el motivo.

### 5.1 Datos locales

SQLite, en la carpeta de datos de la aplicación.

| Tabla | Contenido |
|---|---|
| `accounts` | Dirección, servidor, estado y carpeta "Todos" y "Papelera" detectadas |
| `sync_state` | `UIDVALIDITY`, UID más alto y más bajo analizados, y última sincronización |
| `messages` | Cuenta, UID, ID de Gmail, remitente, dominio, asunto, fecha, tamaño, leído, destacado, en recibidos y cabeceras de baja |
| `bodies` | Contenido de los correos abiertos |
| `operations` | Acciones pendientes, en curso, terminadas o fallidas |
| `operation_items` | Correos exactos de cada acción y su resultado |
| `unsubscribes` | Cuenta, remitente, método, fecha y resultado |
| `protected_senders` | Remitentes protegidos |

- Se guardan las cabeceras de todos los correos y el contenido solo de los abiertos.
- **[propuesta]** `bodies` tiene un límite de 500 MB. Al superarlo se borran los menos usados.
- La base no va cifrada; la protege el cifrado de disco del sistema. La documentación lo dirá.
- La contraseña nunca se guarda en SQLite, en archivos ni en registros.

### 5.2 Sincronización con Gmail

1. Conectar a `imap.gmail.com:993` con TLS.
2. Localizar las carpetas por sus atributos `\All` y `\Trash`, no por su nombre, que cambia con el idioma. Si `\All` no aparece, explicar cómo activarla en los ajustes IMAP de Gmail.
3. Leer por lotes, de más nuevo a más viejo, sin marcar nada como leído. Por correo se piden UID, `X-GM-MSGID`, `X-GM-LABELS`, estado, fecha, tamaño y las cabeceras `From`, `Subject`, `Date`, `List-Unsubscribe`, `List-Unsubscribe-Post`, `List-Id` y `Authentication-Results`.
4. Guardar cada lote y su avance en la misma transacción, para poder continuar tras un cierre.
5. **[propuesta]** Buscar novedades al abrir, cada 5 minutos y a petición. También se detectan los correos que desaparecieron y los cambios de estado.

Reglas:

- **[propuesta]** Como máximo dos conexiones por cuenta: una para sincronizar y otra para acciones y lectura.
- Si cambia `UIDVALIDITY`, los UID guardados dejan de valer. Se cancelan las operaciones pendientes, se avisa y se vuelve a analizar.
- `Authentication-Results` solo se cree si la añadió Google.

### 5.3 Cola de operaciones

Cada acción pasa por: `en espera` (10 s) → `en curso` → `terminada`, `parcial` o `fallida`. Deshacer solo existe en `en espera`.

- Se mueve a `\Trash` con `UID MOVE`, en lotes, y se anota cada lote confirmado.
- Tras un corte, antes de reintentar se comprueba qué correos siguen en su sitio.
- Está prohibido usar `EXPUNGE` o la marca `\Deleted`. Si el servidor no admite `MOVE`, la operación falla con un mensaje.
- Los correos en espera se ocultan de la lista y vuelven si se deshace o falla.
- Si la app se cierra durante la espera, la operación queda en pausa y se pregunta al volver a abrir.
- Los protegidos y destacados se comprueban al crear la operación y otra vez justo antes de ejecutarla.

### 5.4 Contrato con la interfaz

Órdenes: `add_account`, `reconnect_account`, `list_accounts`, `remove_account`, `sync_now`, `list_senders`, `list_messages`, `open_message`, `load_remote_images`, `preview_trash`, `confirm_trash`, `undo_operation`, `resume_operation`, `list_operations`, `preview_unsubscribe`, `confirm_unsubscribe`, `set_sender_protected`, `open_external`.

Eventos: `sync_progress`, `senders_changed`, `operation_changed`, `account_status_changed`.

`preview_*` devuelve un identificador con la lista ya congelada. `confirm_*` solo acepta ese identificador, de modo que se ejecuta exactamente lo que se mostró. Las listas se piden por páginas. Los errores llevan un código estable y un texto para el usuario.

## 6. Seguridad y privacidad

- Grust solo se conecta a Gmail, a los dominios de baja confirmados y a las imágenes que el usuario pida.
- La interfaz no tiene acceso a la red. Rust hace las conexiones, también las de las imágenes remotas.
- El HTML se limpia en Rust y se muestra en un marco aislado, sin scripts ni formularios.
- Las peticiones de baja usan solo HTTPS, sin cookies, sin seguir redirecciones y con tiempo límite. Se rechazan direcciones de red local, y la IP comprobada es la misma a la que se conecta.
- Los asuntos, nombres y enlaces se tratan siempre como texto no fiable.
- Los registros no incluyen asuntos, direcciones completas ni contraseñas.
- En Linux sin llavero disponible, se pide la contraseña en cada inicio. Nunca se guarda en texto plano.

## 7. Errores

| Situación | Comportamiento |
|---|---|
| Contraseña rechazada o revocada | La cuenta pasa a "Reconectar"; lo local sigue visible |
| Sin conexión | Se muestra lo guardado y las operaciones esperan |
| Demasiadas conexiones o límite de Gmail | Esperas crecientes entre reintentos |
| Corte durante el análisis | Continúa donde quedó |
| Operación parcial | Indica cuántos correos se movieron y permite reintentar el resto |
| Falla una cuenta | Las demás siguen funcionando |
| Correo con formato inválido | Se cuenta igual, bajo "Remitente desconocido" si hace falta |

## 8. Pruebas y criterios de aceptación

Las pruebas automáticas usan un servidor IMAP simulado y nunca una cuenta real. La interfaz se prueba con un `engine` simulado. La prueba con Gmail real la hace el usuario, que escribe su contraseña directamente en la app. Ningún agente la recibe.

La etapa 1 está lista cuando:

1. Se pueden añadir dos cuentas de Gmail y ver sus remitentes juntos o por separado.
2. Las cantidades coinciden con Gmail en una muestra de cinco remitentes.
3. Los correos enviados a la papelera son exactamente los confirmados, y aparecen en la papelera de Gmail.
4. Deshacer durante la espera no cambia nada en Gmail.
5. Un corte a mitad del análisis o de una operación no pierde, duplica ni mueve correos de más.
6. Una baja con un clic envía la petición correcta, y se rechazan redirecciones y direcciones locales.
7. Con 50.000 correos, la lista de remitentes responde en menos de 200 ms.
8. La búsqueda de `EXPUNGE` y `\Deleted` en el código de producción no da resultados.
9. Se generan instaladores para macOS, Windows y Linux.

**Riesgo por medir:** se espera analizar 20.000 correos en menos de 3 minutos, pero es una estimación. Se medirá con una cuenta real en cuanto funcione `mail`. Si supera los 10 minutos, se revisa la estrategia antes de seguir.

## 9. Alcance de las etapas siguientes

### Etapa 2: filtros e IA

**Hecho en esta etapa: reglas, bloqueo, archivar, sugerencias y contadores**

- **Regla.** Condiciones: remitentes (direcciones, o dominios con sus subdominios; basta con uno) y texto que el asunto o el remitente contienen o no contienen. Si hay las dos, se cumplen las dos. Una regla solo con «no contiene», sin remitentes, se rechaza: alcanzaría a casi todo.
- **Acción.** O bien mandar a la papelera, o bien organizar: etiquetar, archivar y marcar como abierto, en cualquier combinación. Vale para todas las cuentas.
- **Papelera automática.** Nunca se lleva destacados ni protegidos. Por defecto conserva lo que parece un recibo, pedido o código; se puede desactivar en cada regla. No se admite un dominio personal entero (`gmail.com`). Pasa por la misma cola que el borrado manual, con su plazo para deshacer.
- **Bloquear** a un remitente es crear una regla de papelera con él, y mandar también lo que ya hay si se deja marcado. Se desbloquea borrando la regla.
- **Cuándo.** Al final de cada sincronización, con Grust abierto, y solo sobre los correos llegados desde la anterior. Lo que llega con Grust cerrado se mira al abrirlo. El primer análisis de una cuenta no aplica reglas. Cada correo se mira una vez: cambiar una regla no afecta a lo ya mirado.
- **Correos que ya están.** Al guardar una regla se ve a cuántos afectaría, con ejemplos, y se elige si aplicarla también a ellos.
- **Rescates.** Grust recuerda el identificador de Gmail de lo que mandó a la papelera. Si el usuario lo saca de ahí, ninguna regla vuelve a tocarlo.
- **Fallos.** Un corte repite la regla en la siguiente sincronización; etiquetar, archivar y marcar se pueden repetir. Si Gmail rechaza la etiqueta, la regla se salta y el correo se sincroniza igual.
- **Archivar** quita `\Inbox` con `X-GM-LABELS`; el correo sigue en Todos. Se puede deshacer desde el aviso.
- **Sugerencias.** Filtro de la lista de remitentes: al menos 5 correos y 9 de cada 10 sin abrir, sin fijados ni protegidos. No usa IA ni borra nada: solo enseña a quién mirar.
- **Contadores.** Cada pestaña y cada categoría enseña cuántos correos se verían al pulsarla, con los demás filtros como están.

**Pendiente**

- Reglas por remitente, dominio o asunto, con acciones de etiquetar, archivar, marcar como leído o mandar a la papelera. Muestran una vista previa antes de activarse.
- Funcionan mientras Grust está abierto. Para filtros permanentes en Gmail se añadirá, de forma opcional, el inicio de sesión de Google.
- Bloquear a un remitente será una regla más.
- La IA clasifica **remitentes**, no cada correo, lo que reduce mucho el coste. Recibe nombre, dirección, cantidad y algunos asuntos, nunca el contenido.
- La IA solo etiqueta y sugiere. No puede borrar, archivar ni dar de baja. Un correo malicioso podría, como mucho, provocar una etiqueta equivocada.
- Se activa por cuenta y antes muestra qué se enviará y a quién.
- Proveedores: servicios compatibles con OpenAI (incluye modelos locales con Ollama), Claude con clave de API y el [plan de ChatGPT del usuario](https://developers.openai.com/siwc/token-sharing-open-source) para apps de código abierto. [Anthropic no permite](https://code.claude.com/docs/en/legal-and-compliance) ofrecer el inicio de sesión de Claude en apps de terceros.

### Etapa 3: cliente completo

Responder, reenviar, redactar, descargar adjuntos, bajas por correo y cuentas de Outlook, que necesitan su propio inicio de sesión.

## 10. Publicación

- **[propuesta]** Licencia Apache-2.0, la misma de Velo, para simplificar la reutilización. Todo código copiado conserva su aviso y se anota en `THIRD_PARTY.md`.
- Interfaz en inglés por defecto; el español se elige en los ajustes o en la bienvenida y se recuerda.
- En macOS hará falta una cuenta de desarrollador de Apple para evitar el aviso de seguridad al instalar. No afecta al uso personal.

## 11. Reparto entre 9 agentes

Primero se prepara una base común. Sin ella, nueve agentes inventarían nueve formas distintas de conectarse. El agente principal la hace solo: repositorio, instalación de Rust, módulos vacíos, `core` con tipos e interfaces, versiones simuladas y contrato con la interfaz.

Después trabajan los nueve en paralelo, cada uno en su copia del repositorio y solo en sus archivos.

| # | Modelo | Trabajo | Archivos |
|---|---|---|---|
| 1 | GPT-6.2 Sol | IMAP y servidor simulado | `crates/mail` |
| 2 | GPT-6.2 Sol | Sincronización y cola de operaciones | `crates/engine` |
| 3 | GPT-6.2 Sol | Bajas seguras | `crates/unsub` |
| 4 | Sonnet 5.6 | Lista de remitentes, orden, búsqueda y selección | `ui/src/senders` |
| 5 | Sonnet 5.6 | Cuentas, diálogo de bajas y barra de operaciones | `ui/src/accounts`, `ui/src/unsubscribe`, `ui/src/operations` |
| 6 | Sonnet 5.6 | Lista de correos, lector y diálogo de papelera | `ui/src/messages` |
| 7 | Grok 4.7 | SQLite y prueba con 50.000 correos | `crates/store` |
| 8 | Grok 4.7 | Interpretación y limpieza del HTML | `crates/content` |
| 9 | Grok 4.7 | Llavero, instaladores y pruebas automáticas en los tres sistemas | `crates/secrets`, `.github` |

El reparto pone la lógica con más riesgo en Sol, la interfaz en Sonnet y los módulos más delimitados en Grok. Es un criterio inicial, no el resultado de una comparación.

- Un agente que necesite cambiar `core` lo pide al agente principal; no lo cambia por su cuenta.
- El agente principal revisa e integra cada parte, conecta `src-tauri` y ejecuta todas las pruebas.
- `engine`, `unsub` y `content` reciben además la revisión de un modelo distinto al que los escribió, porque ahí un error borra correo o abre un agujero de seguridad.
- Las etapas 2 y 3 se repartirán cuando tengan su diseño.
