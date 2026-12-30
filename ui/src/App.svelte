<script lang="ts">
  import { onMount } from "svelte";
  import TopBar from "./accounts/TopBar.svelte";
  import Welcome from "./accounts/Welcome.svelte";
  import type { Backend } from "./lib/api";
  import { errorText } from "./lib/format";
  import { provideSession, Session } from "./lib/session.svelte";
  import { t } from "./lib/locale.svelte";
  import MessagesPanel from "./messages/MessagesPanel.svelte";
  import OperationsBar from "./operations/OperationsBar.svelte";
  import SendersPanel from "./senders/SendersPanel.svelte";

  let { backend }: { backend: Backend } = $props();
  // The backend does not change during the app's life.
  // svelte-ignore state_referenced_locally
  const session = provideSession(new Session(backend));
  let ready = $state(false);
  let failure = $state<string | null>(null);

  onMount(() => {
    let stop = () => {};
    session.start().then(
      (unlisten) => {
        stop = unlisten;
        ready = true;
        // The startup sync may have begun before we could listen: this repeats its event.
        backend.syncNow().catch(() => {});
      },
      (error) => { failure = errorText(error); },
    );
    const update = () => session.updatePeriod();
    const timer = setInterval(update, 30_000);
    document.addEventListener("visibilitychange", update);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", update);
      stop();
    };
  });
</script>

{#if failure}
  <p class="error" role="alert">{failure}</p>
{:else if ready && session.accounts.length === 0}
  <Welcome />
{:else if ready}
  <div class="layout">
    <header><TopBar /></header>
    <section aria-label={t("Senders", "Remitentes")}><SendersPanel /></section>
    <section aria-label={t("Emails", "Correos")}><MessagesPanel /></section>
    <footer><OperationsBar /></footer>
  </div>
{/if}

<style>
  .layout {
    display: grid; height: 100%;
    grid-template: auto minmax(0, 1fr) auto / minmax(420px, 1fr) minmax(380px, 1fr);
  }
  header, footer { grid-column: 1 / -1; }
  /* The top bar is always Ink: `dark` makes every light-dark() inside resolve to the dark value. */
  header { color-scheme: dark; background: var(--bg); color: var(--text); }
  section { min-width: 0; min-height: 0; overflow: hidden; border-top: 1px solid var(--border); }
  section + section { border-left: 1px solid var(--border); }
</style>
