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
  // El backend no cambia durante la vida de la app.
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
        // La del arranque pudo empezar antes de poder escucharla: esto repite su aviso.
        backend.syncNow().catch(() => {});
      },
      (error) => { failure = errorText(error); },
    );
    const checkDay = () => session.checkDay();
    const timer = setInterval(checkDay, 30_000);
    document.addEventListener("visibilitychange", checkDay);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", checkDay);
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
  section { min-width: 0; min-height: 0; overflow: hidden; border-top: 1px solid var(--border); }
  section + section { border-left: 1px solid var(--border); }
</style>
