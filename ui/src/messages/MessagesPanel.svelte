<script lang="ts">
  import { tick, untrack } from "svelte";
  import Logo from "../brand/Logo.svelte";
  import type { AppError, GroupBy, MailScope, MessageRow, MessageSearch, MessageSelection } from "../lib/api";
  import { categoryName, errorText, formatCount, formatDate, formatTime, periodTitle } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { useSession, type SenderEntry } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";
  import RuleDialog from "../rules/RuleDialog.svelte";
  import UnsubscribeDialog from "../unsubscribe/UnsubscribeDialog.svelte";
  import LabelDialog from "./LabelDialog.svelte";
  import Reader from "./Reader.svelte";
  import TrashDialog from "./TrashDialog.svelte";

  const PAGE = 100;
  const session = useSession();

  let rows = $state.raw<MessageRow[]>([]);
  let total = $state(0);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  /** What is typed, and what already applies to the list. */
  let term = $state("");
  let search = $state("");
  /** Inverted: those without the typed text. */
  let exclude = $state(false);
  /** A new object each time the search changes. */
  const filter = $derived<MessageSearch | null>(search ? { text: search, exclude } : null);
  /** Some may be beyond what is loaded in `rows`. */
  const checked = session.picked;
  let pickingAll = $state(false);
  let reading = $state.raw<MessageRow | null>(null);
  let scroller = $state<HTMLDivElement>();
  let latest = 0;
  let shown: string | null = null;
  let filtered: MessageSearch | null = null;

  let trash = $state.raw<MessageSelection | null>(null);
  let labeling = $state.raw<{ chosen: MessageSelection; count: number } | null>(null);
  let busy = $state(false);
  /** `undo`: reverts what the notice says. */
  type Notice = { text: string; failed?: boolean; undo?: () => void };
  let notice = $state.raw<Notice | null>(null);
  let ruling = $state.raw<{ senders: string[]; search: MessageSearch | null; block: boolean } | null>(null);
  let unsubscribe = $state.raw<(MailScope & { groupBy: GroupBy; keys: string[] }) | null>(null);

  /** With no sender chosen, periods and categories show everyone's (`null`). */
  const source = $derived.by(() => {
    if (!session.focused) return session.period || session.category ? { key: null, groupBy: session.groupBy } : undefined;
    const { groupBy, keys } = session.sendersOf([session.focused]);
    return { key: keys[0]!, groupBy };
  });
  const everyone = $derived(source?.key === null);
  /** Changes only when it becomes another list, not on refresh. */
  const view = $derived(
    source === undefined ? null : JSON.stringify([source.key, everyone || source.groupBy, session.view]),
  );
  /** With a filter, everything refers to the visible list, not the selected senders, until an email is checked. */
  const filtering = $derived(source !== undefined && filter !== null);
  /** The typed result is not shown yet: the action would hit other emails. */
  const settling = $derived(term.trim() !== search || (filtering && loading && rows.length === 0));
  const chosen = $derived(
    session.selected.length > 0 && !filtering ? session.selected : session.focused ? [session.focused] : [],
  );
  const chosenCount = $derived(chosen.reduce((sum, group) => sum + group.count, 0));
  /** The buttons act on everything checked on both sides. */
  const marking = $derived(checked.size > 0 || (session.selected.length > 0 && !filtering));
  const unsubscribable = $derived(chosen.filter((group) => group.canUnsubscribe));

  /** Emails the buttons affect: the open one, the selected, the matches or the senders'. */
  const affected = $derived(
    reading ? 1 : checked.size > 0 ? session.markedCount : chosen.length === 0 || settling ? 0 : filtering ? total : chosenCount,
  );

  /** For rules: the chosen senders, or those of the chosen emails. Not the unknown one. */
  const ruleSenders = $derived.by(() => {
    const keys = chosen.length > 0
      ? [...session.sendersOf(chosen).keys, ...(session.selected.length > 0 && !filtering && !reading ? checked.values() : [])]
      : reading ? [reading.address] : [...checked.values()];
    return [...new Set(keys.filter(Boolean))];
  });

  /** A domain with several addresses, or one of them, is not told apart by name. */
  const nameOf = (entry: SenderEntry) =>
    (entry.parent === undefined && entry.subgroups.length === 0 && entry.name) || entry.key || t("Unknown sender", "Remitente desconocido");
  const emails = (n: number) => `${formatCount(n)} ${n === 1 ? t("email", "correo") : t("emails", "correos")}`;
  /** What is shown without choosing a sender. */
  const place = $derived(
    [session.period && periodTitle(session.period), session.category && categoryName(session.category)].filter(Boolean).join(" · "),
  );
  const title = $derived.by(() => {
    const senders = session.selected.length;
    if (senders > 0 && marking) {
      const loose = checked.size === 0 ? "" : ` + ${formatCount(checked.size)} ${checked.size === 1 ? t("single email", "correo suelto") : t("single emails", "correos sueltos")}`;
      return `${formatCount(senders)} ${senders === 1 ? t("sender", "remitente") : t("senders", "remitentes")}${loose} · ${emails(session.markedCount)}`;
    }
    return session.focused ? nameOf(session.focused) : place;
  });

  /** The time if it is from today. */
  const formatRecent = (date: number) => (date >= new Date().setHours(0, 0, 0, 0) / 1000 ? formatTime(date) : formatDate(date));
  const subject = (row: MessageRow) => row.subject || t("(no subject)", "(sin asunto)");

  const query = (offset: number) => ({
    ...session.scope, ...source!, search: filter, offset, limit: PAGE,
  });
  const merge = (current: MessageRow[], next: MessageRow[]) => {
    const ids = new Set(current.map((row) => row.id));
    return [...current, ...next.filter((row) => !ids.has(row.id))];
  };

  /** The whole list, including what is not loaded on screen yet. */
  async function everything(): Promise<MessageRow[]> {
    let all: MessageRow[] = [];
    let offset = 0;
    let count = 0;
    do {
      const page = await session.backend.listMessages({ ...query(offset), limit: 100_000 });
      all = merge(all, page.messages);
      offset += page.messages.length;
      count = page.total;
      if (page.messages.length === 0) break;
    } while (offset < count);
    return all;
  }

  /** Not the starred ones: those selected one by one are sent even if starred. */
  async function markAll() {
    const [list, wanted] = [view, filter];
    pickingAll = true;
    failure = null;
    try {
      const all = rows.length < total ? await everything() : rows;
      if (list !== view || wanted !== filter) return;
      session.pick(all.filter((row) => !row.flagged));
      session.starred = all.filter((row) => row.flagged && !checked.has(row.id)).length;
    } catch (error) {
      if (list === view && wanted === filter) failure = errorText(error);
    } finally {
      pickingAll = false;
    }
  }

  /** Requests the already loaded pages again. */
  async function reload() {
    const mine = ++latest;
    const loaded = Math.max(rows.length, PAGE);
    const previousTotal = total;
    loading = true;
    failure = null;
    try {
      let next: MessageRow[] = [];
      let offset = 0;
      let count = 0;
      let wanted = loaded;
      do {
        const page = await session.backend.listMessages(query(offset));
        if (mine !== latest) return;
        next = merge(next, page.messages);
        offset += page.messages.length;
        count = page.total;
        // New emails push the others down.
        if (previousTotal > 0) wanted = loaded + Math.max(0, count - previousTotal);
        if (page.messages.length === 0) break;
      } while (offset < Math.min(wanted, count));
      rows = next;
      total = count;
      let present = new Set(next.map((row) => row.id));
      // There may be selections beyond what is loaded.
      if (next.length < count && [...checked.keys()].some((id) => !present.has(id))) {
        present = new Set((await everything()).map((row) => row.id));
        if (mine !== latest) return;
      }
      for (const id of checked.keys()) if (!present.has(id)) checked.delete(id);
    } catch (error) {
      if (mine !== latest) return;
      failure = errorText(error);
    }
    loading = false;
  }

  async function more() {
    if (loading || rows.length >= total) return;
    const mine = ++latest;
    loading = true;
    failure = null;
    try {
      const page = await session.backend.listMessages(query(rows.length));
      if (mine !== latest) return;
      rows = merge(rows, page.messages);
      total = page.total;
    } catch (error) {
      if (mine !== latest) return;
      failure = errorText(error);
    }
    loading = false;
  }

  $effect(() => {
    const current = view;
    const wanted = filter;
    void session.revision;
    untrack(() => {
      const moved = current !== shown;
      if (moved || wanted !== filtered) {
        shown = current;
        filtered = wanted;
        // The filter belongs to the list it was typed in.
        if (moved) {
          term = search = "";
          exclude = false;
          filtered = null;
        }
        rows = [];
        total = 0;
        session.unpick();
        reading = null;
        if (scroller) scroller.scrollTop = 0;
      }
      if (current !== null) return void reload();
      latest++;
      loading = false;
      failure = null;
    });
  });

  $effect(() => {
    const value = term.trim();
    if (value === untrack(() => search)) return;
    const timer = setTimeout(() => (search = value), 200);
    return () => clearTimeout(timer);
  });

  function onscroll() {
    const box = scroller!;
    if (!failure && box.scrollHeight - box.scrollTop - box.clientHeight < 200 && box.scrollTop > 0) void more();
  }

  function target(): MessageSelection {
    // With an email open the action applies only to it.
    if (reading) return { ...session.scope, search: null, target: { type: "messages", ids: [reading.id] } };
    if (marking) return session.marks;
    return { ...session.scope, search: filter, target: { type: "senders", ...session.sendersOf(chosen), picked: [] } };
  }

  /** `work` returns the final notice. Repeating any of these actions has no new effect. */
  async function run(progress: string, work: () => Promise<string | Notice>, explain: (error: unknown) => string) {
    busy = true;
    notice = { text: progress };
    try {
      const done = await work();
      notice = typeof done === "string" ? { text: done } : done;
    } catch (error) {
      notice = { text: explain(error), failed: true };
    }
    busy = false;
  }

  function archive() {
    const chosen = target();
    const open = reading;
    return run(
      t("Archiving…", "Archivando…"),
      async () => {
        const ids = await session.backend.setInInbox(chosen, false);
        if (open && reading === open) await closeReader();
        if (ids.length === 0) return t("Those emails were already archived.", "Esos correos ya estaban archivados.");
        const one = ids.length === 1;
        return {
          text: t(`${emails(ids.length)} archived.`, `${emails(ids.length)} ${one ? "archivado" : "archivados"}.`),
          undo: () => unarchive(ids),
        };
      },
      (error) => `${errorText(error)} ${t("Some emails may already be archived; you can repeat it safely.", "Puede que algunos correos ya estén archivados; puedes repetirlo sin problema.")}`,
    );
  }

  /** By id and without the view's limits, which no longer include them. */
  async function unarchive(ids: number[]) {
    busy = true;
    notice = { text: t("Undoing…", "Deshaciendo…") };
    try {
      await session.backend.setInInbox(
        { accountIds: null, inboxOnly: false, category: null, since: null, search: null, target: { type: "messages", ids } },
        true,
      );
      notice = { text: t("Undone. Back in your inbox.", "Deshecho. Vuelven a Recibidos.") };
    } catch (error) {
      notice = { text: errorText(error), failed: true, undo: () => unarchive(ids) };
    }
    busy = false;
  }

  function ruleClosed(done?: string) {
    const blocked = ruling!.block;
    ruling = null;
    if (!done) return;
    notice = { text: done };
    // Blocked mail leaves the list: selections are useless now.
    if (blocked) {
      if (!filtering) session.selected = [];
      session.unpick();
      reading = null;
    }
  }

  function addLabel(label: string) {
    const { chosen } = labeling!;
    labeling = null;
    return run(
      t(`Adding “${label}”…`, `Añadiendo «${label}»…`),
      async () => {
        const count = await session.backend.addLabel(chosen, label);
        return t(`“${label}” added to ${emails(count)}.`, `«${label}» añadida a ${emails(count)}.`);
      },
      (error) => (error as Partial<AppError>).code === "invalid_input"
        ? t(`Gmail does not allow “${label}” as a label name.`, `Gmail no admite «${label}» como nombre de etiqueta.`)
        : `${errorText(error)} ${t("Some emails may already have the label; you can repeat it safely.", "Puede que algunos correos ya tengan la etiqueta; puedes repetirlo sin problema.")}`,
    );
  }

  function setSeen(seen: boolean) {
    const chosen = target();
    const open = reading;
    return run(
      seen ? t("Marking as opened…", "Marcando como abiertos…") : t("Marking as not opened…", "Marcando como no abiertos…"),
      async () => {
        const count = await session.backend.setSeen(chosen, seen);
        // An email on screen cannot stay not opened.
        if (open && reading === open) await closeReader();
        const one = count === 1;
        return seen
          ? t(`${emails(count)} marked as opened.`, `${emails(count)} ${one ? "marcado como abierto" : "marcados como abiertos"}.`)
          : t(`${emails(count)} marked as not opened.`, `${emails(count)} ${one ? "marcado como no abierto" : "marcados como no abiertos"}.`);
      },
      (error) => `${errorText(error)} ${t("Some emails may already be marked; you can repeat it safely.", "Puede que algunos correos ya estén marcados; puedes repetirlo sin problema.")}`,
    );
  }

  function trashDone() {
    trash = null;
    if (reading) {
      checked.delete(reading.id);
      reading = null;
      return;
    }
    if (marking) session.selected = [];
    session.unpick();
  }

  function unsubscribeClosed(alsoTrash: boolean) {
    const { groupBy, keys, ...scope } = unsubscribe!;
    unsubscribe = null;
    if (alsoTrash) trash = { ...scope, search: null, target: { type: "senders", groupBy, keys, picked: [] } };
  }

  async function closeReader() {
    const id = reading?.id;
    reading = null;
    await tick();
    scroller?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus({ preventScroll: true });
  }
