<script lang="ts">
  import type { Account } from "../lib/api";
  import { emailCount, errorText, formatCount, formatTime, periodTab, periodTitle } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { periods, useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";
  import Settings from "./Settings.svelte";

  /** Una sincronización sin novedades puede durar un instante: que se note que se hizo. */
  const MIN_SPIN = 600;

  const session = useSession();
  let settings = $state<{ reconnect: Account | null } | null>(null);
  let requested = $state(false);
  let failure = $state<string | null>(null);

  const healthy = $derived(session.accounts.filter((a) => a.status === "ok"));
  const broken = $derived(session.accounts.filter((a) => a.status === "needsReconnect"));
  const scanning = $derived(
    healthy.map((a) => session.progress[a.id]).filter((p) => p !== undefined && !p.finished),
  );
  const percent = $derived.by(() => {
    const total = scanning.reduce((sum, p) => sum + p!.total, 0);
    const analyzed = scanning.reduce((sum, p) => sum + p!.analyzed, 0);
    return total > 0 ? Math.min(100, Math.floor((analyzed * 100) / total)) : null;
  });
  const busy = $derived(
    requested || scanning.length > 0 || healthy.some((a) => session.syncs[a.id]?.running),
  );
  const problem = $derived.by(() => {
    const account = healthy.find((a) => session.syncs[a.id]?.error);
    if (!account) return null;
    const text = errorText({ code: session.syncs[account.id]!.error });
    return session.accounts.length > 1 ? `${account.email}: ${text}` : text;
  });
  const updated = $derived(Math.max(0, ...healthy.map((a) => session.syncs[a.id]?.finishedAt ?? 0)));
  const only = $derived(session.accounts.find((a) => a.id === session.accountId));

  async function sync() {
    failure = null;
    session.updatePeriod();
    requested = true;
    const shown = new Promise((resolve) => setTimeout(resolve, MIN_SPIN));
    try {
      await session.backend.syncNow();
    } catch (error) {
      failure = errorText(error);
    }
    await shown;
    requested = false;
  }

  function seeAll() {
    session.accountId = null;
    session.clearSelection();
  }
</script>

<div class="bar">
  <nav aria-label={t("View", "Vista")}>
    {#each [null, ...periods] as period (period)}
      {const total = $derived(session.tabCount(period))}
      <!-- El número va como descripción: el nombre de la pestaña no cambia con cada correo. -->
      <button aria-current={session.period === period ? "page" : undefined} onclick={() => session.show(period)}
        title={period ? periodTitle(period) : undefined} aria-describedby={total === undefined ? undefined : `tab-${period ?? "all"}`}
      >
        <span class="label">
          {#if period === null}<Icon name="mail" />{:else if period === "today"}<Icon name="calendar" />{/if}
          {period ? periodTab(period) : t("All mail", "Todo el correo")}
        </span>
        {#if total !== undefined}
          <span class="count num" aria-hidden="true">{formatCount(total)}</span>
          <span id="tab-{period ?? "all"}" hidden>{emailCount(total)}</span>
        {/if}
      </button>
    {/each}
  </nav>

  {#if only && session.accounts.length > 1}
    <button class="chip" onclick={seeAll} title={t("Show all accounts", "Ver todas las cuentas")} aria-label={t(`Only ${only.email}. Show all accounts`, `Solo ${only.email}. Ver todas las cuentas`)}>
      {only.email} <Icon name="close" size={14} />
    </button>
  {/if}

  <span class="end">
    {#if scanning.length > 0}
      <span class="num muted">{percent === null ? t("Scanning…", "Analizando…") : t(`Scanning ${percent}%`, `Analizando ${percent} %`)}</span>
      <progress max="100" value={percent} aria-label={t("Mailbox scan", "Análisis del buzón")}></progress>
    {:else if !busy && (failure || problem)}
      <span class="error" role="alert">{failure ?? problem}</span>
    {:else if !busy && updated > 0}
      <span class="muted num">{t("Updated", "Actualizado")} {formatTime(updated)}</span>
    {/if}
    <button class={["sync", { busy }]} onclick={sync} disabled={busy} aria-busy={busy}>
      <Icon name="refresh" /> {busy ? t("Refreshing…", "Actualizando…") : t("Refresh", "Actualizar")}
    </button>
    <button class="icon" onclick={() => (settings = { reconnect: null })} title={t("Settings", "Ajustes")} aria-label={t("Settings", "Ajustes")}>
      <Icon name="settings" size={18} />
    </button>
  </span>
</div>

<div aria-live="polite">
  {#each broken as account (account.id)}
    <p class="note">
      <span class="warning">{t(`Gmail no longer accepts the password of ${account.email}. Saved mail is still visible.`, `Gmail ya no acepta la contraseña de ${account.email}. Lo guardado sigue visible.`)}</span>
      <button onclick={() => (settings = { reconnect: account })}>{t(`Reconnect ${account.email}`, `Reconectar ${account.email}`)}</button>
    </p>
  {/each}
</div>

{#if settings}<Settings reconnect={settings.reconnect} onclose={() => (settings = null)} />{/if}

<style>
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px; padding: 0 12px 0 8px; min-height: 48px; }
  nav { display: flex; align-self: stretch; gap: 4px; }
  nav button {
    min-height: 48px; background: none; border: 0; border-bottom: 2px solid transparent; border-radius: 0;
    color: var(--muted);
  }
  /* El número va debajo: la pestaña no se ensancha y la barra cabe en una fila. */
  nav button { display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 0 8px; white-space: nowrap; }
  .label { display: inline-flex; align-items: center; gap: 6px; line-height: 18px; }
  .count { font-size: 12px; line-height: 16px; font-weight: 400; color: var(--muted); }
  nav button[aria-current] { border-color: var(--accent); color: var(--text); font-weight: 600; }
  .chip { min-height: 26px; padding: 0 10px; border-radius: 13px; font-size: 12px; background: var(--selected); }
  .end { display: flex; align-items: center; gap: 8px; margin-left: auto; font-size: 13px; }
  progress { accent-color: var(--accent); width: 120px; }
  .sync { font-size: 14px; }
  .sync.busy { opacity: 1; color: var(--accent); }
  .sync.busy :global(svg) { animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .note { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0; padding: 0 12px 8px; }
</style>
