<script lang="ts">
  // Tests only: puts the session in the panel's context.
  import { provideSession, type Session } from "../lib/session.svelte";
  import SendersPanel from "./SendersPanel.svelte";

  let { session }: { session: Session } = $props();
  // The session does not change during the test.
  // svelte-ignore state_referenced_locally
  provideSession(session);
</script>

<SendersPanel />
