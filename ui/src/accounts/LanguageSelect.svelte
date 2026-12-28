<script lang="ts">
  import { locale, t } from "../lib/locale.svelte";
</script>

<label>
  {t("Language", "Idioma")}
  <select bind:value={locale.current}>
    <option value="en" lang="en">English</option>
    <option value="es" lang="es">Español</option>
  </select>
</label>

<style>
  label { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
</style>
