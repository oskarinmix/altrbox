<script lang="ts">
  import type { Account } from "../lib/api";
  import { errorText } from "../lib/format";
  import { useSession } from "../lib/session.svelte";

  interface Props {
    /** Con cuenta, reconecta; sin ella, añade una nueva. */
    account?: Account;
    busy?: boolean;
    ondone?: () => void;
    oncancel?: () => void;
  }
  let { account, busy = $bindable(false), ondone, oncancel }: Props = $props();
  const session = useSession();
  const id = $props.id();
  let email = $state("");
  let password = $state("");
  let failure = $state<string | null>(null);
  let persists = $state(true);
  session.backend.passwordsPersist().then((value) => (persists = value), () => {});

  const open = (event: MouseEvent) => {
    event.preventDefault();
    const url = (event.currentTarget as HTMLAnchorElement).href;
    session.backend.openExternal(url).catch((error) => (failure = errorText(error)));
  };

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    failure = null;
    try {
      if (account) await session.backend.reconnectAccount(account.id, password);
      else await session.backend.addAccount(email.trim(), password);
      password = "";
      await session.reloadAccounts();
      email = "";
      busy = false;
      ondone?.();
    } catch (error) {
      failure = errorText(error);
    } finally {
      password = "";
      busy = false;
    }
  }
</script>

<p>
  Grust entra en Gmail con una <strong>contraseña de aplicación</strong>, distinta de la de tu cuenta.
</p>
<ol>
  <li>Activa la verificación en dos pasos en Google. Sin ella no se puede crear.</li>
  <li>
    <a href="https://myaccount.google.com/apppasswords" onclick={open}>Crear la contraseña de aplicación</a>
  </li>
  <li>Cópiala y pégala aquí.</li>
</ol>
<p class="muted">
  Algunas cuentas de empresa o de centros de estudio no lo permiten.
  <a href="https://support.google.com/accounts/answer/185833" onclick={open}>Ayuda de Google</a>
</p>

<form onsubmit={submit}>
  {#if account}
    <p>Cuenta: <strong>{account.email}</strong></p>
  {:else}
    <label for="{id}-email">Dirección de Gmail</label>
    <input
      id="{id}-email" type="email" required autocomplete="email" spellcheck="false" data-focus
      bind:value={email} readonly={busy}
    />
  {/if}
  <label for="{id}-password">Contraseña de aplicación</label>
  <input
    id="{id}-password" type="password" required autocomplete="off" spellcheck="false"
    data-focus={account ? true : undefined} bind:value={password} readonly={busy}
  />
  <p class="muted">
    {#if persists}
      Se guarda en el llavero del sistema, no en los archivos de Grust.
    {:else}
      Este equipo no tiene un llavero disponible: Grust no la guarda y la pedirá en cada inicio.
    {/if}
    Puedes revocarla en Google cuando quieras.
  </p>
  {#if failure}<p class="error" role="alert">{failure}</p>{/if}
  <div class="actions">
    {#if oncancel}<button type="button" onclick={oncancel} disabled={busy}>Cancelar</button>{/if}
    <button type="submit" class="primary" disabled={busy}>{busy ? "Conectando…" : "Conectar"}</button>
  </div>
</form>

<style>
  form { display: grid; gap: 6px; }
  form p { margin: 4px 0; }
  ol { padding-left: 20px; }
  a { color: var(--accent); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
</style>
