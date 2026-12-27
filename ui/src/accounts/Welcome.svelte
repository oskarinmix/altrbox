<script lang="ts">
  import AccountForm from "./AccountForm.svelte";
</script>

<main>
  <h1>Añade tu cuenta de Gmail</h1>
  <p>Grust agrupa tu correo por remitente para que lo limpies. Nunca borra nada de forma definitiva.</p>
  <AccountForm />
</main>

<style>
  main { max-width: 480px; max-height: 100%; overflow: auto; margin: 0 auto; padding: 32px 20px; }
  h1 { font-size: 1.4rem; }
</style>
