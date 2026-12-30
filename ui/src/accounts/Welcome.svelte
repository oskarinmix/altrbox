<script lang="ts">
  import Logo from "../brand/Logo.svelte";
  import AccountForm from "./AccountForm.svelte";
  import LanguageSelect from "./LanguageSelect.svelte";
  import { t } from "../lib/locale.svelte";
</script>

<main>
  <div class="hero">
    <Logo width={180} />
    <p class="tagline" lang="en">Not your ordinary inbox.</p>
    <ul>
      <li>{t("Groups your mail by sender.", "Agrupa tu correo por remitente.")}</li>
      <li>{t("Clean up in bulk, archive, block and set rules.", "Limpia en bloque, archiva, bloquea y crea reglas.")}</li>
      <li>{t("Never deletes anything permanently. No servers, no telemetry.", "Nunca borra nada de forma definitiva. Sin servidores ni telemetría.")}</li>
    </ul>
  </div>
  <div class="setup">
    <div class="column">
      <h1>{t("Add your Gmail account", "Añade tu cuenta de Gmail")}</h1>
      <AccountForm />
      <div class="language"><LanguageSelect /></div>
    </div>
  </div>
</main>

<style>
  main { display: grid; grid-template: minmax(0, 1fr) / minmax(0, 5fr) minmax(0, 6fr); height: 100%; }
  .hero, .setup { overflow: auto; min-height: 0; }
  .hero {
    color-scheme: dark; background: var(--bg); color: var(--text);
    display: flex; flex-direction: column; justify-content: safe center; gap: 32px; padding: 40px;
    border-right: 1px solid var(--border);
  }
  /* The column scrolls: nothing inside may shrink. */
  .hero > :global(*) { flex: none; }
  .tagline { margin: 0; max-width: 9em; font-size: clamp(36px, 5vw, 60px); font-weight: 700; line-height: 1.05; letter-spacing: -0.04em; text-wrap: balance; }
  ul { display: grid; gap: 12px; margin: 0; padding: 0; list-style: none; max-width: 34em; }
  li { padding-left: 20px; position: relative; }
  li::before { content: ""; position: absolute; left: 0; top: 0.45em; width: 8px; height: 8px; border-radius: 2px; background: var(--fill); }
  .setup { display: flex; flex-direction: column; justify-content: safe center; padding: 24px 32px; }
  .column { flex: none; width: 100%; max-width: 440px; margin: 0 auto; }
  .language { margin-top: 16px; }
  h1 { margin: 0 0 8px; font-size: 1.4rem; }
  @media (max-width: 720px) {
    main { display: block; height: 100%; overflow: auto; }
    .hero, .setup { overflow: visible; }
  }
</style>