</script>

{#snippet status()}
  {#if notice}
    <p class="notice">
      <span role={notice.failed ? "alert" : "status"} class={{ error: notice.failed }}>{notice.text}</span>
      {#if !busy}
        <span class="notice-actions">
          {#if notice.undo}<button onclick={notice.undo}>{t("Undo", "Deshacer")}</button>{/if}
          <button class="icon" onclick={() => (notice = null)} aria-label={t("Dismiss", "Ocultar aviso")}><Icon name="close" /></button>
        </span>
      {/if}
    </p>
  {/if}
{/snippet}

{#if chosen.length === 0 && !source}
  <div class="empty muted">
    {@render status()}
    <span class="mark"><Logo kind="symbol" variant="mono" decorative width={72} /></span>
    <p>{t("Choose a sender to see their emails, or select several to act on all of them at once.", "Elige un remitente para ver sus correos, o marca varios para actuar sobre todos a la vez.")}</p>
  </div>
{:else}
  <div class="panel">
    <header>
      <div>
        <h2>{title}</h2>
        {#if filtering}
          <p class="muted num" role="status">
            {#if !settling}{formatCount(total)} {total === 1 ? t("found", "encontrado") : t("found", "encontrados")}{:else}{t("Searching…", "Buscando…")}{/if}
          </p>
        {:else if chosen.length === 0}
          <p class="muted num">{emails(total)} {session.period || session.inboxOnly ? t("in your inbox", "en Recibidos") : ""}</p>
        {:else if session.selected.length === 0}
          <p class="muted num">{emails(chosenCount)}</p>
        {:else if session.focused}
          <p class="muted">{t("In the list:", "En la lista:")} {nameOf(session.focused)}</p>
        {/if}
        {#if session.focused && place}
          <button class="all" onclick={() => (session.focused = null)}><Icon name={session.period ? "calendar" : "mail"} /> {t(`Show all: ${place}`, `Ver todo: ${place}`)}</button>
        {/if}
      </div>
      <div class={["actions", { filtering }]}>
        <button class="danger" onclick={() => (trash = target())} disabled={affected === 0}>
          <Icon name="trash" />
          {reading ? t("Move this one to trash", "Mandar este a la papelera") : checked.size > 0 ? t(`Move ${formatCount(session.markedCount)} to trash`, `Mandar ${formatCount(session.markedCount)} a la papelera`) : filtering ? t("Move matches to trash", "Mandar lo encontrado a la papelera") : t("Move to trash", "A la papelera")}
        </button>
        <button onclick={() => (labeling = { chosen: target(), count: affected })} disabled={affected === 0 || busy}>
          <Icon name="tag" /> {t("Label", "Etiquetar")}
        </button>
        <button onclick={archive} title={t("Archive", "Archivar")} disabled={affected === 0 || busy}>
          <Icon name="archive" /> <span class="word">{t("Archive", "Archivar")}</span>
        </button>
        {#if ruleSenders.length > 0 || filtering}
          <button onclick={() => (ruling = { senders: ruleSenders, search: reading ? null : filter, block: false })} disabled={settling}>
            <Icon name="bolt" /> {t("Rule", "Regla")}
          </button>
        {/if}
        {#if ruleSenders.length > 0}
          <button onclick={() => (ruling = { senders: ruleSenders, search: reading ? null : filter, block: true })} disabled={settling}>
            <Icon name="block" /> {t("Block", "Bloquear")}
          </button>
        {/if}
        {#if !reading}
          <button onclick={() => setSeen(true)} disabled={affected === 0 || busy} aria-label={t("Mark as opened", "Marcar como abiertos")} title={t("Mark as opened", "Marcar como abiertos")}><Icon name="mailOpen" /></button>
        {/if}
        <button onclick={() => setSeen(false)} disabled={affected === 0 || busy} aria-label={t("Mark as not opened", "Marcar como no abiertos")} title={t("Mark as not opened", "Marcar como no abiertos")}><Icon name="mail" /></button>
        {#if unsubscribable.length > 0}
          <button onclick={() => (unsubscribe = { ...session.scope, ...session.sendersOf(unsubscribable) })} title={t("Unsubscribe", "Darse de baja")}>
            <Icon name="mailOff" /> <span class="word">{t("Unsubscribe", "Darse de baja")}</span>
          </button>
        {/if}
      </div>
      {@render status()}
      {#if source && !reading}
        <div class="find">
          <select bind:value={exclude} aria-label={t("How to search", "Cómo buscar")}>
            <option value={false}>{t("Contains", "Contiene")}</option>
            <option value={true}>{t("Does not contain", "No contiene")}</option>
          </select>
          <span class="search">
            <Icon name="search" />
            <input type="search" bind:value={term} placeholder={t("Search by subject or sender", "Buscar por asunto o remitente")} aria-label={t("Search these emails", "Buscar en estos correos")} />
          </span>
          <button onclick={markAll} disabled={pickingAll || settling || total === 0}>
            <Icon name="check" /> {filtering ? t("Select all matches", "Marcar todo lo encontrado") : t("Select all", "Marcar todos")}
          </button>
          {#if checked.size > 0}
            <button onclick={() => session.unpick()}><Icon name="close" /> {t("Unselect", "Desmarcar")}</button>
          {/if}
          {#if session.starred > 0}
            <span class="muted num" role="note">{t(`${formatCount(session.starred)} starred left out`, `${formatCount(session.starred)} ${session.starred === 1 ? "destacado" : "destacados"} sin marcar`)}</span>
          {/if}
        </div>
      {/if}
    </header>

    <div class="body">
      <!-- The list stays mounted under the reader to keep the position. -->
      <div class="scroller" bind:this={scroller} {onscroll} inert={reading !== null}>
        {#if !source}
          <p class="state muted">{t("Click a sender to see their emails.", "Pulsa un remitente para ver sus correos.")}</p>
        {:else}
          <ul aria-label={everyone ? t(`Emails: ${place}`, `Correos: ${place}`) : t("Emails from this sender", "Correos del remitente")}>
            {#each rows as row (row.id)}
              <li class={{ read: row.seen, selected: checked.has(row.id) }}>
                <input
                  type="checkbox"
                  aria-label={t(`Select “${subject(row)}”`, `Marcar «${subject(row)}»`)}
                  checked={checked.has(row.id)}
                  onchange={(event) => (event.currentTarget.checked ? session.pick([row]) : checked.delete(row.id))}
                />
                <button data-id={row.id} onclick={() => (reading = row)}>
                  {#if row.seen}<span class="dot"></span>{:else}<span class="dot new" role="img" aria-label={t("Not opened", "Sin abrir")} title={t("Not opened", "Sin abrir")}></span>{/if}
                  {#if everyone}<span class="from">{row.name || row.address || t("Unknown sender", "Remitente desconocido")}</span>{/if}
                  <span class={["subject", { unread: !row.seen }]}>{subject(row)}</span>
                  {#if row.transactional}<span class="warning" role="img" aria-label={t("Looks like a receipt, order or code", "Parece un recibo, pedido o código")} title={t("Looks like a receipt, order or code", "Parece un recibo, pedido o código")}><Icon name="warning" size={14} /></span>{/if}
                  {#if row.flagged}<span class="warning" role="img" aria-label={t("Starred", "Destacado")} title={t("Starred", "Destacado")}><Icon name="star" size={14} filled /></span>{/if}
                  <span class="date muted num">{session.period ? formatRecent(row.date) : formatDate(row.date)}</span>
                </button>
              </li>
            {/each}
          </ul>
          {#if failure}
            <div class="state">
              <p class="error" role="alert">{failure}</p>
              <button onclick={reload}>{t("Retry", "Reintentar")}</button>
            </div>
          {:else if loading}
            <p class="state muted">{t("Loading…", "Cargando…")}</p>
          {:else if rows.length === 0}
            <p class="state muted">
              {filtering ? t("No email matches your search.", "Ningún correo coincide con la búsqueda.") : everyone ? (session.category ? t("Nothing here in this category.", "No hay nada en esta categoría.") : t("Nothing from this period is left in your inbox.", "No queda nada de este periodo en Recibidos.")) : t("No emails left from this sender.", "No quedan correos de este remitente.")}
            </p>
          {:else if rows.length < total}
            <p class="state"><button onclick={more}>{t("Load more", "Cargar más")}</button></p>
          {/if}
        {/if}
      </div>
      {#if reading}
        <div class="reader">
          {#key reading.id}
            <Reader backend={session.backend} message={reading} onback={closeReader} />
          {/key}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if trash}
  <TrashDialog
    backend={session.backend}
    accounts={session.accounts}
    {...trash}
    onclose={() => (trash = null)}
    ondone={trashDone}
  />
{/if}
{#if labeling}
  <LabelDialog
    backend={session.backend}
    accountIds={labeling.chosen.accountIds}
    count={labeling.count}
    onclose={() => (labeling = null)}
    onpick={addLabel}
  />
{/if}
{#if ruling}
  <RuleDialog backend={session.backend} {...ruling} onclose={ruleClosed} />
{/if}
{#if unsubscribe}
  <UnsubscribeDialog
    accountIds={unsubscribe.accountIds}
    groupBy={unsubscribe.groupBy}
    keys={unsubscribe.keys}
    recent={unsubscribe.since !== null}
    onclose={unsubscribeClosed}
  />
{/if}

<style>
  .panel { container-type: inline-size; display: flex; flex-direction: column; height: 100%; }
  .empty { text-wrap: balance; display: grid; place-content: center; justify-items: center; height: 100%; padding: 24px; text-align: center; }
  .mark { opacity: 0.3; }
  header { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--border); }
  .find { display: flex; flex: 1 0 100%; flex-wrap: wrap; align-items: center; gap: 8px; }
  .find .search { flex: 1 1 200px; }
  h2 { margin: 0; font-size: 16px; overflow-wrap: anywhere; }
  header p { margin: 0; }
  .all { margin-top: 4px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  /* In a narrow panel, pack them so they stay within two rows. */
  @container (max-width: 560px) {
    .actions { gap: 6px; }
    .actions button { padding-inline: 8px; gap: 4px; }
    .actions button[aria-label] { padding-inline: 0; width: 32px; }
    /* "Move matches…" is long: these keep only their icon, without losing the name. */
    .filtering .word { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  }
  .notice { display: flex; flex: 1 0 100%; align-items: center; justify-content: space-between; gap: 8px; }
  .notice-actions { display: flex; gap: 8px; }
  .empty .notice { justify-self: stretch; margin: 0 0 16px; text-align: left; }
  .body { position: relative; flex: 1; min-height: 0; }
  .scroller { height: 100%; overflow: auto; }
  .reader { position: absolute; inset: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; gap: 4px; padding-left: 12px; min-height: var(--row); background: var(--surface); border-bottom: 1px solid var(--border); }
  li.read { background: var(--read); color: var(--muted); }
  li.selected { background: var(--selected); box-shadow: inset 3px 0 0 var(--accent); }
  .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; }
  .dot.new { background: var(--accent); }
  li button { display: flex; flex: 1; min-width: 0; gap: 8px; align-items: center; min-height: var(--row); background: none; border: 0; text-align: left; }
  .from { flex: none; width: 150px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .subject { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .unread { font-weight: 700; }
  .date { white-space: nowrap; }
  .state { margin: 0; padding: 12px; }
</style>
