<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { MessageSelection, SenderGroup, SenderQuery, SenderSort } from "../lib/api";
  import { categories, categoryName, errorText, formatCount } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { useSession, type SenderEntry } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";
  import TrashDialog from "../messages/TrashDialog.svelte";
  import SenderRow from "./SenderRow.svelte";

  const PAGE = 100;
  /** Row height; must match the one in `SenderRow`. */
  const ROW = 48;
  const OVERSCAN = 6;
  /** Rows before the end at which the next page is requested. */
  const NEAR = 20;
  /** Assumed height until the real one is known. */
  const HEIGHT = 600;

  const session = useSession();

  let term = $state("");
  let search = $state("");
  let sort = $state<SenderSort>("count");
  let descending = $state(true);
  /** Only those rarely opened. */
  let suggested = $state(false);
  let trash = $state.raw<MessageSelection | null>(null);

  let groups = $state.raw<SenderGroup[]>([]);
  let totalGroups = $state(0);
  let totalMessages = $state(0);
  /** The current view's query has an answer. */
  let loaded = $state(false);
  let failure = $state<string | null>(null);

  let viewport = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let height = $state(HEIGHT);

  /** Only the response to the request with the current number applies. */
  let sequence = 0;
  let running: "query" | "more" | "refresh" | null = null;
  /** The mailbox changed and it has not been requested again yet. */
  let stale = false;

  /** Domains with their addresses showing. */
  const expanded = new SvelteSet<string>();
  /** List rows: each group and, if expanded, its addresses. */
  const entries = $derived(groups.flatMap((g): SenderEntry[] => (expanded.has(g.key) ? [g, ...nested(g)] : [g])));

  const marked = $derived(new Set(session.selected.map((g) => g.key)));
  const count = $derived(Math.ceil(height / ROW) + 2 * OVERSCAN);
  const first = $derived(
    Math.max(0, Math.min(Math.floor(scrollTop / ROW) - OVERSCAN, entries.length - count)),
  );
  const visible = $derived(entries.slice(first, first + count));
  const nearEnd = $derived(first + count >= entries.length - NEAR);

  const request = (offset: number, limit = PAGE, text = search): SenderQuery => ({
    ...session.scope,
    groupBy: session.groupBy,
    search: text || null,
    suggested,
    sort,
    descending,
    offset,
    limit,
  });

  /** Drops duplicates: the mailbox can shift between two pages. */
  const unique = <T extends SenderGroup>(list: T[]) => [...new Map(list.map((g) => [g.key, g])).values()];

  function nested(group: SenderGroup): SenderEntry[] {
    return group.subgroups.map((child) => ({ ...child, parent: group.key }));
  }

  async function load(kind: "query" | "more" | "refresh") {
    // A replaced request leaves its refresh pending.
    if (running === "refresh") stale = true;
    if (kind === "refresh") stale = false;
    const current = ++sequence;
    running = kind;
    failure = null;
    try {
      const pages = kind === "refresh" ? Math.max(1, Math.ceil(groups.length / PAGE)) : 1;
      const start = kind === "more" ? groups.length : 0;
      const results = await Promise.all(
        Array.from({ length: pages }, (_, i) => session.backend.listSenders(request(start + i * PAGE))),
      );
      if (current !== sequence) return;
      const rows = unique(results.flatMap((page) => page.groups));
      if (kind === "more") {
        const next = unique([...groups, ...rows]);
        // Without new rows, do not reassign, to avoid requesting the same page forever.
        if (next.length > groups.length) groups = next;
      } else {
        groups = rows;
      }
      totalGroups = results[0]!.totalGroups;
      totalMessages = results[0]!.totalMessages;
      loaded = true;
      if (kind === "refresh") await reconcile(rows, current);
    } catch (error) {
      if (current !== sequence) return;
      if (kind === "query") groups = [];
      failure = errorText(error);
    }
    if (current !== sequence) return;
    running = null;
    if (stale && !failure) void load("refresh");
    // The list effect already ran while the refresh was still in flight.
    else if (kind === "refresh") loadMore();
  }

  function loadMore() {
    if (!running && !failure && nearEnd && groups.length > 0 && groups.length < totalGroups) void load("more");
  }

  /** The `wanted` senders that still exist; `null` if the request went stale. */
  async function find(rows: SenderGroup[], wanted: string[], query: SenderQuery, more: boolean, current: number) {
    const fresh = new Map<string, SenderEntry>();
    const add = (group: SenderGroup) => {
      if (fresh.has(group.key)) return;
      fresh.set(group.key, group);
      for (const child of nested(group)) fresh.set(child.key, child);
      // A domain left with one address no longer expands: the domain replaces it.
      if (group.addresses.length === 1 && !fresh.has(group.addresses[0]!)) fresh.set(group.addresses[0]!, group);
    };
    rows.forEach(add);
    const missing = () => wanted.some((key) => !fresh.has(key));
    // They may still exist outside the search or the loaded pages.
    if (more && missing()) {
      let offset = 0;
      let total = 1;
      while (missing() && offset < total) {
        const page = await session.backend.listSenders({ ...query, offset });
        if (current !== sequence) return null;
        if (page.groups.length === 0) break;
        page.groups.forEach(add);
        offset += page.groups.length;
        total = page.totalGroups;
      }
    }
    return fresh;
  }

  /** Updates selected and focused; drops those that no longer exist. */
  async function reconcile(rows: SenderGroup[], current: number) {
    const chosen = [...session.selected, ...(session.focused ? [session.focused] : [])];
    const wanted = new Set(chosen.map((g) => g.key));
    const everything = request(0, 100_000, "");
    const fresh = await find(rows, [...wanted], everything, search !== "" || rows.length < totalGroups, current);
    if (!fresh) return;
    // Opening an email can take the sender out of suggestions: keep showing it while it exists.
    // Selections are not kept, to avoid acting on rows no longer visible.
    let focused = fresh;
    const key = session.focused?.key;
    if (everything.suggested && key !== undefined && !fresh.has(key)) {
      const found = await find([], [key], { ...everything, suggested: false }, true, current);
      if (!found) return;
      focused = found;
    }
    const update = (group: SenderEntry, from: Map<string, SenderEntry>): SenderEntry[] => {
      const found = from.get(group.key);
      // Whatever was selected during the query stays as it is.
      return found ? [found] : wanted.has(group.key) ? [] : [group];
    };
    session.selected = unique(session.selected.flatMap((group) => update(group, fresh)));
    if (session.focused) session.focused = update(session.focused, focused)[0] ?? null;
  }

  function toTop() {
    scrollTop = 0;
    if (viewport) viewport.scrollTop = 0;
  }

  $effect(() => {
    const value = term.trim();
    if (value === untrack(() => search)) return;
    const timer = setTimeout(() => (search = value), 200);
    return () => clearTimeout(timer);
  });

  let view: string | null = null;
  $effect(() => {
    const next = JSON.stringify([session.view, session.groupBy, suggested]);
    // Read here so that changing them reruns the query.
    void [search, sort, descending];
    untrack(() => {
      if (view !== next) {
        // Keys from another view do not mean the same.
        if (view !== null) session.clearSelection();
        view = next;
        groups = [];
        expanded.clear();
        loaded = false;
      }
      toTop();
      void load("query");
    });
  });

  let revision = untrack(() => session.revision);
  $effect(() => {
    if (session.revision === revision) return;
    revision = session.revision;
    untrack(refresh);
  });

  /** If a request is in flight, the refresh goes after it. */
  function refresh() {
    stale = true;
    if (!running) void load("refresh");
  }

  $effect(() => {
    void [groups, nearEnd];
    untrack(loadMore);
  });

  $effect(() => {
    const element = viewport;
    if (!element) return;
    const measure = () => (height = element.clientHeight || HEIGHT);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  });

  function mark(entry: SenderEntry): "all" | "some" | "none" {
    if (marked.has(entry.key) || (entry.parent !== undefined && marked.has(entry.parent))) return "all";
    return entry.subgroups.some((child) => marked.has(child.key)) ? "some" : "none";
  }

  function toggle(entry: SenderEntry) {
    const others = session.selected.filter((g) => g.key !== entry.key && g.parent !== entry.key);
    const domain = groups.find((g) => g.key === entry.parent);
    if (!domain) {
      session.select(marked.has(entry.key) ? others : [...others, entry]);
      return;
    }
    const siblings = nested(domain).filter((g) => g.key !== entry.key);
    if (marked.has(domain.key))
      // The domain is no longer whole: its other addresses stay selected.
      session.select([...others.filter((g) => g.key !== domain.key), ...siblings]);
    else if (marked.has(entry.key)) session.select(others);
    else if (siblings.every((g) => marked.has(g.key)))
      session.select([...others.filter((g) => g.parent !== domain.key), domain]);
    else session.select([...others, entry]);
  }

  function markLoaded() {
    const shown = new Set(groups.map((g) => g.key));
    session.select([
      ...session.selected.filter((g) => !shown.has(g.key) && !shown.has(g.parent ?? g.key)),
      ...groups,
    ]);
  }

  function trashDone() {
    trash = null;
    session.selected = [];
    session.unpick();
  }

  function expand(key: string, open = !expanded.has(key)) {
    if (open) expanded.add(key);
    else expanded.delete(key);
  }

  async function protect(group: SenderGroup) {
    try {
      await session.backend.setSenderProtected([...group.addresses], !group.protected);
      refresh();
    } catch (error) {
      failure = errorText(error);
    }
  }

  async function pin(group: SenderGroup) {
    try {
      await session.backend.setSenderPinned(group.key, !group.pinned);
      refresh();
    } catch (error) {
      failure = errorText(error);
    }
  }

  async function navigate(event: KeyboardEvent, index: number) {
    const last = entries.length - 1;
    const entry = entries[index]!;
    if (entry.subgroups.length > 0 && (event.key === "ArrowRight" || event.key === "ArrowLeft")) {
      event.preventDefault();
      return expand(entry.key, event.key === "ArrowRight");
    }
    const steps: Record<string, number> = { ArrowUp: index - 1, ArrowDown: index + 1, Home: 0, End: last };
    // From an address, to its domain.
    if (entry.parent !== undefined) steps.ArrowLeft = entries.findIndex((g) => g.key === entry.parent);
    const step = steps[event.key];
    if (step === undefined || !viewport) return;
    event.preventDefault();
    const target = Math.max(0, Math.min(step, last));
    // Scroll first, so the target row is drawn.
    const top = target * ROW;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + ROW > viewport.scrollTop + height) viewport.scrollTop = top + ROW - height;
    scrollTop = viewport.scrollTop;
    await tick();
    viewport.querySelector<HTMLElement>(`[data-index="${target}"]`)?.focus();
  }
