<script lang="ts">
  import { onMount } from "svelte";
  import type { Operation } from "../lib/api";
  import { errorText, formatCount } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";

  const DONE_MS = 6000;
  const { backend } = useSession();

  let operations = $state<Operation[]>([]);
  let now = $state(Date.now());
  /** Lo que oye un lector de pantalla: cambia con el estado, no cada segundo. */
  let announcement = $state("");
  let failure = $state<string | null>(null);
  let pending = $state<number[]>([]);
  const timers = new Map<number, ReturnType<typeof setTimeout>>();

  const emails = (n: number) => `${formatCount(n)} ${n === 1 ? t("email", "correo") : t("emails", "correos")}`;
  const willGo = (n: number) =>
    t(`${emails(n)} will be moved to trash`, `${emails(n)} ${n === 1 ? "irá" : "irán"} a la papelera`);
  const reason = (op: Operation) => errorText({ code: op.error });
  const skipped = (op: Operation) => {
    const n = formatCount(op.skipped);
    return op.skipped > 0
      ? ` ${t(`${n} were skipped and not moved.`, `${n} se omitieron y no se movieron.`)}`
      : "";
  };
  const untouched = (op: Operation) =>
    op.moved === 0
      ? t("No email was moved.", "No se movió ningún correo.")
      : t(
          `${emails(op.moved)} already in trash; the rest were not moved.`,
          `${emails(op.moved)} ya ${op.moved === 1 ? "está" : "están"} en la papelera; el resto no se movió.`,
        );

  function describe(op: Operation): string {
    switch (op.state) {
      case "waiting":
        return `${willGo(op.total)} ${t("in a few seconds. You can undo it.", "en unos segundos. Puedes deshacerlo.")}`;
      case "paused": {
        const left = emails(op.total - op.moved - op.skipped);
        return t(`Paused: ${left} not yet moved to trash.`, `En pausa: ${left} aún sin mover a la papelera.`);
      }
      case "running":
        return t(`Moving ${emails(op.total)} to trash…`, `Mandando ${emails(op.total)} a la papelera…`);
      case "done": {
        const moved = emails(op.moved);
        const done = t(
          `${moved} moved to Gmail trash.`,
          `${moved} ${op.moved === 1 ? "movido" : "movidos"} a la papelera de Gmail.`,
        );
        return done + skipped(op);
      }
      case "partial":
      case "failed": {
        const moved = formatCount(op.moved);
        const result = t(
          `Moved ${moved} of ${emails(op.total)} to trash.`,
          `Se movieron ${moved} de ${emails(op.total)} a la papelera.`,
        );
        return `${result} ${reason(op)}${skipped(op)}`;
      }
      case "undone":
        return `${t("Undone.", "Deshecho.")} ${untouched(op)}`;
      case "cancelled": {
        const why =
          !op.error || op.error === "uid_validity_changed"
            ? t(
                "Gmail reorganized the mailbox. Choose the emails again when the scan ends.",
                "Gmail reorganizó el buzón. Vuelve a elegir los correos cuando termine el análisis.",
              )
            : reason(op);
        return `${t("Cancelled:", "Cancelada:")} ${why} ${untouched(op)}`;
      }
    }
  }

  function countdown(op: Operation): string {
    const seconds = Math.ceil(op.executeAfter - now / 1000);
    return seconds > 0 ? t(`in ${seconds} s`, `en ${seconds} s`) : t("now", "ahora");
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
    for (const op of listed) if (!operations.some((o) => o.id === op.id)) apply(op);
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
            {t("Undo", "Deshacer")}
          </button>
        {:else if op.state === "running"}
          <span class="num">
            {t("Moving to trash:", "Mandando a la papelera:")} {formatCount(op.moved)} {t("of", "de")} {emails(op.total)}
          </span>
          <progress max={op.total} value={op.moved} aria-label={t("Emails moved", "Correos movidos")}></progress>
        {:else}
          <span class={op.state === "partial" || op.state === "failed" ? "error" : ""}>
            {describe(op)}{op.state === "done" ? ` ${t("Gmail keeps them for 30 days.", "Gmail los conserva 30 días.")}` : ""}
          </span>
          {#if op.state === "paused"}
            <button class="primary" disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.resumeOperation(op.id))}>
              {t("Continue", "Continuar")}
            </button>
            <button disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.undoOperation(op.id))}>{t("Discard", "Descartar")}</button>
          {:else if op.state === "partial" || op.state === "failed"}
            <button disabled={pending.includes(op.id)} onclick={() => act(op.id, () => backend.resumeOperation(op.id))}>{t("Retry", "Reintentar")}</button>
            <button onclick={() => dismiss(op.id)}>{t("Dismiss", "Cerrar aviso")}</button>
          {:else if op.state === "cancelled"}
            <button onclick={() => dismiss(op.id)}>{t("Dismiss", "Cerrar aviso")}</button>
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
