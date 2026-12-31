<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { Account, AppError, Backend, Category, MessageSearch, TrashPreview, TrashScope, TrashSelection, TrashTarget } from "../lib/api";
  import { categoryName, errorText, formatCount, formatDate, formatSize, formatTime } from "../lib/format";
  import { t } from "../lib/locale.svelte";

  type Target =
    | Pick<Extract<TrashTarget, { type: "senders" }>, "type" | "groupBy" | "keys" | "picked">
    | Extract<TrashTarget, { type: "messages" }>;
  interface Props {
    backend: Backend;
    accounts: Account[];
    accountIds: number[] | null;
    inboxOnly: boolean;
    /** With a category, only its emails are sent. */
    category: Category | null;
    /** With a date, only those received since then are sent. */
    since: number | null;
    /** With a filter, only what was found is sent. */
    search: MessageSearch | null;
    target: Target;
    onclose: () => void;
    /** The operation was created. */
    ondone: () => void;
  }
  let { backend, accounts, accountIds, inboxOnly, category, since, search, target, onclose, ondone }: Props = $props();

  let scopeType = $state<TrashScope["type"]>("all");
  let keep = $state<number | null>(10);
  let before = $state("");
  let includeFlagged = $state(false);
  let accept = $state(false);
  let confirming = $state(false);
  let notice = $state<string | null>(null);
  let failure = $state<string | null>(null);
  /** Preview together with the selection that produced it. */
  let saved = $state.raw<{ selection: TrashSelection; preview: TrashPreview } | null>(null);
  let dialog: HTMLDialogElement;
  let cancel: HTMLButtonElement;
  let latest = 0;

  const scope = $derived.by((): TrashScope | null => {
    if (scopeType === "all") return { type: "all" };
    if (scopeType === "keepLatest")
      return keep !== null && Number.isInteger(keep) && keep >= 0 ? { type: "keepLatest", count: keep } : null;
    const [year, month, day] = before.split("-").map(Number);
    if (!year || !month || !day) return null;
    return { type: "olderThan", date: new Date(year, month - 1, day).getTime() / 1000 };
  });
  const selection = $derived.by((): TrashSelection | null => {
    if (target.type === "messages") return { accountIds, inboxOnly, category, since, search, target };
    return scope && { accountIds, inboxOnly, category, since, search, target: { ...target, scope, includeFlagged } };
  });
  // Only the preview of what is chosen now is valid.
  const preview = $derived(saved && saved.selection === selection ? saved.preview : null);
  /** What will be sent: those that look like receipts go only if their box is checked. */
  const total = $derived(preview ? preview.total - (accept ? 0 : preview.transactional) : 0);
  const size = $derived(preview ? preview.sizeBytes - (accept ? 0 : preview.transactionalSizeBytes) : 0);
  const allowed = $derived(preview !== null && !confirming && total > 0);
  const byAccount = $derived.by(() => {
    const senders = (preview?.senders ?? [])
      .map((s) => ({ ...s, count: s.count - (accept ? 0 : s.transactional) }))
      .filter((s) => s.count > 0);
    return [...new Set(senders.map((s) => s.accountId))].map((id) => ({
      email: accounts.find((a) => a.id === id)?.email ?? `${t("Account", "Cuenta")} ${id}`,
      senders: senders.filter((s) => s.accountId === id),
    }));
  });

  const plural = (n: number, one: string, many: string) => `${formatCount(n)} ${n === 1 ? one : many}`;

  async function request(wanted: TrashSelection | null) {
    const mine = ++latest;
    saved = null;
    accept = false;
    failure = null;
    if (!wanted) return;
    try {
      const answer = await backend.previewTrash(wanted);
      if (mine === latest) saved = { selection: wanted, preview: answer };
    } catch (error) {
      if (mine === latest) failure = errorText(error);
    }
  }

  $effect(() => {
    const wanted = selection;
    untrack(() => void request(wanted));
  });

  async function confirm() {
    if (!allowed || !preview) return;
    confirming = true;
    notice = null;
    try {
      await backend.confirmTrash(preview.previewId, accept);
      ondone();
      return;
    } catch (error) {
      if ((error as Partial<AppError>).code === "preview_expired") {
        notice = t("The preview expired. Check the new one before confirming.", "La vista previa caducó. Revisa la nueva antes de confirmar.");
        void request(selection);
      } else notice = errorText(error);
    }
    confirming = false;
  }

  function dismiss(event?: Event) {
    event?.preventDefault();
    if (!confirming) onclose();
  }

  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    cancel.focus();
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  });
</script>

