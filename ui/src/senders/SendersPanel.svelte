<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { SenderGroup, SenderQuery, SenderSort } from "../lib/api";
  import { errorText, formatCount } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import SenderRow from "./SenderRow.svelte";

  const PAGE = 100;
  /** Alto de fila; debe coincidir con el de `SenderRow`. */
  const ROW = 48;
  const OVERSCAN = 6;
  /** Filas antes del final a partir de las que se pide la página siguiente. */
  const NEAR = 20;
  /** Alto supuesto mientras no se conoce el real. */
  const HEIGHT = 600;

  const session = useSession();

  let term = $state("");
  let search = $state("");
  let sort = $state<SenderSort>("count");
  let descending = $state(true);

  let groups = $state.raw<SenderGroup[]>([]);
  let totalGroups = $state(0);
  let totalMessages = $state(0);
  /** Ya hay respuesta para la consulta de la vista actual. */
  let loaded = $state(false);
  let failure = $state<string | null>(null);

  let viewport = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let height = $state(HEIGHT);

  /** Solo se aplica la respuesta de la petición con el número actual. */
  let sequence = 0;
  let running: "query" | "more" | "refresh" | null = null;
  /** Hubo cambios en el buzón que aún no se han vuelto a pedir. */
  let stale = false;

  const marked = $derived(new Set(session.selected.map((g) => g.key)));
  const count = $derived(Math.ceil(height / ROW) + 2 * OVERSCAN);
  const first = $derived(
    Math.max(0, Math.min(Math.floor(scrollTop / ROW) - OVERSCAN, groups.length - count)),
  );
  const visible = $derived(groups.slice(first, first + count));
  const nearEnd = $derived(first + count >= groups.length - NEAR);

  const request = (offset: number, limit = PAGE, text = search): SenderQuery => ({
    accountIds: session.accountIds,
    groupBy: session.groupBy,
    inboxOnly: session.inboxOnly,
    search: text || null,
    sort,
    descending,
    offset,
    limit,
  });

  /** Quita repetidos: el buzón puede moverse entre dos páginas. */
  const unique = (list: SenderGroup[]) => [...new Map(list.map((g) => [g.key, g])).values()];

  async function load(kind: "query" | "more" | "refresh") {
    // Una petición reemplazada deja pendiente su refresco.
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
        // Sin filas nuevas no se reasigna, para no pedir la misma página sin fin.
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
    // El efecto de la lista ya se ejecutó mientras el refresco seguía en curso.
    else if (kind === "refresh") loadMore();
  }

  function loadMore() {
    if (!running && !failure && nearEnd && groups.length > 0 && groups.length < totalGroups) void load("more");
  }

  /** Actualiza marcados y enfocado; quita los que ya no existen. */
  async function reconcile(rows: SenderGroup[], current: number) {
    const chosen = [...session.selected, ...(session.focused ? [session.focused] : [])];
    const wanted = new Set(chosen.map((g) => g.key));
    const fresh = new Map(rows.map((g) => [g.key, g]));
    const missing = () => [...wanted].some((key) => !fresh.has(key));
    // Puede que sigan existiendo fuera de la búsqueda o de las páginas cargadas.
    if (missing() && (search || rows.length < totalGroups)) {
      let offset = 0;
      let total = 1;
      while (missing() && offset < total) {
        const page = await session.backend.listSenders(request(offset, 100_000, ""));
        if (current !== sequence) return;
        if (page.groups.length === 0) break;
        for (const group of page.groups) if (!fresh.has(group.key)) fresh.set(group.key, group);
        offset += page.groups.length;
        total = page.totalGroups;
      }
    }
    const update = (group: SenderGroup): SenderGroup[] => {
      const found = fresh.get(group.key);
      // Lo marcado durante la consulta se deja como está.
      return found ? [found] : wanted.has(group.key) ? [] : [group];
    };
    session.selected = session.selected.flatMap(update);
    if (session.focused) session.focused = update(session.focused)[0] ?? null;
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
    const next = `${session.accountId} ${session.groupBy} ${session.inboxOnly}`;
    // Leídos aquí para que cambiarlos repita la consulta.
    void [search, sort, descending];
    untrack(() => {
      if (view !== next) {
        // Las claves de otra vista no significan lo mismo.
        if (view !== null) session.clearSelection();
        view = next;
        groups = [];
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

  /** Si ya hay una petición en curso, el refresco va detrás de ella. */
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

  function toggle(group: SenderGroup) {
    session.selected = marked.has(group.key)
      ? session.selected.filter((g) => g.key !== group.key)
      : [...session.selected, group];
  }

  function markLoaded() {
    const shown = new Set(groups.map((g) => g.key));
    session.selected = [...session.selected.filter((g) => !shown.has(g.key)), ...groups];
  }

  async function protect(group: SenderGroup) {
    try {
      await session.backend.setSenderProtected([...group.addresses], !group.protected);
      refresh();
    } catch (error) {
      failure = errorText(error);
    }
  }

  async function navigate(event: KeyboardEvent, index: number) {
    const last = groups.length - 1;
    const steps: Record<string, number> = { ArrowUp: index - 1, ArrowDown: index + 1, Home: 0, End: last };
    const step = steps[event.key];
    if (step === undefined || !viewport) return;
    event.preventDefault();
    const target = Math.max(0, Math.min(step, last));
    // Primero se desplaza, para que la fila de destino esté dibujada.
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
      <input type="search" class="search" bind:value={term} placeholder="Buscar remitente"
        aria-label="Buscar remitente" />
      <span class="order">
        <label>
          Orden
          <select bind:value={sort}>
            <option value="count">Cantidad</option>
            <option value="size">Tamaño</option>
            <option value="lastDate">Fecha</option>
            <option value="name">Nombre</option>
          </select>
        </label>
        <button type="button" onclick={() => (descending = !descending)}
          aria-label={descending ? "Descendente. Cambiar a ascendente" : "Ascendente. Cambiar a descendente"}
          title={descending ? "Descendente" : "Ascendente"}
        >{descending ? "↓" : "↑"}</button>
      </span>
    </div>
    <div class="controls">
      <fieldset>
        <legend>Agrupar:</legend>
        <label><input type="radio" value="address" bind:group={session.groupBy} /> Remitente</label>
        <label><input type="radio" value="domain" bind:group={session.groupBy} /> Dominio</label>
      </fieldset>
      <label><input type="checkbox" bind:checked={session.inboxOnly} /> Solo recibidos</label>
    </div>
    <div class="controls">
      <button type="button" onclick={markLoaded} disabled={groups.length === 0}>Marcar todos los cargados</button>
      <button type="button" onclick={() => (session.selected = [])} disabled={session.selected.length === 0}>
        Quitar marcas
      </button>
      <span class="summary muted num">
        {#if session.selected.length > 0}{formatCount(session.selected.length)} marcados ·{/if}
        {#if loaded}
          {formatCount(totalGroups)} {session.groupBy === "domain" ? "grupos" : "remitentes"} ·
          {formatCount(totalMessages)} correos
        {/if}
      </span>
    </div>
  </div>

  {#if failure}
    <div class="failure" role="alert">
      <span class="error">{failure}</span>
      <button type="button" onclick={() => load(groups.length ? "refresh" : "query")}>Reintentar</button>
    </div>
  {/if}

  {#if groups.length > 0}
    <div class="viewport" bind:this={viewport} onscroll={() => (scrollTop = viewport!.scrollTop)}>
      <ul aria-label="Remitentes" style:height="{groups.length * ROW}px">
        {#each visible as group, i (group.key)}
          <SenderRow
            {group} groupBy={session.groupBy} index={first + i} total={totalGroups} top={(first + i) * ROW}
            checked={marked.has(group.key)} focused={session.focused?.key === group.key}
            onmark={() => toggle(group)} onopen={() => (session.focused = group)}
            onprotect={() => protect(group)} onnavigate={(event) => navigate(event, first + i)}
          />
        {/each}
      </ul>
    </div>
  {:else if !failure}
    <p class="empty muted" role="status">
      {#if !loaded}
        Cargando remitentes…
      {:else if search}
        Ningún remitente coincide con la búsqueda.
      {:else}
        Todavía no hay remitentes.
      {/if}
    </p>
  {/if}
</div>

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .toolbar { display: flex; flex-direction: column; gap: 8px; padding: 8px; border-bottom: 1px solid var(--border); }
  .top { display: flex; gap: 12px; }
  .search { flex: 1; min-width: 0; }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; }
  fieldset { display: flex; gap: 12px; margin: 0; padding: 0; border: 0; }
  legend { float: left; margin-right: 12px; padding: 0; }
  label { display: inline-flex; align-items: center; gap: 4px; }
  .order { display: inline-flex; gap: 4px; }
  .summary { margin-left: auto; font-size: 12px; }
  .failure { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px; }
  .viewport { flex: 1; min-height: 0; overflow-y: auto; }
  ul { position: relative; margin: 0; padding: 0; list-style: none; }
  .empty { margin: auto; padding: 24px; text-align: center; }
</style>
