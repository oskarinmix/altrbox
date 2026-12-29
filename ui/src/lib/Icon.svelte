<script module lang="ts">
  /** Trazos sobre una cuadrícula de 24 × 24. */
  const PATHS = {
    archive: "M4 4h16a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM5 9v10a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9M10 13h4",
    back: "M19 12H5M11 6l-6 6 6 6",
    block: "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M5.6 5.6l12.8 12.8",
    bolt: "M13 3L5 14h6l-1 7 8-11h-6z",
    calendar: "M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM3 10h18M8 3v4M16 3v4",
    check: "M5 12l5 5L20 7",
    chevron: "M9 6l6 6-6 6",
    close: "M6 6l12 12M18 6L6 18",
    down: "M12 5v14M6 13l6 6 6-6",
    image: "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM21 16l-5-5-9 9M7.5 9.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0",
    lock: "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 11V7a4 4 0 0 1 8 0v4",
    mail: "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM3 7l9 6 9-6",
    mailOpen: "M3 10l9-7 9 7v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 10l9 6 9-6",
    mailOff: "M21 12V7a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h8M3 7l9 6 9-6M17 16l5 5M22 16l-5 5",
    pin: "M12 17v5M8 3h8M9 3v7l-4 4v3h14v-3l-4-4V3",
    plus: "M12 5v14M5 12h14",
    refresh: "M20 11a8 8 0 1 0-2.34 5.66M20 4v7h-7",
    search: "M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0M20 20l-4-4",
    settings: "M4 7h10M18 7h2M4 17h2M10 17h10M14 7a2 2 0 1 0 4 0a2 2 0 1 0-4 0M6 17a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
    star: "M12 3l2.7 5.8 6.3.8-4.6 4.3 1.2 6.2L12 17l-5.6 3.1 1.2-6.2L3 9.6l6.3-.8z",
    tag: "M3 11V5a2 2 0 0 1 2-2h6l10 10-8 8zM7.5 7.5v.01",
    trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
    unlock: "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 11V7a4 4 0 0 1 7.5-2",
    warning: "M12 4L2.5 20h19zM12 10v4M12 17v.01",
  };
  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  interface Props {
    name: IconName;
    size?: number;
    filled?: boolean;
  }
  /** Decorativo: el nombre accesible lo pone quien lo usa. */
  let { name, size = 16, filled = false }: Props = $props();
</script>

<svg
  viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" fill={filled ? "currentColor" : "none"}
  stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"
><path d={PATHS[name]} /></svg>

<style>
  svg { flex: none; display: block; }
</style>
