<!-- Solo para pruebas: monta el panel con una sesión dada. -->
<script lang="ts">
  import { provideSession, type Session } from "../lib/session.svelte";
  import MessagesPanel from "./MessagesPanel.svelte";

  let { session }: { session: Session } = $props();
  // svelte-ignore state_referenced_locally
  provideSession(session);
</script>

<MessagesPanel />
