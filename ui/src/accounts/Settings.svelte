<script lang="ts">
  import { tick } from "svelte";
  import type { Account } from "../lib/api";
  import { errorText } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";
  import RulesSection from "../rules/RulesSection.svelte";
  import AccountForm from "./AccountForm.svelte";
  import LanguageSelect from "./LanguageSelect.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    /** Se abre directamente para reconectar esta cuenta. */
    reconnect?: Account | null;
    onclose: () => void;
  }
  let { reconnect = null, onclose }: Props = $props();
  const session = useSession();

  type View = { type: "list" | "add" } | { type: "reconnect" | "remove"; account: Account };
  // Solo cuenta el valor con el que se abre.
  // svelte-ignore state_referenced_locally
  let view = $state<View>(reconnect ? { type: "reconnect", account: reconnect } : { type: "list" });
  const removing = $derived(view.type === "remove" ? view.account : null);
  let busy = $state(false);
  let failure = $state<string | null>(null);
  let content = $state<HTMLDivElement>();

  const titles = $derived({
    list: t("Settings", "Ajustes"),
    add: t("Add account", "Añadir cuenta"),
    reconnect: t("Reconnect account", "Reconectar cuenta"),
    remove: t("Remove account", "Quitar cuenta"),
  });

  async function show(next: View) {
    view = next;
    failure = null;
    await tick();
    content?.querySelector<HTMLElement>("[data-focus]")?.focus();
  }
  const list = () => show({ type: "list" });

  async function remove(account: Account) {
    busy = true;
    failure = null;
    try {
      await session.backend.removeAccount(account.id);
      session.clearSelection();
      await session.reloadAccounts();
      busy = false;
      // Sin cuentas se vuelve a la pantalla de bienvenida.
      if (session.accounts.length > 0) await list();
      else onclose();
    } catch (error) {
      failure = errorText(error);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={titles[view.type]} {onclose} {busy}>
  <div bind:this={content}>
    {#if view.type === "add"}
      <AccountForm bind:busy ondone={list} oncancel={list} />
    {:else if view.type === "reconnect"}
      <AccountForm account={view.account} bind:busy ondone={list} oncancel={list} />
    {:else if removing}
      <p>
        {t("This computer will forget the password and data of", "Se borran de este equipo la contraseña y los datos de")}
        <strong>{removing.email}</strong>.
        <strong>{t("Nothing changes in Gmail", "En Gmail no se toca nada")}</strong>{t(": your mail stays there.", ": tus correos siguen ahí.")}
      </p>
      {#if failure}<p class="error" role="alert">{failure}</p>{/if}
      <div class="buttons">
        <button data-focus onclick={list} disabled={busy}>{t("Cancel", "Cancelar")}</button>
        <button class="danger" onclick={() => remove(removing)} disabled={busy}>{t("Remove from Altrbox", "Quitar de Altrbox")}</button>
      </div>
    {:else}
      <h3>{t("Accounts", "Cuentas")}</h3>
      <ul aria-label={t("Accounts", "Cuentas")}>
        {#each session.accounts as account (account.id)}
          <li>
            <Icon name="mail" size={20} />
            <span class="who">
              <span class="email">{account.email}</span>
              {#if account.status === "ok"}
                <span class="muted small">{t("Connected", "Conectada")}</span>
              {:else}
                <span class="warning small">{t("Gmail no longer accepts its password", "Gmail ya no acepta su contraseña")}</span>
              {/if}
            </span>
            {#if account.status !== "ok"}
              <button onclick={() => show({ type: "reconnect", account })} aria-label={t(`Reconnect ${account.email}`, `Reconectar ${account.email}`)}>
                {t("Reconnect", "Reconectar")}
              </button>
            {/if}
            <button
              class="icon" onclick={() => show({ type: "remove", account })}
              title={t("Remove account", "Quitar cuenta")} aria-label={t(`Remove ${account.email}`, `Quitar ${account.email}`)}
            ><Icon name="trash" /></button>
          </li>
        {/each}
      </ul>
      <button onclick={() => show({ type: "add" })}><Icon name="plus" /> {t("Add account", "Añadir cuenta")}</button>

      <RulesSection />

      <h3>{t("Display", "Vista")}</h3>
      <LanguageSelect />
      {#if session.accounts.length > 1}
        <label class="filter">
          {t("Show mail from", "Ver el correo de")}
          <select bind:value={session.accountId} onchange={() => session.clearSelection()}>
            <option value={null}>{t("All accounts", "Todas las cuentas")}</option>
            {#each session.accounts as account (account.id)}
              <option value={account.id}>{account.email}</option>
            {/each}
          </select>
        </label>
      {/if}
      <div class="buttons"><button class="primary" data-focus onclick={onclose}>{t("Done", "Listo")}</button></div>
    {/if}
  </div>
</Modal>

<style>
  h3 { margin: 0 0 4px; font-size: 13px; color: var(--muted); font-weight: 600; }
  ul { list-style: none; margin: 0 0 12px; padding: 0; }
  li { display: flex; align-items: center; gap: 10px; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .who { display: flex; flex-direction: column; flex: 1; min-width: 0; }
  .email { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small { font-size: 12px; }
  .filter { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 8px; }
  ul + :global(button) { margin-bottom: 0; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
</style>
