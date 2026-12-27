<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { GroupBy, MessageRow } from "../lib/api";
  import { errorText, formatCount, formatDate } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import UnsubscribeDialog from "../unsubscribe/UnsubscribeDialog.svelte";
  import Reader from "./Reader.svelte";
  import TrashDialog from "./TrashDialog.svelte";

  const PAGE = 100;
  const session = useSession();

  let rows = $state.raw<MessageRow[]>([]);
  let total = $state(0);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  const checked = new SvelteSet<number>();
  let reading = $state.raw<MessageRow | null>(null);
  let scroller = $state<HTMLDivElement>();
  let latest = 0;
  let shown: string | null = null;

  type Scope = { accountIds: number[] | null; inboxOnly: boolean };
  type Senders = { groupBy: GroupBy; keys: string[] };
  let trash = $state.raw<(Scope & { target: ({ type: "senders" } & Senders) | { type: "messages"; ids: number[] } }) | null>(null);
  let unsubscribe = $state.raw<(Scope & Senders) | null>(null);

  const key = $derived(session.focused?.key);
  /** Cambia solo cuando la lista pasa a ser otra, no al refrescarse. */
  const view = $derived(
    key === undefined ? null : JSON.stringify([key, session.groupBy, session.inboxOnly, session.accountId]),
  );
  const chosen = $derived(
    session.selected.length > 0 ? session.selected : session.focused ? [session.focused] : [],
  );
  const chosenCount = $derived(chosen.reduce((sum, group) => sum + group.count, 0));
  const unsubscribable = $derived(chosen.filter((group) => group.canUnsubscribe));

  const title = $derived.by(() => {
    if (session.selected.length > 0)
      return `${formatCount(chosen.length)} ${chosen.length === 1 ? "remitente" : "remitentes"} · ${formatCount(chosenCount)} correos`;
    const group = session.focused;
    return group ? group.name || group.key || "Remitente desconocido" : "";
  });

  const query = (offset: number) => ({
    accountIds: session.accountIds, groupBy: session.groupBy, inboxOnly: session.inboxOnly,
    key: key!, offset, limit: PAGE,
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
    void session.revision;
    untrack(() => {
      if (current !== shown) {
        shown = current;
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

  function onscroll() {
    const box = scroller!;
    if (!failure && box.scrollHeight - box.scrollTop - box.clientHeight < 200 && box.scrollTop > 0) void more();
  }

  const scopeNow = (): Scope => ({ accountIds: session.accountIds, inboxOnly: session.inboxOnly });
  const sendersNow = (groups: typeof chosen): Senders => ({
    groupBy: session.groupBy, keys: groups.map((group) => group.key),
  });

  function openTrash() {
    trash = {
      ...scopeNow(),
      // Con un correo abierto la acción es solo sobre él.
      target: reading
        ? { type: "messages", ids: [reading.id] }
        : checked.size > 0
          ? { type: "messages", ids: [...checked] }
          : { type: "senders", ...sendersNow(chosen) },
    };
  }

  function trashDone() {
    trash = null;
    if (reading) {
      checked.delete(reading.id);
      reading = null;
      return;
    }
    session.selected = [];
    checked.clear();
  }

  function unsubscribeClosed(alsoTrash: boolean) {
    const { accountIds, inboxOnly, groupBy, keys } = unsubscribe!;
    unsubscribe = null;
    if (alsoTrash) trash = { accountIds, inboxOnly, target: { type: "senders", groupBy, keys } };
  }

  async function closeReader() {
    const id = reading?.id;
    reading = null;
    await tick();
    scroller?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus({ preventScroll: true });
  }
</script>

{#if chosen.length === 0}
  <div class="empty muted">
    <p>Elige un remitente para ver sus correos, o marca varios para actuar sobre todos a la vez.</p>
  </div>
{:else}
  <div class="panel">
    <header>
      <div>
        <h2>{title}</h2>
        {#if session.selected.length === 0}
          <p class="muted num">{formatCount(chosenCount)} correos</p>
        {:else if session.focused}
          <p class="muted">En la lista: {session.focused.name || session.focused.key || "Remitente desconocido"}</p>
        {/if}
      </div>
      <div class="actions">
        <button class="danger" onclick={openTrash}>
          {reading ? "Mandar este a la papelera" : checked.size > 0 ? `Mandar ${formatCount(checked.size)} a la papelera` : "A la papelera"}
        </button>
        {#if unsubscribable.length > 0}
          <button onclick={() => (unsubscribe = { ...scopeNow(), ...sendersNow(unsubscribable) })}>Darse de baja</button>
        {/if}
      </div>
    </header>

    <div class="body">
      <!-- La lista sigue montada bajo el lector para no perder la posición. -->
      <div class="scroller" bind:this={scroller} {onscroll} inert={reading !== null}>
        {#if key === undefined}
          <p class="state muted">Pulsa un remitente para ver sus correos.</p>
        {:else}
          <ul aria-label="Correos del remitente">
            {#each rows as row (row.id)}
              <li class={{ selected: checked.has(row.id) }}>
                <input
                  type="checkbox"
                  aria-label={`Marcar «${row.subject || "(sin asunto)"}»`}
                  checked={checked.has(row.id)}
                  onchange={(event) => (event.currentTarget.checked ? checked.add(row.id) : checked.delete(row.id))}
                />
                <button data-id={row.id} onclick={() => (reading = row)}>
                  <span class={["subject", { unread: !row.seen }]}>{row.subject || "(sin asunto)"}</span>
                  {#if row.transactional}<span class="warning" role="img" aria-label="Parece un recibo, pedido o código" title="Parece un recibo, pedido o código">⚠</span>{/if}
                  {#if row.flagged}<span class="warning" role="img" aria-label="Destacado" title="Destacado">★</span>{/if}
                  <span class="date muted num">{formatDate(row.date)}</span>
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
            <p class="state muted">No quedan correos de este remitente.</p>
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
    onclose={unsubscribeClosed}
  />
{/if}

<style>
  .panel { display: flex; flex-direction: column; height: 100%; }
  .empty { display: grid; place-items: center; height: 100%; padding: 24px; text-align: center; }
  header { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--border); }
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
  .subject { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .unread { font-weight: 600; }
  .date { white-space: nowrap; }
  .state { margin: 0; padding: 12px; }
</style>