<dialog bind:this={dialog} aria-labelledby="trash-title" oncancel={dismiss} onclose={() => dismiss()}>
  <h2 id="trash-title">{t("Move to trash", "Mandar a la papelera")}</h2>
  <p class="muted">{t("Gmail keeps trash for 30 days.", "Gmail conserva la papelera 30 días.")}</p>

  {#if target.type === "senders"}
    {#if since !== null}<p>{t(`Only emails received since ${formatDate(since)}, ${formatTime(since)} that are still in your inbox. Older mail is not touched.`, `Solo los correos recibidos desde el ${formatDate(since)} a las ${formatTime(since)} que siguen en Recibidos. Lo anterior no se toca.`)}</p>{/if}
    {#if category}<p>{t(`Only emails in ${categoryName(category)}.`, `Solo los correos de ${categoryName(category)}.`)}</p>{/if}
    {#if search}
      <p>
        {search.exclude
          ? t(`Only those without “${search.text}” in the subject or sender. The ones that have it are not touched.`, `Solo los que no llevan «${search.text}» en el asunto o el remitente. Los que lo llevan no se tocan.`)
          : t(`Only those containing “${search.text}”. The rest of the group is not touched.`, `Solo los que contienen «${search.text}». El resto del grupo no se toca.`)}
      </p>
    {/if}
    <fieldset disabled={confirming}>
      <legend>{t("Which emails", "Qué correos")}</legend>
      <label><input type="radio" value="all" bind:group={scopeType} /> {t("All", "Todos")}</label>
      <div>
        <label>
          <input type="radio" value="keepLatest" bind:group={scopeType} />
          {target.groupBy === "domain"
            ? t("All except the most recent of each domain", "Todos menos los más recientes de cada dominio")
            : t("All except the most recent of each sender", "Todos menos los más recientes de cada remitente")}
        </label>
        {#if scopeType === "keepLatest"}
          <input type="number" min="0" step="1" aria-label={t("How many to keep", "Cuántos conservar")} bind:value={keep} />
        {/if}
      </div>
      {#if since === null}
        <div>
          <label><input type="radio" value="olderThan" bind:group={scopeType} /> {t("Older than a date", "Anteriores a una fecha")}</label>
          {#if scopeType === "olderThan"}
            <input type="date" aria-label={t("Cutoff date", "Fecha límite")} bind:value={before} />
          {/if}
        </div>
      {/if}
      <label><input type="checkbox" bind:checked={includeFlagged} /> {t("Include starred", "Incluir destacados")}</label>
    </fieldset>
    {#if target.picked.length > 0}
      <p>{t(`Plus ${plural(target.picked.length, "email", "emails")} you ticked one by one, whatever you choose above.`, `Más ${plural(target.picked.length, "correo que marcaste suelto", "correos que marcaste sueltos")}, elijas lo que elijas arriba.`)}</p>
    {/if}
  {/if}

  <div aria-live="polite">
    {#if notice}<p class="error">{notice}</p>{/if}
    {#if preview}
      <p><strong class="num">Total: {plural(total, t("email", "correo"), t("emails", "correos"))}</strong> · <span class="num">{formatSize(size)}</span></p>
      <p class="muted">
        {t(
          `Excluded: ${formatCount(preview.skippedFlagged)} starred and ${formatCount(preview.skippedProtected)} from protected senders.`,
          `Se excluyen ${plural(preview.skippedFlagged, "destacado", "destacados")} y ${formatCount(preview.skippedProtected)} de remitentes protegidos.`,
        )}
      </p>
    {:else if failure}
      <p class="error">{failure}</p>
      <button onclick={() => request(selection)}>{t("Retry", "Reintentar")}</button>
    {:else if selection}
      <p class="muted">{t("Calculating…", "Calculando…")}</p>
    {:else}
      <p class="muted">{scopeType === "olderThan" ? t("Choose a date.", "Elige una fecha.") : t("Enter how many to keep.", "Escribe cuántos conservar.")}</p>
    {/if}
  </div>

  {#if preview}
    <div class="breakdown">
      {#each byAccount as account (account.email)}
        <h3>{account.email}</h3>
        <ul>
          {#each account.senders as sender (sender.address)}
            <li>
              <span>
                {sender.name ?? ""}
                {sender.address ? `<${sender.address}>` : t("Unknown sender", "Remitente desconocido")}
              </span>
              <span class="num">{formatCount(sender.count)}</span>
            </li>
          {/each}
        </ul>
      {/each}
    </div>
    {#if preview.transactional > 0}
      <label class="warning">
        <input type="checkbox" bind:checked={accept} disabled={confirming} />
        ⚠ {t(
          `Also include ${plural(preview.transactional, "email that looks", "emails that look")} like receipts, orders or codes. They are kept unless you tick this box.`,
          `Incluir también ${plural(preview.transactional, "correo que parece", "correos que parecen")} recibos, pedidos o códigos. Si no marcas esta casilla, se conservan.`,
        )}
      </label>
    {/if}
  {/if}

  <div class="actions">
    <button bind:this={cancel} disabled={confirming} onclick={() => dismiss()}>{t("Cancel", "Cancelar")}</button>
    <button class="danger" disabled={!allowed} onclick={confirm}>
      {preview ? t(`Move ${formatCount(total)} to trash`, `Mandar ${formatCount(total)} a la papelera`) : t("Move to trash", "Mandar a la papelera")}
    </button>
  </div>
</dialog>

<style>
  dialog {
    width: min(520px, 90vw); max-height: 85vh; padding: 20px; color: var(--text);
    background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-lg);
  }
  dialog[open] { display: flex; flex-direction: column; gap: 8px; }
  dialog::backdrop { background: rgb(0 0 0 / 0.4); }
  h2, h3, p, ul { margin: 0; }
  h2 { font-size: 18px; }
  h3 { font-size: 14px; margin-top: 8px; }
  fieldset { display: grid; gap: 6px; border: 1px solid var(--border); border-radius: var(--radius); }
  input[type="number"] { width: 100px; }
  .breakdown { overflow: auto; min-height: 60px; }
  ul { list-style: none; padding: 0; }
  li { display: flex; justify-content: space-between; gap: 12px; overflow-wrap: anywhere; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
