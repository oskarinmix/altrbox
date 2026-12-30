<!-- Tests only: provides the session through context. -->
<script lang="ts">
  import type { Component } from "svelte";
  import { provideSession, type Session } from "../lib/session.svelte";

  let { session, component: Child, props }: { session: Session; component: Component<any>; props: object } = $props();
  // svelte-ignore state_referenced_locally
  provideSession(session);
</script>

<Child {...props} />
