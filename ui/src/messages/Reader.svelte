<script lang="ts">
  import { onMount } from "svelte";
  import type { Backend, MessageRow, OpenedMessage } from "../lib/api";
  import { errorText, formatDate, formatSize } from "../lib/format";
  import { mailDocument } from "./mailDocument";

  // Se crea uno por correo (`{#key}`): una respuesta atrasada no alcanza a otro.
  let { backend, message, onback }: { backend: Backend; message: MessageRow; onback: () => void } = $props();

  let content = $state.raw<OpenedMessage["content"] | null>(null);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let loadingImages = $state(false);
  let imagesLoaded = $state(false);
  let destination = $state("");
  let back: HTMLButtonElement;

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

  /** El evento viene de otro documento: no sirve `instanceof Element`. */
  const linkOf = (event: Event) =>
    (event.target as Partial<Element> | null)?.closest?.("[data-href], a[href], area[href]") ?? null;
  const urlOf = (link: Element) => link.getAttribute("data-href") ?? link.getAttribute("href") ?? "";

  async function follow(event: Event) {
    const link = linkOf(event);
    if (!link) return;
    event.preventDefault();
    const url = link.getAttribute("data-href");
    // Solo el clic principal y Enter abren.
    if (!url || event.type === "auxclick") return;
    notice = null;
    try {
      await backend.openExternal(url);
    } catch (error) {
      notice = errorText(error);
    }
  }
  const onkey = (event: KeyboardEvent) => {
    if (event.key === "Enter") void follow(event);
    if (event.key === "Escape") onback();
  };
  const show = (event: Event) => {
    const link = linkOf(event);
    if (link) destination = urlOf(link);
  };
  const hide = (event: Event) => {
    if (linkOf(event)) destination = "";
  };

  function listen(event: Event) {
    const doc = (event.currentTarget as HTMLIFrameElement).contentDocument;
    if (!doc) return;
    destination = "";
    doc.addEventListener("click", follow);
    doc.addEventListener("auxclick", follow);
    doc.addEventListener("keydown", onkey);
    doc.addEventListener("mouseover", show);
    doc.addEventListener("mouseout", hide);
    doc.addEventListener("focusin", show);
    doc.addEventListener("focusout", hide);
  }

  onMount(() => {
    back.focus();
    void open();
  });
</script>

<svelte:window onkeydown={(event) => event.key === "Escape" && !event.defaultPrevented && !document.querySelector("dialog[open]") && onback()} />

<article>
  <header>
    <button bind:this={back} onclick={onback}>Volver</button>
    <h3>{message.subject || "(sin asunto)"}</h3>
    <p class="muted">
      {message.name ?? ""}
      {message.address ? `<${message.address}>` : "Remitente desconocido"} · {formatDate(message.date)}
    </p>
    {#if message.transactional}<p class="warning">⚠ Parece un recibo, pedido o código.</p>{/if}
    {#if content && content.remoteImages.length > 0 && !imagesLoaded}
      <button disabled={loadingImages} onclick={loadImages}>Cargar imágenes</button>
    {/if}
    {#if notice}<p class="error" role="alert">{notice}</p>{/if}
  </header>

  {#if failure}
    <div class="state">
      <p class="error" role="alert">{failure}</p>
      <button onclick={open}>Reintentar</button>
    </div>
  {:else if srcdoc === null}
    <p class="state muted">Abriendo…</p>
  {:else}
    <iframe title="Contenido del correo" sandbox="allow-same-origin" {srcdoc} onload={listen}></iframe>
  {/if}

  <p class="destination muted" role="status">{destination}</p>

  {#if content && content.attachments.length > 0}
    <ul aria-label="Adjuntos">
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
  /* Los correos suponen fondo blanco. */
  iframe { flex: 1; width: 100%; min-height: 0; border: 0; background: #fff; color-scheme: light; }
  .state { flex: 1; padding: 12px; margin: 0; }
  .destination { margin: 0; padding: 2px 12px; min-height: 1.6em; overflow-wrap: anywhere; font-size: 12px; }
  ul { list-style: none; margin: 0; padding: 8px 12px; border-top: 1px solid var(--border); max-height: 25%; overflow: auto; }
</style>
