<script lang="ts">
  import type { GroupBy } from "../lib/api";

  interface Props {
    accountIds: number[] | null;
    groupBy: GroupBy;
    keys: string[];
    /** `alsoTrash`: el usuario quiere además mandar lo antiguo a la papelera. */
    onclose: (alsoTrash: boolean) => void;
  }
  let { keys, onclose }: Props = $props();
</script>

<dialog open>
  <p>{keys.length}</p>
  <button onclick={() => onclose(false)}>Cerrar</button>
</dialog>
