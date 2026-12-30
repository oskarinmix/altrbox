<script lang="ts">
  import { onMount } from "svelte";
  import type { Backend } from "../lib/api";
  import { formatCount } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/locale.svelte";

  interface Props {
    backend: Backend;
    accountIds: number[] | null;
    /** How many emails will be labeled. */
    count: number;
    onclose: () => void;
    onpick: (label: string) => void;
  }
  let { backend, accountIds, count, onclose, onpick }: Props = $props();

  let name = $state("");
  /** `null`: not arrived yet. */
  let labels = $state.raw<string[] | null>(null);
  let failed = $state(false);
  let dialog: HTMLDialogElement;
  let input: HTMLInputElement;

  const wanted = $derived(name.trim());
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const existing = $derived(labels?.find((label) => same(label, wanted)));
  /** With one already chosen, all stay visible so it can be changed. */
  const shown = $derived(
    existing ? labels! : (labels ?? []).filter((label) => label.toLowerCase().includes(wanted.toLowerCase())),
  );

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (wanted) onpick(existing ?? wanted);
  }

  function dismiss(event?: Event) {
    event?.preventDefault();
    onclose();
  }

  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    input.focus();
    backend.listLabels(accountIds).then(
      (list) => (labels = list),
      () => (failed = true),
    );
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  });
</script>

<dialog bind:this={dialog} aria-labelledby="label-title" oncancel={dismiss}>
  <form onsubmit={submit}>
    <h2 id="label-title">
      {t(
        `Label ${formatCount(count)} ${count === 1 ? "email" : "emails"}`,
        `Etiquetar ${formatCount(count)} ${count === 1 ? "correo" : "correos"}`,
      )}
    </h2>
    <p class="muted">{t("The label is added in Gmail. Nothing is moved or deleted.", "La etiqueta se añade en Gmail. No se mueve ni se borra nada.")}</p>
    <input
      type="text" bind:this={input} bind:value={name} maxlength="225" autocomplete="off"
      aria-label={t("Label name", "Nombre de la etiqueta")}
      placeholder={t("Choose a label or type a new one", "Elige una etiqueta o escribe una nueva")}
    />
    {#if failed}
      <p class="muted" role="status">{t("Could not load your labels. You can type the name.", "No se pudieron cargar tus etiquetas. Puedes escribir el nombre.")}</p>
    {:else if labels === null}
      <p class="muted" role="status">{t("Loading your labels…", "Cargando tus etiquetas…")}</p>
    {:else if shown.length > 0}
      <ul aria-label={t("Your labels", "Tus etiquetas")}>
        {#each shown as label (label)}
          <li>
            <button type="button" aria-pressed={label === existing} onclick={() => (name = label)}>
              <Icon name={label === existing ? "check" : "tag"} /> <span>{label}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="actions">
      <button type="button" onclick={() => dismiss()}>{t("Cancel", "Cancelar")}</button>
      <button class="primary" disabled={!wanted}>
        {wanted && labels && !existing ? t("Create and label", "Crear y etiquetar") : t("Add label", "Etiquetar")}
      </button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(420px, 90vw); max-height: 85vh; padding: 20px; color: var(--text);
    background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-lg);
  }
  dialog::backdrop { background: rgb(0 0 0 / 0.4); }
  form { display: flex; flex-direction: column; gap: 10px; }
  h2, p, ul { margin: 0; }
  h2 { font-size: 18px; }
  ul { max-height: 240px; padding: 0; overflow: auto; list-style: none; border: 1px solid var(--border); border-radius: var(--radius); }
  li button { justify-content: flex-start; width: 100%; background: none; border: 0; border-radius: 0; text-align: left; }
  li button:hover, li button[aria-pressed="true"] { background: var(--selected); }
  li button:focus-visible { outline-offset: -2px; }
  li span { overflow-wrap: anywhere; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