</script>

<div class="panel">
  <div class="toolbar">
    <div class="top">
      <span class="search">
        <Icon name="search" />
        <input type="search" bind:value={term} placeholder={t("Search senders", "Buscar remitente")} aria-label={t("Search senders", "Buscar remitente")} />
      </span>
      <span class="order">
        <label>
          {t("Sort", "Orden")}
          <select bind:value={sort}>
            <option value="count">{t("Count", "Cantidad")}</option>
            <option value="size">{t("Size", "Tamaño")}</option>
            <option value="lastDate">{t("Date", "Fecha")}</option>
            <option value="name">{t("Name", "Nombre")}</option>
          </select>
        </label>
        <button type="button" class={["icon", { ascending: !descending }]} onclick={() => (descending = !descending)}
          aria-label={descending ? t("Descending. Switch to ascending", "Descendente. Cambiar a ascendente") : t("Ascending. Switch to descending", "Ascendente. Cambiar a descendente")}
          title={descending ? t("Descending", "Descendente") : t("Ascending", "Ascendente")}
        ><Icon name="down" /></button>
      </span>
    </div>
    <fieldset class="chips">
      <legend>{t("Category", "Categoría")}</legend>
      {#each [null, ...categories] as category (category)}
        {const total = $derived(session.categoryCount(category))}
        <label>
          <input type="radio" value={category} bind:group={session.category} />
          {category ? categoryName(category) : t("All", "Todas")}
          {#if total !== undefined}<span class="count muted num">{formatCount(total)}</span>{/if}
        </label>
      {/each}
    </fieldset>
    <div class="controls">
      <fieldset>
        <legend>{t("Group by", "Agrupar por")}</legend>
        <span class="segments">
          <label><input type="radio" value="address" bind:group={session.groupBy} /> {t("Sender", "Remitente")}</label>
          <label><input type="radio" value="domain" bind:group={session.groupBy} /> {t("Domain", "Dominio")}</label>
        </span>
      </fieldset>
      {#if session.period}
        <span class="muted">{t("Inbox only", "Solo recibidos")}</span>
      {:else}
        <label><input type="checkbox" bind:checked={session.inboxOnly} /> {t("Inbox only", "Solo recibidos")}</label>
      {/if}
      <label><input type="checkbox" bind:checked={suggested} /> {t("Rarely opened", "Casi nunca los abres")}</label>
    </div>
    {#if suggested}
      <p class="hint muted">
        {t("5 or more emails, 9 in 10 never opened. Pinned and protected senders are left out.", "5 correos o más, 9 de cada 10 sin abrir. No salen los fijados ni los protegidos.")}
      </p>
    {/if}
    <div class="controls">
      <button type="button" onclick={markLoaded} disabled={groups.length === 0}>
        <Icon name="check" /> {t("Select all loaded", "Marcar todos los cargados")}</button>
      <button type="button" onclick={() => (session.selected = [])} disabled={session.selected.length === 0}>
        <Icon name="close" /> {t("Clear selection", "Quitar marcas")}
      </button>
      <button type="button" class="danger" onclick={() => (trash = session.marks)} disabled={session.markedCount === 0}>
        <Icon name="trash" />
        {session.markedCount > 0 ? t(`Move ${formatCount(session.markedCount)} to trash`, `Mandar ${formatCount(session.markedCount)} a la papelera`) : t("Move to trash", "A la papelera")}
      </button>
      <span class="summary muted num">
        {#if session.selected.length > 0}{formatCount(session.selected.length)} {session.selected.length === 1 ? t("selected", "marcado") : t("selected", "marcados")} ·{/if}
        {#if loaded}
          {formatCount(totalGroups)} {session.groupBy === "domain"
            ? totalGroups === 1 ? t("group", "grupo") : t("groups", "grupos")
            : totalGroups === 1 ? t("sender", "remitente") : t("senders", "remitentes")} ·
          {formatCount(totalMessages)} {totalMessages === 1 ? t("email", "correo") : t("emails", "correos")}
        {/if}
      </span>
    </div>
  </div>

  {#if failure}
    <div class="failure" role="alert">
      <span class="error">{failure}</span>
      <button type="button" onclick={() => load(groups.length ? "refresh" : "query")}>{t("Retry", "Reintentar")}</button>
    </div>
  {/if}

  {#if groups.length > 0}
    <div class="viewport" bind:this={viewport} onscroll={() => (scrollTop = viewport!.scrollTop)}>
      <ul aria-label={t("Senders", "Remitentes")} style:height="{entries.length * ROW}px">
        {#each visible as group, i (group.key)}
          <SenderRow
            {group} groupBy={session.groupBy} index={first + i} top={(first + i) * ROW}
            total={totalGroups + entries.length - groups.length}
            expanded={expanded.has(group.key)} onexpand={() => expand(group.key)}
            mark={mark(group)} focused={session.focused?.key === group.key}
            onmark={() => toggle(group)} onopen={() => (session.focused = group)}
            onprotect={() => protect(group)} onpin={() => pin(group)} onnavigate={(event) => navigate(event, first + i)}
          />
        {/each}
      </ul>
    </div>
  {:else if !failure}
    <p class="empty muted" role="status">
      {#if !loaded}
        {t("Loading senders…", "Cargando remitentes…")}
      {:else if search}
        {t("No sender matches your search.", "Ningún remitente coincide con la búsqueda.")}
      {:else if suggested}
        {t("Good news: there is no sender here that you rarely open.", "Buena noticia: aquí no hay remitentes que casi nunca abras.")}
      {:else if session.category}
        {t("Nothing here in this category. Right after an update, Altrbox sorts your mail during the next refresh.", "No hay nada en esta categoría. Recién actualizada la app, Altrbox clasifica el correo en la próxima sincronización.")}
      {:else if session.period}
        {t("Nothing from this period is left in your inbox.", "No queda nada de este periodo en Recibidos.")}
      {:else}
        {t("No senders yet.", "Todavía no hay remitentes.")}
      {/if}
    </p>
  {/if}
</div>

{#if trash}
  <TrashDialog backend={session.backend} accounts={session.accounts} {...trash} onclose={() => (trash = null)} ondone={trashDone} />
{/if}

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .toolbar { display: flex; flex-direction: column; gap: 8px; padding: 8px; border-bottom: 1px solid var(--border); }
  .top { display: flex; gap: 12px; }
  .ascending :global(svg) { transform: rotate(180deg); }
  .segments { display: inline-flex; border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; }
  .segments label { min-height: 28px; padding: 0 12px; cursor: pointer; }
  .segments label:has(:checked) { background: var(--fill); color: var(--on-fill); font-weight: 700; box-shadow: inset 0 0 0 1px var(--accent); }
  .segments label:has(:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
  /* Inside the lime fill, a lime ring would not be seen. */
  .segments label:has(:checked:focus-visible) { outline-color: var(--on-fill); }
  .chips { flex-wrap: wrap; gap: 4px; }
  .chips legend { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .count { font-size: 12px; font-weight: 400; }
  .hint { margin: 0; font-size: 12px; }
  .chips label { min-height: 28px; padding: 0 10px; border: 1px solid var(--border); border-radius: 14px; cursor: pointer; }
  .chips label:has(:checked) { background: var(--fill); border-color: var(--accent); color: var(--on-fill); font-weight: 700; }
  .chips label:has(:checked) .count { color: var(--on-fill); }
  .chips label:has(:focus-visible) { outline: 2px solid var(--accent); outline-offset: 1px; }
  .chips input, .segments input { position: absolute; opacity: 0; pointer-events: none; }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; }
  fieldset { position: relative; display: flex; align-items: center; gap: 12px; margin: 0; padding: 0; border: 0; }
  legend { float: left; margin-right: 12px; padding: 0; line-height: 30px; }
  label { display: inline-flex; align-items: center; gap: 4px; }
  .order { display: inline-flex; gap: 4px; }
  .summary { margin-left: auto; font-size: 12px; }
  .failure { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px; }
  .viewport { flex: 1; min-height: 0; overflow-y: auto; container-type: inline-size; }
  ul { position: relative; margin: 0; padding: 0; list-style: none; }
  .empty { margin: auto; padding: 24px; text-align: center; }
</style>
