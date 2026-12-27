<script lang="ts">
  import { onMount } from "svelte";
  import type { Operation } from "../lib/api";
  import { errorText, formatCount } from "../lib/format";
  import { useSession } from "../lib/session.svelte";

  const DONE_MS = 6000;
  const { backend } = useSession();

  let operations = $state<Operation[]>([]);
  let now = $state(Date.now());
  /** Lo que oye un lector de pantalla: cambia con el estado, no cada segundo. */
  let announcement = $state("");
  let failure = $state<string | null>(null);
  let pending = $state<number[]>([]);
  const timers = new Map<number, ReturnType<typeof setTimeout>>();

  const emails = (n: number) => `${formatCount(n)} ${n === 1 ? "correo" : "correos"}`;
  const willGo = (n: number) => `${emails(n)} ${n === 1 ? "irá" : "irán"} a la papelera`;
  const reason = (op: Operation) => errorText({ code: op.error });
  const skipped = (op: Operation) =>
    op.skipped > 0 ? ` ${formatCount(op.skipped)} se omitieron y no se movieron.` : "";
  const untouched = (op: Operation) =>
    op.moved === 0
      ? "No se movió ningún correo."
      : `${emails(op.moved)} ya ${op.moved === 1 ? "está" : "están"} en la papelera; el resto no se movió.`;

  function describe(op: Operation): string {
    switch (op.state) {
      case "waiting":
        return `${willGo(op.total)} en unos segundos. Puedes deshacerlo.`;
      case "paused":
        return `En pausa: ${emails(op.total - op.moved - op.skipped)} aún sin mover a la papelera.`;
      case "running":
        return `Mandando ${emails(op.total)} a la papelera…`;
      case "done":
        return `${emails(op.moved)} ${op.moved === 1 ? "movido" : "movidos"} a la papelera de Gmail.${skipped(op)}`;
      case "partial":
      case "failed":
        return `Se movieron ${formatCount(op.moved)} de ${emails(op.total)} a la papelera. ${reason(op)}${skipped(op)}`;
      case "undone":
        return `Deshecho. ${untouched(op)}`;
      case "cancelled": {
        const why =
          !op.error || op.error === "uid_validity_changed"
            ? "Gmail reorganizó el buzón. Vuelve a elegir los correos cuando termine el análisis."
            : reason(op);
        return `Cancelada: ${why} ${untouched(op)}`;
      }
    }
  }

  function countdown(op: Operation): string {
    const seconds = Math.ceil(op.executeAfter - now / 1000);
    return seconds > 0 ? `en ${seconds} s` : "ahora";
  }

  const dismiss = (id: number) => (operations = operations.filter((o) => o.id !== id));

  function apply(op: Operation) {
    const index = operations.findIndex((o) => o.id === op.id);
    const changed = operations[index]?.state !== op.state;
    if (index < 0) operations.push(op);
    else operations[index] = op;
    if (!changed) return;
    now = Date.now();
    failure = null;
    announcement = describe(op);
    clearTimeout(timers.get(op.id));
    if (op.state === "done" || op.state === "undone") timers.set(op.id, setTimeout(() => dismiss(op.id), DONE_MS));
  }

  /** La lista puede llegar después que un evento: lo ya conocido es más nuevo. */
  async function load() {
    const listed = await backend.listOperations();
    // Las terminadas en sesiones anteriores ya no interesan.
    const open = listed.filter((op) => !["done", "undone", "cancelled"].includes(op.state));
    for (const op of open) if (!operations.some((o) => o.id === op.id)) apply(op);
    announcement = operations.map(describe).join(" ");
  }

  async function act(id: number, run: () => Promise<Operation>) {
    pending.push(id);
    failure = null;
    try {
      await run();
    } catch (error) {
      failure = errorText(error);
      // La que ya no existe no volverá a avisar.
      if ((error as { code?: string }).code === "not_found") dismiss(id);
    } finally {
      pending = pending.filter((p) => p !== id);
    }
  }

  onMount(() => {
    let stopped = false;
    let stop = () => {};
    const clock = setInterval(() => (now = Date.now()), 250);
    backend
      .onEvent((event) => {
        if (event.type === "operationChanged") apply(event.operation);
      })
      .then((unlisten) => {
        if (stopped) return unlisten();
        stop = unlisten;
        return load();
      })
      .catch((error) => (failure = errorText(error)));
    return () => {
      stopped = true;
      stop();
      clearInterval(clock);
      timers.forEach(clearTimeout);
    };
  });
</script>

<p class="sr-only" aria-live="polite">{announcement}</p>

{#if failure}<p class="error note" role="alert">{failure}</p>{/if}

{#if operations.length > 0}
  <ul>
    {#each operations as op (op.id)}
      <li>
        {#if op.state === "waiting"}
          <span class="num">{willGo(op.total)} {countdown(op)}</span>
          <button class="primary" disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.undoOperation(op.id))}>
            Deshacer
          </button>
        {:else if op.state === "running"}
          <span class="num">
            Mandando a la papelera: {formatCount(op.moved)} de {emails(op.total)}
          </span>
          <progress max={op.total} value={op.moved} aria-label="Correos movidos"></progress>
        {:else}
          <span class={op.state === "partial" || op.state === "failed" ? "error" : ""}>
            {describe(op)}{op.state === "done" ? " Gmail los conserva 30 días." : ""}
          </span>
          {#if op.state === "paused"}
            <button class="primary" disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.resumeOperation(op.id))}>
              Continuar
            </button>
            <button disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.undoOperation(op.id))}>Descartar</button>
          {:else if op.state === "partial" || op.state === "failed"}
            <button disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.resumeOperation(op.id))}>Reintentar</button>
            <button onclick={() => dismiss(op.id)}>Cerrar aviso</button>
          {:else if op.state === "cancelled"}
            <button onclick={() => dismiss(op.id)}>Cerrar aviso</button>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul { list-style: none; margin: 0; padding: 0; max-height: 30vh; overflow: auto; }
  li {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px;
    padding: 8px 12px; border-top: 1px solid var(--border);
  }
  li > span { flex: 1; }
  progress { accent-color: var(--accent); }
  .note { margin: 0; padding: 8px 12px; }
  .sr-only {
    position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden;
    clip-path: inset(50%); white-space: nowrap;
  }
</style>
