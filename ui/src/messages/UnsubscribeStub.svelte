<!-- Solo para pruebas: sustituye al diálogo de bajas. -->
<script lang="ts">
  import type { GroupBy } from "../lib/api";

  interface Props {
    accountIds: number[] | null;
    groupBy: GroupBy;
    keys: string[];
    onclose: (alsoTrash: boolean) => void;
  }
  let { keys, onclose }: Props = $props();
</script>

<p data-testid="baja">{keys.join(",")}</p>
<button onclick={() => onclose(true)}>Mandar lo antiguo</button>
<button onclick={() => onclose(false)}>Cerrar baja</button>
