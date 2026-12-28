<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { GroupBy, MessageRow, TrashSelection } from "../lib/api";
  import { errorText, formatCount, formatDate, formatTime } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { useSession, type SenderEntry } from "../lib/session.svelte";
  import UnsubscribeDialog from "../unsubscribe/UnsubscribeDialog.svelte";
  import Reader from "./Reader.svelte";
  import TrashDialog from "./TrashDialog.svelte";

  const PAGE = 100;
  const session = useSession();

  let rows = $state.raw<MessageRow[]>([]);
  let total = $state(0);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  /** Lo escrito, y lo que ya se aplica a la lista. */
  let term = $state("");
  let search = $state("");
  const checked = new SvelteSet<number>();
  let reading = $state.raw<MessageRow | null>(null);
  let scroller = $state<HTMLDivElement>();
  let latest = 0;
  let shown: string | null = null;
  let filtered = "";

  type Scope = Omit<TrashSelection, "target">;
  type Senders = { groupBy: GroupBy; keys: string[] };
  let trash = $state.raw<(Scope & { target: ({ type: "senders" } & Senders) | { type: "messages"; ids: number[] } }) | null>(null);
  let unsubscribe = $state.raw<(Scope & Senders) | null>(null);

  /** Sin remitente elegido, «Hoy» muestra los de todos (`null`). */
  const source = $derived.by(() => {
    if (!session.focused) return session.today ? { key: null, groupBy: session.groupBy } : undefined;
    const { groupBy, keys } = session.sendersOf([session.focused]);
    return { key: keys[0]!, groupBy };
  });
  const everyone = $derived(source?.key === null);
  /** Cambia solo cuando la lista pasa a ser otra, no al refrescarse. */
  const view = $derived(
    source === undefined ? null : JSON.stringify([source.key, everyone || source.groupBy, session.scope]),
  );
  /** Con filtro, todo se refiere a la lista que se ve, no a los remitentes marcados. */
  const filtering = $derived(source !== undefined && search !== "");
  /** Aún no se ve el resultado de lo escrito: la acción caería sobre otros correos. */
  const settling = $derived(term.trim() !== search || (filtering && loading && rows.length === 0));
  const chosen = $derived(
    session.selected.length > 0 && !filtering ? session.selected : session.focused ? [session.focused] : [],
  );
  const chosenCount = $derived(chosen.reduce((sum, group) => sum + group.count, 0));
  const unsubscribable = $derived(chosen.filter((group) => group.canUnsubscribe));

  /** Un dominio con varias direcciones, o una de ellas, no se distingue por el nombre. */
  const nameOf = (entry: SenderEntry) =>
    (entry.parent === undefined && entry.subgroups.length === 0 && entry.name) || entry.key || "Remitente desconocido";
  const title = $derived.by(() => {
    if (session.selected.length > 0 && !filtering)
      return `${formatCount(chosen.length)} ${chosen.length === 1 ? "remitente" : "remitentes"} · ${formatCount(chosenCount)} correos`;
    return session.focused ? nameOf(session.focused) : "Hoy";
  });

  const query = (offset: number) => ({
    ...session.scope, ...source!, search: search || null, offset, limit: PAGE,
  });
  const merge = (current: MessageRow[], next: MessageRow[]) => {
    const ids = new Set(current.map((row) => row.id));
    return [...current, ...next.filter((row) => !ids.has(row.id))];
  };

  /** Vuelve a pedir las páginas que ya estaban cargadas. */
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
        // Los correos nuevos empujan a los demás hacia abajo.
        if (previousTotal > 0) wanted = loaded + Math.max(0, count - previousTotal);
        if (page.messages.length === 0) break;
      } while (offset < Math.min(wanted, count));
      rows = next;
      total = count;
      const present = new Set(next.map((row) => row.id));
      for (const id of checked) if (!present.has(id)) checked.delete(id);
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
    const text = search;
    void session.revision;
    untrack(() => {
      const moved = current !== shown;
      if (moved || text !== filtered) {
        shown = current;
        filtered = text;
        // El filtro es de la lista en la que se escribió.
        if (moved) term = search = filtered = "";
        rows = [];
        total = 0;
        checked.clear();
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

  function openTrash() {
    trash = {
      ...session.scope,
      search: reading || checked.size > 0 ? null : search || null,
      // Con un correo abierto la acción es solo sobre él.
      target: reading
        ? { type: "messages", ids: [reading.id] }
        : checked.size > 0
          ? { type: "messages", ids: [...checked] }
          : { type: "senders", ...session.sendersOf(chosen) },
    };
  }

  function trashDone() {
    trash = null;
    if (reading) {
      checked.delete(reading.id);
      reading = null;
      return;
    }
    if (!filtering) session.selected = [];
    checked.clear();
  }

  function unsubscribeClosed(alsoTrash: boolean) {
    const { groupBy, keys, ...scope } = unsubscribe!;
    unsubscribe = null;
    if (alsoTrash) trash = { ...scope, target: { type: "senders", groupBy, keys } };
  }

  async function closeReader() {
    const id = reading?.id;
    reading = null;
    await tick();
    scroller?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus({ preventScroll: true });
  }
</script>

{#if chosen.length === 0 && !session.today}
  <div class="empty muted">
    <Icon name="mail" size={40} />
    <p>Elige un remitente para ver sus correos, o marca varios para actuar sobre todos a la vez.</p>
  </div>
{:else}
  <div class="panel">
    <header>
      <div>
        <h2>{title}</h2>
        {#if filtering}
          <p class="muted num" role="status">
            {#if !settling}{formatCount(total)} {total === 1 ? "encontrado" : "encontrados"}{:else}Buscando…{/if}
          </p>
        {:else if chosen.length === 0}
          <p class="muted num">{formatCount(total)} {total === 1 ? "correo" : "correos"} en Recibidos</p>
        {:else if session.selected.length === 0}
          <p class="muted num">{formatCount(chosenCount)} correos</p>
        {:else if session.focused}
          <p class="muted">En la lista: {nameOf(session.focused)}</p>
        {/if}
      </div>
      <div class="actions">
        {#if session.today && session.focused}
          <button onclick={() => (session.focused = null)}><Icon name="calendar" /> Ver todo lo de hoy</button>
        {/if}
        <button class="danger" onclick={openTrash} disabled={!reading && checked.size === 0 && (chosen.length === 0 || settling || (filtering && total === 0))}>
          <Icon name="trash" />
          {reading ? "Mandar este a la papelera" : checked.size > 0 ? `Mandar ${formatCount(checked.size)} a la papelera` : filtering ? "Mandar lo encontrado a la papelera" : "A la papelera"}
        </button>
        {#if unsubscribable.length > 0}
          <button onclick={() => (unsubscribe = { ...session.scope, search: null, ...session.sendersOf(unsubscribable) })}><Icon name="mailOff" /> Darse de baja</button>
        {/if}
      </div>
      {#if source && !reading}
        <span class="search">
          <Icon name="search" />
          <input type="search" bind:value={term} placeholder="Buscar por asunto o remitente" aria-label="Buscar en estos correos" />
        </span>
      {/if}
    </header>

    <div class="body">
      <!-- La lista sigue montada bajo el lector para no perder la posición. -->
      <div class="scroller" bind:this={scroller} {onscroll} inert={reading !== null}>
        {#if !source}
          <p class="state muted">Pulsa un remitente para ver sus correos.</p>
        {:else}
          <ul aria-label={everyone ? "Correos de hoy" : "Correos del remitente"}>
            {#each rows as row (row.id)}
              <li class={{ selected: checked.has(row.id) }}>
                <input
                  type="checkbox"
                  aria-label={`Marcar «${row.subject || "(sin asunto)"}»`}
                  checked={checked.has(row.id)}
                  onchange={(event) => (event.currentTarget.checked ? checked.add(row.id) : checked.delete(row.id))}
                />
                <button data-id={row.id} onclick={() => (reading = row)}>
                  {#if everyone}<span class="from">{row.name || row.address || "Remitente desconocido"}</span>{/if}
                  <span class={["subject", { unread: !row.seen }]}>{row.subject || "(sin asunto)"}</span>
                  {#if row.transactional}<span class="warning" role="img" aria-label="Parece un recibo, pedido o código" title="Parece un recibo, pedido o código"><Icon name="warning" size={14} /></span>{/if}
                  {#if row.flagged}<span class="warning" role="img" aria-label="Destacado" title="Destacado"><Icon name="star" size={14} filled /></span>{/if}
                  <span class="date muted num">{session.today ? formatTime(row.date) : formatDate(row.date)}</span>
                </button>
              </li>
            {/each}
          </ul>
          {#if failure}
            <div class="state">
              <p class="error" role="alert">{failure}</p>
              <button onclick={reload}>Reintentar</button>
            </div>
          {:else if loading}
            <p class="state muted">Cargando…</p>
          {:else if rows.length === 0}
            <p class="state muted">
              {filtering ? "Ningún correo coincide con la búsqueda." : everyone ? "No queda nada de hoy en Recibidos." : "No quedan correos de este remitente."}
            </p>
          {:else if rows.length < total}
            <p class="state"><button onclick={more}>Cargar más</button></p>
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
{#if unsubscribe}
  <UnsubscribeDialog
    accountIds={unsubscribe.accountIds}
    groupBy={unsubscribe.groupBy}
    keys={unsubscribe.keys}
    today={unsubscribe.since !== null}
    onclose={unsubscribeClosed}
  />
{/if}

<style>
  .panel { display: flex; flex-direction: column; height: 100%; }
  .empty { text-wrap: balance; display: grid; place-content: center; justify-items: center; height: 100%; padding: 24px; text-align: center; }
  header { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--border); }
  header .search { flex-basis: 100%; }
  h2 { margin: 0; font-size: 16px; overflow-wrap: anywhere; }
  header p { margin: 0; }
  .actions { display: flex; gap: 8px; }
  .body { position: relative; flex: 1; min-height: 0; }
  .scroller { height: 100%; overflow: auto; }
  .reader { position: absolute; inset: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; gap: 4px; padding-left: 12px; min-height: var(--row); border-bottom: 1px solid var(--border); }
  li.selected { background: var(--selected); }
  li button { display: flex; flex: 1; min-width: 0; gap: 8px; align-items: center; min-height: var(--row); background: none; border: 0; text-align: left; }
  .from { flex: none; width: 150px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .subject { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .unread { font-weight: 600; }
  .date { white-space: nowrap; }
  .state { margin: 0; padding: 12px; }
</style>
