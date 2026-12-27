<script lang="ts">
  // Solo para pruebas: pone la sesión en el contexto del panel.
  import { provideSession, type Session } from "../lib/session.svelte";
  import SendersPanel from "./SendersPanel.svelte";

  let { session }: { session: Session } = $props();
  // La sesión no cambia durante la prueba.
  // svelte-ignore state_referenced_locally
  provideSession(session);
</script>

<SendersPanel />
