<script lang="ts">
  import type { Account } from "../lib/api";
  import { errorText } from "../lib/format";
  import { useSession } from "../lib/session.svelte";
  import AccountForm from "./AccountForm.svelte";
  import Modal from "./Modal.svelte";

  const session = useSession();

  type Open = { type: "add" } | { type: "reconnect"; account: Account } | { type: "remove" };
  let dialog = $state<Open | null>(null);
  let busy = $state(false);
  let removeId = $state<number | null>(null);
  let failure = $state<string | null>(null);
  let removeFailure = $state<string | null>(null);

  const broken = $derived(session.accounts.filter((a) => a.status === "needsReconnect"));
  const scanning = $derived(
    session.accounts
      .filter((a) => a.status === "ok" && (session.accountId === null || a.id === session.accountId))
      .map((a) => session.progress[a.id])
      .filter((p) => p !== undefined && !p.finished),
  );
  const percent = $derived.by(() => {
    const total = scanning.reduce((sum, p) => sum + p!.total, 0);
    const analyzed = scanning.reduce((sum, p) => sum + p!.analyzed, 0);
    return total > 0 ? Math.min(100, Math.floor((analyzed * 100) / total)) : null;
  });

  const close = () => (dialog = null);

  async function sync() {
    failure = null;
    try {
      await session.backend.syncNow();
    } catch (error) {
      failure = errorText(error);
    }
  }

  function askRemove() {
    removeId = session.accountId;
    removeFailure = null;
    dialog = { type: "remove" };
  }

  async function remove() {
    if (removeId === null) return;
    busy = true;
    removeFailure = null;
    try {
      await session.backend.removeAccount(removeId);
      session.clearSelection();
      await session.reloadAccounts();
      close();
    } catch (error) {
      removeFailure = errorText(error);
    } finally {
      busy = false;
    }
  }
</script>

<div class="bar">
  <label>
    Cuenta
    <select bind:value={session.accountId} onchange={() => session.clearSelection()}>
      <option value={null}>Todas</option>
      {#each session.accounts as account (account.id)}
        <option value={account.id}>{account.email}</option>
      {/each}
    </select>
  </label>

  {#if scanning.length > 0}
    <span class="progress">
      <span class="num">{percent === null ? "Analizando…" : `Analizando ${percent} %`}</span>
      <progress max="100" value={percent} aria-label="Análisis del buzón"></progress>
    </span>
  {/if}

  <span class="actions">
    <button onclick={sync}>Actualizar</button>
    <button onclick={() => (dialog = { type: "add" })}>Añadir cuenta</button>
    <button onclick={askRemove}>Quitar cuenta</button>
  </span>
</div>

{#if failure}<p class="error note" role="alert">{failure}</p>{/if}

<div aria-live="polite">
  {#each broken as account (account.id)}
    <p class="note">
      <span class="warning">Gmail ya no acepta la contraseña de {account.email}. Lo guardado sigue visible.</span>
      <button onclick={() => (dialog = { type: "reconnect", account })}>Reconectar {account.email}</button>
    </p>
  {/each}
</div>

{#if dialog?.type === "add"}
  <Modal title="Añadir cuenta" onclose={close} {busy}>
    <AccountForm bind:busy ondone={close} oncancel={close} />
  </Modal>
{:else if dialog?.type === "reconnect"}
  <Modal title="Reconectar cuenta" onclose={close} {busy}>
    <AccountForm account={dialog.account} bind:busy ondone={close} oncancel={close} />
  </Modal>
{:else if dialog?.type === "remove"}
  <Modal title="Quitar cuenta" onclose={close} {busy}>
    <label>
      Cuenta que se quita
      <select bind:value={removeId} disabled={busy}>
        <option value={null} disabled>Elige una cuenta</option>
        {#each session.accounts as account (account.id)}
          <option value={account.id}>{account.email}</option>
        {/each}
      </select>
    </label>
    <p>
      Se borran de este equipo su contraseña y sus datos. <strong>En Gmail no se toca nada</strong>: tus
      correos siguen ahí.
    </p>
    {#if removeFailure}<p class="error" role="alert">{removeFailure}</p>{/if}
    <div class="buttons">
      <button data-focus onclick={close} disabled={busy}>Cancelar</button>
      <button class="danger" onclick={remove} disabled={busy || removeId === null}>Quitar de Grust</button>
    </div>
  </Modal>
{/if}

<style>
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 8px 12px; }
  .progress { display: flex; align-items: center; gap: 8px; }
  progress { accent-color: var(--accent); }
  .actions { display: flex; gap: 8px; margin-left: auto; }
  .note { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0; padding: 0 12px 8px; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; }
</style>
