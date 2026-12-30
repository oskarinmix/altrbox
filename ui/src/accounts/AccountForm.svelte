<script lang="ts">
  import type { Account } from "../lib/api";
  import { errorText } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";

  interface Props {
    /** With an account it reconnects; without one it adds a new one. */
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
  {t("Altrbox signs in to Gmail with an", "Altrbox entra en Gmail con una")}
  <strong>{t("app password", "contraseña de aplicación")}</strong>{t(", not your account password.", ", distinta de la de tu cuenta.")}
</p>
<ol>
  <li>{t("Turn on 2-Step Verification in Google. You cannot create one without it.", "Activa la verificación en dos pasos en Google. Sin ella no se puede crear.")}</li>
  <li>
    <a href="https://myaccount.google.com/apppasswords" onclick={open}>{t("Create the app password", "Crear la contraseña de aplicación")}</a>
  </li>
  <li>{t("Copy it and paste it here.", "Cópiala y pégala aquí.")}</li>
</ol>
<p class="muted">
  {t("Some work and school accounts do not allow it.", "Algunas cuentas de empresa o de centros de estudio no lo permiten.")}
  <a href="https://support.google.com/accounts/answer/185833" onclick={open}>{t("Google help", "Ayuda de Google")}</a>
</p>

<form onsubmit={submit}>
  {#if account}
    <p>{t("Account:", "Cuenta:")} <strong>{account.email}</strong></p>
  {:else}
    <label for="{id}-email">{t("Gmail address", "Dirección de Gmail")}</label>
    <input
      id="{id}-email" type="email" required autocomplete="email" spellcheck="false" data-focus
      bind:value={email} readonly={busy}
    />
  {/if}
  <label for="{id}-password">{t("App password", "Contraseña de aplicación")}</label>
  <input
    id="{id}-password" type="password" required autocomplete="off" spellcheck="false"
    data-focus={account ? true : undefined} bind:value={password} readonly={busy}
  />
  <p class="muted">
    {#if persists}
      {t("It is stored in the system keychain, not in Altrbox files.", "Se guarda en el llavero del sistema, no en los archivos de Altrbox.")}
    {:else}
      {t("This computer has no keychain available: Altrbox does not save it and will ask for it every time it starts.", "Este equipo no tiene un llavero disponible: Altrbox no la guarda y la pedirá en cada inicio.")}
    {/if}
    {t("You can revoke it in Google at any time.", "Puedes revocarla en Google cuando quieras.")}
  </p>
  {#if failure}<p class="error" role="alert">{failure}</p>{/if}
  <div class="actions">
    {#if oncancel}<button type="button" onclick={oncancel} disabled={busy}>{t("Cancel", "Cancelar")}</button>{/if}
    <button type="submit" class="primary" disabled={busy}>{busy ? t("Connecting…", "Conectando…") : t("Connect", "Conectar")}</button>
  </div>
</form>

<style>
  form { display: grid; gap: 6px; }
  form p { margin: 4px 0; }
  ol { padding-left: 20px; }
  a { color: var(--accent); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
</style>
