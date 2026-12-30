<script lang="ts">
  import AccountForm from "./AccountForm.svelte";
  import LanguageSelect from "./LanguageSelect.svelte";
  import { t } from "../lib/locale.svelte";
</script>

<main>
  <h1>{t("Add your Gmail account", "Añade tu cuenta de Gmail")}</h1>
  <p>{t("Altrbox groups your mail by sender so you can clean it up. It never deletes anything permanently.", "Altrbox agrupa tu correo por remitente para que lo limpies. Nunca borra nada de forma definitiva.")}</p>
  <AccountForm />
  <LanguageSelect />
</main>

<style>
  main { max-width: 480px; max-height: 100%; overflow: auto; margin: 0 auto; padding: 32px 20px; }
  h1 { font-size: 1.4rem; }
</style>
