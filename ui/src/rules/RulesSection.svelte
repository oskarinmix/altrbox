<!-- The list of rules in Settings. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { Rule } from "../lib/api";
  import { errorText, formatCount } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { useSession } from "../lib/session.svelte";
  import { t } from "../lib/locale.svelte";
  import RuleDialog from "./RuleDialog.svelte";
  import { isBlock, ruleSentence } from "./rules";

  const { backend } = useSession();

  let rules = $state.raw<Rule[] | null>(null);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  /** `null`: closed; `rule: null`: a new one. */
  let editing = $state.raw<{ rule: Rule | null } | null>(null);
  let deleting = $state<number | null>(null);
  let section: HTMLElement;

  async function load() {
    try {
      rules = await backend.listRules();
    } catch (error) {
      failure = errorText(error);
    }
  }
  onMount(() => void load());

  const focus = async (selector: string) => {
    await tick();
    section.querySelector<HTMLElement>(selector)?.focus();
  };

  async function change(work: () => Promise<unknown>) {
    busy = true;
    failure = notice = null;
    try {
      await work();
    } catch (error) {
      failure = errorText(error);
    }
    await load();
    busy = false;
  }

  const toggle = async ({ id, applied: _, ...draft }: Rule) => {
    await change(() => backend.saveRule(id, { ...draft, enabled: !draft.enabled }));
    await focus(`[data-toggle="${id}"]`);
  };

  async function remove(rule: Rule) {
    await change(() => backend.deleteRule(rule.id));
    deleting = null;
    await focus("[data-new]");
  }

  function cancel(id: number) {
    deleting = null;
    void focus(`[data-delete="${id}"]`);
  }
  function ask(id: number) {
    deleting = id;
    void focus("[data-cancel]");
  }

  function closed(done?: string) {
    editing = null;
    notice = done ?? null;
    void load();
  }
</script>

<section bind:this={section} aria-labelledby="rules-title">
  <h3 id="rules-title">{t("Rules", "Reglas")}</h3>
  {#if rules?.length === 0}
    <p class="muted">{t("No rules yet. A rule labels, archives or trashes new emails for you.", "Aún no hay reglas. Una regla etiqueta, archiva o borra por ti lo que llega.")}</p>
  {:else if rules}
    <ul aria-label={t("Rules", "Reglas")}>
      {#each rules as rule (rule.id)}
        {const sentence = $derived(ruleSentence(rule))}
        <li>
          {#if deleting === rule.id}
            <!-- Escape cancels the deletion, it does not close Settings. -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="confirm" onkeydown={(event) => { if (event.key === "Escape") { event.preventDefault(); cancel(rule.id); } }}>
              <span>{t("Delete this rule? Emails already changed stay as they are.", "¿Borrar esta regla? Lo que ya se hizo se queda como está.")} <span class="muted">{sentence}</span></span>
              <button data-cancel disabled={busy} onclick={() => cancel(rule.id)}>{t("Cancel", "Cancelar")}</button>
              <button class="danger" disabled={busy} onclick={() => remove(rule)}>{t("Delete rule", "Borrar regla")}</button>
            </div>
          {:else}
            <input
              type="checkbox" data-toggle={rule.id} checked={rule.enabled} disabled={busy} onchange={() => toggle(rule)}
              aria-label={t(`On: ${sentence}`, `Activada: ${sentence}`)} title={rule.enabled ? t("On", "Activada") : t("Off", "Desactivada")}
            />
            <span class={["what", { off: !rule.enabled }]}>
              <span>{sentence}</span>
              <span class="muted small num">
                {rule.enabled ? "" : `${t("Off", "Desactivada")} · `}{t(`Applied to ${formatCount(rule.applied)} new ${rule.applied === 1 ? "email" : "emails"}`, `Aplicada a ${formatCount(rule.applied)} ${rule.applied === 1 ? "correo nuevo" : "correos nuevos"}`)}
              </span>
            </span>
            <button disabled={busy} onclick={() => (editing = { rule })} aria-label={t(`Edit: ${sentence}`, `Editar: ${sentence}`)}>
              {t("Edit", "Editar")}
            </button>
            {#if isBlock(rule)}
              <button disabled={busy} onclick={() => change(() => backend.deleteRule(rule.id)).then(() => focus("[data-new]"))} aria-label={t(`Unblock ${rule.senders.join(", ")}`, `Desbloquear ${rule.senders.join(", ")}`)}>
                <Icon name="unlock" /> {t("Unblock", "Desbloquear")}
              </button>
            {:else}
              <button class="icon" data-delete={rule.id} disabled={busy} onclick={() => ask(rule.id)} title={t("Delete rule", "Borrar regla")} aria-label={t(`Delete: ${sentence}`, `Borrar: ${sentence}`)}>
                <Icon name="trash" />
              </button>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if notice}<p class="muted" role="status">{notice}</p>{/if}
  {#if failure}<p class="error" role="alert">{failure}</p>{/if}
  <button data-new onclick={() => (editing = { rule: null })}><Icon name="bolt" /> {t("New rule", "Nueva regla")}</button>
</section>

{#if editing}
  <RuleDialog {backend} rule={editing.rule} onclose={closed} />
{/if}

<style>
  section { margin: 16px 0; }
  h3 { margin: 0 0 4px; font-size: 13px; color: var(--muted); font-weight: 600; }
  p { margin: 4px 0 8px; }
  ul { list-style: none; margin: 0 0 12px; padding: 0; }
  li { display: flex; align-items: center; gap: 8px; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .what { display: flex; flex: 1; flex-direction: column; min-width: 0; overflow-wrap: anywhere; }
  .off > :first-child { color: var(--muted); }
  .small { font-size: 12px; }
  .confirm { display: flex; flex: 1; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  .confirm > span { flex: 1 0 100%; overflow-wrap: anywhere; }
</style>
