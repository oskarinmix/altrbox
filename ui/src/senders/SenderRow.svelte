<script lang="ts">
  import type { GroupBy } from "../lib/api";
  import { formatCount, formatDate, formatSize } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import type { SenderEntry } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";

  interface Props {
    group: SenderEntry;
    groupBy: GroupBy;
    index: number;
    total: number;
    /** Distancia desde el inicio de la lista, en píxeles. */
    top: number;
    /** `some`: solo algunas de sus direcciones. */
    mark: "all" | "some" | "none";
    expanded: boolean;
    focused: boolean;
    onmark: () => void;
    onexpand: () => void;
    onopen: () => void;
    onprotect: () => void;
    onpin: () => void;
    onnavigate: (event: KeyboardEvent) => void;
  }
  let {
    group, groupBy, index, total, top, mark, expanded, focused, onmark, onexpand, onopen, onprotect, onpin,
    onnavigate,
  }: Props = $props();

  // Por dominio la clave es el dominio; los correos personales conservan la dirección.
  const isDomain = $derived(groupBy === "domain" && group.key !== "" && !group.key.includes("@"));
  /** Dirección dentro de su dominio: lo que la distingue es la dirección, no el nombre. */
  const child = $derived(group.parent !== undefined);
  const title = $derived(
    group.key === "" ? t("Unknown sender", "Remitente desconocido") : isDomain || child ? group.key : (group.name ?? group.key),
  );
  const address = $derived(
    child ? (group.name ?? "")
    : !isDomain ? group.key
    : group.addresses.length === 1 ? group.addresses[0]!
    : `${formatCount(group.addresses.length)} ${t("addresses", "direcciones")}`,
  );
  const label = $derived(address ? `${title} ${address}` : title);
  /** Tono estable por remitente, para reconocerlo de un vistazo. */
  const hue = $derived([...group.key].reduce((sum, char) => (sum * 31 + char.charCodeAt(0)) % 360, 7));
  const initial = $derived((title.match(/[\p{L}\p{N}]/u)?.[0] ?? "?").toUpperCase());
</script>

<li class={{ checked: mark === "all", focused, child }} style:top="{top}px" aria-posinset={index + 1} aria-setsize={total}>
  {#if group.subgroups.length > 0}
    <button type="button" class={["expand", { unfolded: expanded }]} onclick={onexpand} aria-expanded={expanded}
      aria-label={t(`Addresses of ${title}`, `Direcciones de ${title}`)} title={expanded ? t("Hide addresses", "Ocultar direcciones") : t("Show addresses", "Mostrar direcciones")}
    ><Icon name="chevron" /></button>
  {:else if groupBy === "domain"}
    <span class="expand"></span>
  {/if}
  <input type="checkbox" checked={mark === "all"} indeterminate={mark === "some"} onchange={onmark} aria-label={t(`Select ${label}`, `Marcar ${label}`)} />
  <span class="avatar" aria-hidden="true" style:--hue={hue}>{initial}</span>
  <button
    type="button" class="open" data-index={index} onclick={onopen} onkeydown={onnavigate}
    aria-current={focused ? "true" : undefined} aria-label={t(`Show emails from ${label}`, `Ver correos de ${label}`)}
    aria-describedby="sender-{index}"
  >
    <span class="who" id="sender-{index}">
      <span class="line">
        <span class="name">{title}</span>
        {#if group.transactional}
          <span class="warning" role="img" title={t("They look like receipts, orders or codes", "Parecen recibos, pedidos o códigos")}
            aria-label={t("Warning: they look like receipts, orders or codes", "Aviso: parecen recibos, pedidos o códigos")}><Icon name="warning" size={14} /></span>
        {/if}
      </span>
      <span class="line muted small">
        <span class="address">{address}</span>
        {#if group.canUnsubscribe}<span class="badge" title={t("You can unsubscribe", "Permite darse de baja")}>{t("unsub", "baja")}</span>{/if}
        {#if group.unsubscribeRequestedAt !== null}
          <span class="badge">{t("unsubscribed", "baja solicitada")} {formatDate(group.unsubscribeRequestedAt)}</span>
        {/if}
      </span>
    </span>
    <span class="figures num">
      <strong>{formatCount(group.count)}</strong>
      <span class="small">{group.unread > 0 ? `${formatCount(group.unread)} ${t("unread", "sin leer")}` : ""}</span>
    </span>
    <span class="figures num">
      <span>{formatSize(group.sizeBytes)}</span>
      <span class="muted small">{formatDate(group.lastDate)}</span>
    </span>
  </button>
  <button
    type="button" class={["mark", { off: !group.pinned }]} onclick={onpin}
    title={group.pinned ? t("Pinned to the top. Click to unpin", "Fijado arriba. Pulsa para soltarlo") : t("Pin to the top", "Fijar arriba")}
    aria-label="{group.pinned ? t('Unpin', 'Dejar de fijar') : t('Pin', 'Fijar')} {label}"
  ><Icon name="pin" filled={group.pinned} /></button>
  <button
    type="button" class={["mark", { off: !group.protected }]} onclick={onprotect}
    title={group.protected ? t("Protected: bulk actions do not affect it", "Protegido: ninguna acción en bloque lo afecta") : t("Protect", "Proteger")}
    aria-label="{group.protected ? t('Unprotect', 'Dejar de proteger') : t('Protect', 'Proteger')} {label}"
  ><Icon name={group.protected ? "lock" : "unlock"} /></button>
</li>

<style>
  li {
    position: absolute; left: 0; right: 0; height: 48px;
    display: flex; align-items: center; gap: 8px; padding: 0 8px;
    border-bottom: 1px solid var(--border); background: var(--surface);
  }
  li.checked, li.focused { background: var(--selected); }
  li.focused { box-shadow: inset 3px 0 0 var(--accent); }
  input { flex: none; margin: 0 4px; }
  .expand { flex: none; width: 24px; padding: 0; margin-right: -4px; color: var(--muted); border-color: transparent; background: none; }
  .expand.unfolded :global(svg) { transform: rotate(90deg); }
  .avatar {
    flex: none; display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%;
    font-size: 13px; font-weight: 600; color: light-dark(hsl(var(--hue) 55% 28%), hsl(var(--hue) 60% 82%));
    background: light-dark(hsl(var(--hue) 55% 88%), hsl(var(--hue) 30% 28%));
  }
  @container (max-width: 520px) { .avatar { display: none; } }
  .child .avatar { width: 22px; height: 22px; font-size: 11px; }
  li.child { padding-left: 32px; }
  .open {
    flex: 1; min-width: 0; height: 100%; padding: 0; border: 0; border-radius: 0; background: none;
    display: grid; grid-template-columns: minmax(0, 1fr) 72px 80px; gap: 8px; align-items: center;
    text-align: left; line-height: 1.3;
  }
  .open:focus-visible { outline-offset: -2px; }
  .who, .figures { display: flex; flex-direction: column; min-width: 0; }
  .figures { align-items: flex-end; white-space: nowrap; }
  .line { display: flex; gap: 6px; align-items: baseline; min-width: 0; }
  .name, .address { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name { font-weight: 500; }
  .small { font-size: 12px; min-height: 16px; }
  .badge {
    flex: none; white-space: nowrap; padding: 0 5px; font-size: 11px; color: var(--accent);
    border: 1px solid currentColor; border-radius: 4px;
  }
  .mark { flex: none; width: 28px; padding: 0; margin-left: -4px; border-color: transparent; background: none; color: var(--accent); }
  .mark.off { opacity: 0; color: var(--muted); }
  li:hover .mark, .mark:focus-visible { opacity: 1; }
</style>
