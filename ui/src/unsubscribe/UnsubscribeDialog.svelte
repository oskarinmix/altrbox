<script lang="ts">
  import { onMount, tick } from "svelte";
  import Modal from "../accounts/Modal.svelte";
  import type { GroupBy, UnsubscribePreview, UnsubscribeResult } from "../lib/api";
  import { errorText } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";

  interface Props {
    accountIds: number[] | null;
    groupBy: GroupBy;
    keys: string[];
    /** Lo que se ofrece mandar a la papelera es solo lo del periodo que se ve. */
    recent?: boolean;
    /** `alsoTrash`: el usuario quiere además mandar lo antiguo a la papelera. */
    onclose: (alsoTrash: boolean) => void;
  }
  let { accountIds, groupBy, keys, recent = false, onclose }: Props = $props();
  const session = useSession();

  type Item = UnsubscribePreview["items"][number];
  let preview = $state<UnsubscribePreview | null>(null);
  let results = $state<UnsubscribeResult[] | null>(null);
  let sending = $state(false);
  let failure = $state<string | null>(null);
  let dismiss = $state<HTMLButtonElement>();

  const sections = $derived(
    (
      [
        ["oneClick", t("Altrbox will send the request to:", "Altrbox enviará la petición a:"), ""],
        ["browser", t("In your browser:", "En tu navegador:"), t("Nothing is sent: you can open each page.", "No se envía nada: podrás abrir cada página.")],
        ["mail", t("By email only:", "Solo por correo:"), t("Altrbox does not send this request yet.", "Altrbox todavía no envía esta petición.")],
        ["none", t("No way to unsubscribe:", "Sin forma de baja:"), ""],
      ] as const
    )
      .map(([type, title, hint]) => ({
        type, title, hint,
        items: preview?.items.filter((i) => i.method.type === type) ?? [],
      }))
      .filter((s) => s.items.length > 0),
  );
  const count = (type: string) => sections.find((s) => s.type === type)?.items.length ?? 0;
  const nobody = $derived(preview !== null && preview.items.every((i) => i.method.type === "none"));

  /** Dos cuentas pueden recibir la misma página: basta un botón. */
  const shown = $derived(
    (results ?? []).filter((result, index, all) => {
      const { outcome, address } = result;
      if (outcome.type !== "openBrowser") return true;
      return index === all.findIndex(
        (r) => r.address === address && r.outcome.type === "openBrowser" && r.outcome.url === outcome.url,
      );
    }),
  );

  const email = (accountId: number) => session.accounts.find((a) => a.id === accountId)?.email;
  const nameOf = (accountId: number, address: string) =>
    preview?.items.find((i) => i.accountId === accountId && i.address === address)?.name || address;
  const target = ({ method }: Item) =>
    method.type === "mail" ? method.address : method.type === "none" ? "" : method.domain;

  async function load() {
    preview = null;
    try {
      preview = await session.backend.previewUnsubscribe(accountIds, groupBy, keys);
    } catch (error) {
      failure = errorText(error);
    }
  }

  function retry() {
    failure = null;
    load();
  }

  async function confirm() {
    if (!preview || sending) return;
    sending = true;
    failure = null;
    try {
      results = await session.backend.confirmUnsubscribe(preview.previewId);
    } catch (error) {
      failure = errorText(error);
      // La vista previa pudo gastarse: se muestra una nueva antes de repetir.
      await load();
    } finally {
      sending = false;
    }
    await tick();
    dismiss?.focus();
  }

  async function open(url: string) {
    failure = null;
    try {
      await session.backend.openExternal(url);
    } catch (error) {
      failure = errorText(error);
    }
  }

  onMount(() => void load());
</script>

<Modal title={results ? t("Unsubscribe result", "Resultado de la baja") : t("Unsubscribe", "Darse de baja")} onclose={() => onclose(false)} busy={sending}>
  {#if failure}<p class="error" role="alert">{failure}</p>{/if}

  <div aria-live="polite">
    {#if results}
      <ul>
        {#each shown as { accountId, address, outcome }}
          <li>
            <strong>{nameOf(accountId, address)}</strong>
            <span class="muted">{address} · {email(accountId)}</span>
            {#if outcome.type === "requested"}
              <span>{t("Requested. It is up to the sender to stop.", "Baja solicitada. Depende del remitente que dejen de llegar.")}</span>
            {:else if outcome.type === "openBrowser"}
              <span>{t("Finish unsubscribing at", "Termina la baja en")} <strong>{outcome.domain}</strong>.</span>
              <button aria-label={t(`Open the page of ${nameOf(accountId, address)}`, `Abrir página de ${nameOf(accountId, address)}`)} onclick={() => open(outcome.url)}>
                {t("Open page", "Abrir página")}
              </button>
            {:else if outcome.type === "needsMail"}
              <span>{t(`Not requested: you must write to ${outcome.address}. Altrbox does not send it yet.`, `Sin solicitar: se pide escribiendo a ${outcome.address}. Altrbox todavía no lo envía.`)}</span>
            {:else}
              <span class="error">{t("The request failed.", "No se pudo solicitar.")} {errorText(outcome)}</span>
            {/if}
          </li>
        {/each}
      </ul>
      <p class="muted">{t("If you move old emails to trash, you will see which ones first.", "Si mandas lo antiguo a la papelera, antes verás qué correos son.")}</p>
    {:else if sending}
      <p>{t("Sending the request…", "Pidiendo la baja…")}</p>
    {:else if !preview}
      {#if !failure}<p class="muted">{t("Looking for ways to unsubscribe…", "Buscando cómo darse de baja…")}</p>{/if}
    {:else if nobody}
      <p>{t("None of these senders lets you unsubscribe.", "Ninguno de estos remitentes ofrece baja.")}</p>
    {:else}
      {#each sections as section (section.type)}
        <section aria-label={section.title}>
          <h3>{section.title}</h3>
          {#if section.hint}<p class="muted">{section.hint}</p>{/if}
          <ul>
            {#each section.items as item}
              <li>
                <strong>{item.name || item.address}</strong>
                <span class="muted">{item.address} · {email(item.accountId)}</span>
                {#if target(item)}<span>{target(item)}</span>{/if}
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    {/if}
  </div>

  <div class="buttons">
    {#if !results && !preview && failure}<button onclick={retry}>{t("Retry", "Reintentar")}</button>{/if}
    <button data-focus bind:this={dismiss} disabled={sending} onclick={() => onclose(false)}>
      {results || nobody ? t("Close", "Cerrar") : t("Cancel", "Cancelar")}
    </button>
    {#if results}
      <button class="primary" onclick={() => onclose(true)}>{recent ? t("Also move the recent emails to trash", "Mandar también lo reciente a la papelera") : t("Also move old emails to trash", "Mandar también lo antiguo a la papelera")}</button>
    {:else if count("oneClick") + count("browser") > 0}
      <button class="primary" disabled={sending} onclick={confirm}>
        {count("oneClick") > 0 ? t("Unsubscribe", "Pedir la baja") : t("Continue", "Continuar")}
      </button>
    {/if}
  </div>
</Modal>

<style>
  h3 { margin: 12px 0 4px; font-size: 1rem; }
  section p { margin: 0 0 4px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: grid; justify-items: start; gap: 2px; padding: 8px 0; border-top: 1px solid var(--border); overflow-wrap: anywhere; }
  .buttons { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 12px; }
</style>
