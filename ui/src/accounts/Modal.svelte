<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    /** While true, Escape does not close it. */
    busy?: boolean;
    children: Snippet;
  }
  let { title, onclose, busy = false, children }: Props = $props();
  const id = $props.id();
  let dialog: HTMLDialogElement;
  let gone = false;

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-focus]")?.focus();
    const element = dialog;
    return () => {
      gone = true;
      element.close();
      opener?.focus();
    };
  });

  function cancel(event: Event) {
    event.preventDefault();
    if (!busy) onclose();
  }
  /** The browser may close it on its own if Escape is pressed twice. */
  function closed() {
    if (gone) return;
    if (busy) dialog.showModal();
    else onclose();
  }
</script>

<dialog bind:this={dialog} aria-labelledby={id} oncancel={cancel} onclose={closed}>
  <h2 {id}>{title}</h2>
  {@render children()}
</dialog>

<style>
  dialog {
    width: min(480px, calc(100% - 32px)); max-height: calc(100% - 32px); overflow: auto;
    /* A dialog opened from the Ink top bar goes back to the user's theme. */
    color-scheme: light dark;
    padding: 20px; background: var(--surface); color: var(--text);
    border: 1px solid var(--border); border-radius: var(--radius-lg);
  }
  dialog::backdrop { background: rgb(0 0 0 / 0.4); }
  h2 { margin: 0 0 12px; font-size: 1.15rem; }
</style>
