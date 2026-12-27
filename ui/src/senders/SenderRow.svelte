<script lang="ts">
  import type { GroupBy, SenderGroup } from "../lib/api";
  import { formatCount, formatDate, formatSize } from "../lib/format";

  interface Props {
    group: SenderGroup;
    groupBy: GroupBy;
    index: number;
    total: number;
    /** Distancia desde el inicio de la lista, en píxeles. */
    top: number;
    checked: boolean;
    focused: boolean;
    onmark: () => void;
    onopen: () => void;
    onprotect: () => void;
    onnavigate: (event: KeyboardEvent) => void;
  }
  let { group, groupBy, index, total, top, checked, focused, onmark, onopen, onprotect, onnavigate }: Props =
    $props();

  // Por dominio la clave es el dominio; los correos personales conservan la dirección.
  const isDomain = $derived(groupBy === "domain" && group.key !== "" && !group.key.includes("@"));
  const title = $derived(
    group.key === "" ? "Remitente desconocido" : isDomain ? group.key : (group.name ?? group.key),
  );
  const address = $derived(
    !isDomain ? group.key
    : group.addresses.length === 1 ? group.addresses[0]!
    : `${formatCount(group.addresses.length)} direcciones`,
  );
  const label = $derived(address ? `${title} ${address}` : title);
</script>

<li class={{ checked, focused }} style:top="{top}px" aria-posinset={index + 1} aria-setsize={total}>
  <input type="checkbox" {checked} onchange={onmark} aria-label="Marcar {label}" />
  <button
    type="button" class="open" data-index={index} onclick={onopen} onkeydown={onnavigate}
    aria-current={focused ? "true" : undefined} aria-label="Ver correos de {label}"
    aria-describedby="sender-{index}"
  >
    <span class="who" id="sender-{index}">
      <span class="line">
        <span class="name">{title}</span>
        {#if group.transactional}
          <span class="warning" role="img" title="Parecen recibos, pedidos o códigos"
            aria-label="Aviso: parecen recibos, pedidos o códigos">⚠</span>
        {/if}
      </span>
      <span class="line muted small">
        <span class="address">{address}</span>
        {#if group.canUnsubscribe}<span class="badge">baja</span>{/if}
        {#if group.unsubscribeRequestedAt !== null}
          <span class="badge">baja solicitada {formatDate(group.unsubscribeRequestedAt)}</span>
        {/if}
      </span>
    </span>
    <span class="figures num">
      <strong>{formatCount(group.count)}</strong>
      <span class="small">{group.unread > 0 ? `${formatCount(group.unread)} sin leer` : ""}</span>
    </span>
    <span class="figures num">
      <span>{formatSize(group.sizeBytes)}</span>
      <span class="muted small">{formatDate(group.lastDate)}</span>
    </span>
  </button>
  <button
    type="button" class={["lock", { off: !group.protected }]} onclick={onprotect}
    title={group.protected ? "Protegido: ninguna acción en bloque lo afecta" : "Proteger"}
    aria-label="{group.protected ? 'Dejar de proteger' : 'Proteger'} {label}"
  >{group.protected ? "🔒" : "🔓"}</button>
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
  .lock { flex: none; width: 32px; padding: 0; border-color: transparent; background: none; }
  .lock.off { opacity: 0.35; }
  .lock:hover, .lock:focus-visible { opacity: 1; }
</style>
