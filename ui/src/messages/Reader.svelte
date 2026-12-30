<script lang="ts">
  import { onMount } from "svelte";
  import type { Backend, MessageRow, OpenedMessage } from "../lib/api";
  import { errorText, formatDate, formatSize } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/locale.svelte";
  import { mailDocument } from "./mailDocument";

  // One is created per email (`{#key}`): a late response cannot reach another.
  let { backend, message, onback }: { backend: Backend; message: MessageRow; onback: () => void } = $props();

  let content = $state.raw<OpenedMessage["content"] | null>(null);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let loadingImages = $state(false);
  let imagesLoaded = $state(false);
  let destination = $state("");
  let back: HTMLButtonElement;
  let frame = $state<HTMLIFrameElement>();

  const srcdoc = $derived(content === null ? null : mailDocument(content.html));

  async function open() {
    failure = null;
    try {
      content = (await backend.openMessage(message.id)).content;
    } catch (error) {
      failure = errorText(error);
    }
  }

  async function loadImages() {
    loadingImages = true;
    notice = null;
    try {
      const html = await backend.loadRemoteImages(message.id);
      content = { ...content!, html };
      imagesLoaded = true;
    } catch (error) {
      notice = errorText(error);
    }
    loadingImages = false;
  }

  async function follow(url: string) {
    notice = null;
    try {
      await backend.openExternal(url);
    } catch (error) {
      notice = errorText(error);
    }
  }

  /** Notices from the `mailDocument` script. Only those from this frame count. */
  function onmessage(event: MessageEvent) {
    if (!frame || event.source !== frame.contentWindow) return;
    const { mail, url } = (event.data ?? {}) as { mail?: unknown; url?: unknown };
    if (mail === "escape") return onback();
    if (typeof url !== "string") return;
    if (mail === "open") void follow(url);
    if (mail === "show") destination = url;
    if (mail === "hide") destination = "";
  }

  onMount(() => {
    back.focus();
    void open();
  });
</script>

<svelte:window {onmessage} onkeydown={(event) => event.key === "Escape" && !event.defaultPrevented && !document.querySelector("dialog[open]") && onback()} />

<article>
  <header>
    <button bind:this={back} onclick={onback}><Icon name="back" /> {t("Back", "Volver")}</button>
    <h3>{message.subject || t("(no subject)", "(sin asunto)")}</h3>
    <p class="muted">
      {message.name ?? ""}
      {message.address ? `<${message.address}>` : t("Unknown sender", "Remitente desconocido")} · {formatDate(message.date)}
    </p>
    {#if message.transactional}<p class="warning note"><Icon name="warning" size={14} /> {t("Looks like a receipt, order or code.", "Parece un recibo, pedido o código.")}</p>{/if}
    {#if content && content.remoteImages.length > 0 && !imagesLoaded}
      <button disabled={loadingImages} onclick={loadImages}><Icon name="image" /> {t("Load images", "Cargar imágenes")}</button>
    {/if}
    {#if notice}<p class="error" role="alert">{notice}</p>{/if}
  </header>

  {#if failure}
    <div class="state">
      <p class="error" role="alert">{failure}</p>
      <button onclick={open}>{t("Retry", "Reintentar")}</button>
    </div>
  {:else if srcdoc === null}
    <p class="state muted">{t("Opening…", "Abriendo…")}</p>
  {:else}
    <iframe bind:this={frame} title={t("Email content", "Contenido del correo")} sandbox="allow-scripts" {srcdoc}></iframe>
  {/if}

  <p class="destination muted" role="status">{destination}</p>

  {#if content && content.attachments.length > 0}
    <ul aria-label={t("Attachments", "Adjuntos")}>
      {#each content.attachments as attachment, i (i)}
        <li><span>{attachment.name}</span> <span class="muted num">{formatSize(attachment.size)}</span></li>
      {/each}
    </ul>
  {/if}
</article>

<style>
  article { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--bg); }
  header { padding: 8px 12px; border-bottom: 1px solid var(--border); }
  h3 { margin: 8px 0 0; font-size: 16px; overflow-wrap: anywhere; }
  header p { margin: 4px 0; overflow-wrap: anywhere; }
  .note { display: flex; align-items: center; gap: 6px; }
  /* Emails assume a white background. */
  iframe { flex: 1; width: 100%; min-height: 0; border: 0; background: #fff; color-scheme: light; }
  .state { flex: 1; padding: 12px; margin: 0; }
  .destination { margin: 0; padding: 2px 12px; min-height: 1.6em; overflow-wrap: anywhere; font-size: 12px; }
  ul { list-style: none; margin: 0; padding: 8px 12px; border-top: 1px solid var(--border); max-height: 25%; overflow: auto; }
</style>
