<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Modal from "../accounts/Modal.svelte";
  import type { AppError, Backend, MessageSearch, Rule, RuleAction, RuleDraft, RulePreview } from "../lib/api";
  import { errorText, formatCount, formatDate } from "../lib/format";
  import { t } from "../lib/locale.svelte";
  import { emails, parseSenders, personalDomains, ruleName, suspicious, wholeDomains } from "./rules";

  interface Props {
    backend: Backend;
    /** The one being edited. */
    rule?: Rule | null;
    /** What a new one opens with. */
    senders?: string[];
    search?: MessageSearch | null;
    /** Short version: block those senders. */
    block?: boolean;
    /** `done`: what was done, if anything was saved. */
    onclose: (done?: string) => void;
  }
  let { backend, rule = null, senders = [], search = null, block = false, onclose }: Props = $props();

  // The form starts from what there was on opening.
  // svelte-ignore state_referenced_locally
  const initial = { rule, senders, search, block };

  let sendersText = $state("");
  let text = $state("");
  let exclude = $state(false);
  let kind = $state<RuleAction["type"]>("organize");
  let label = $state("");
  let archive = $state(false);
  let markSeen = $state(false);
  let keepTransactional = $state(true);
  let enabled = $state(true);
  /** Also to the emails already there. */
  let apply = $state(false);

  function load(from: Rule | null, extra: string[]) {
    const action: RuleAction = from?.action
      ?? (initial.block ? { type: "trash", keepTransactional: false } : { type: "organize", label: null, archive: false, markSeen: false });
    sendersText = [...new Set([...(from?.senders ?? []), ...extra])].join("\n");
    const wanted = from ? from.search : initial.search;
    text = wanted?.text ?? "";
    exclude = wanted?.exclude ?? false;
    enabled = from?.enabled ?? true;
    kind = action.type;
    label = action.type === "organize" ? (action.label ?? "") : "";
    archive = action.type === "organize" && action.archive;
    markSeen = action.type === "organize" && action.markSeen;
    keepTransactional = action.type === "trash" ? action.keepTransactional : true;
    apply = initial.block;
  }
  load(initial.rule, initial.rule ? [] : initial.senders);

  let rules = $state.raw<Rule[]>([]);
  let labels = $state.raw<string[]>([]);
  /** The one chosen to add the senders to; `null`: a new one. */
  let target = $state<number | null>(null);
  /** Already saved: retrying does not duplicate it. */
  let savedId: number | null = initial.rule?.id ?? null;
  let saved = $state(false);
  let busy = $state(false);
  let failure = $state<string | null>(null);
  let applyFailure = $state<string | null>(null);
  /** Nothing is marked in red while typing. */
  let typing = $state(false);
  let submitted = $state(false);

  const parsed = $derived(parseSenders(sendersText));
  const wanted = $derived<MessageSearch | null>(text.trim() ? { text: text.trim(), exclude } : null);
  const acts = $derived(kind === "trash" || label.trim() !== "" || archive || markSeen);
  const complete = $derived(parsed.length > 0 || wanted !== null);
  const draft = $derived<RuleDraft>({
    enabled,
    senders: parsed,
    search: wanted,
    action: kind === "trash"
      ? { type: "trash", keepTransactional }
      : { type: "organize", label: label.trim() || null, archive, markSeen },
  });
  /** How many it affects does not depend on what is done to them, except for trash. */
  const asked = $derived(
    complete
      ? JSON.stringify({
          enabled: true,
          senders: parsed,
          search: wanted,
          action: kind === "trash" ? { type: "trash", keepTransactional } : { type: "organize", label: null, archive: false, markSeen: true },
        } satisfies RuleDraft)
      : null,
  );
  let answer = $state.raw<{ asked: string; preview?: RulePreview; error?: unknown } | null>(null);
  // Only the response to what is written now is valid.
  const current = $derived(answer && answer.asked === asked ? answer : null);
  const preview = $derived(current?.preview ?? null);
  const rejected = $derived((current?.error as Partial<AppError> | undefined)?.code === "invalid_input");
  const domains = $derived(wholeDomains(parsed));
  const addresses = $derived(domains.join() !== parsed.join());

  const sendersError = $derived.by(() => {
    if (!rejected) return null;
    const personal = kind === "trash" ? personalDomains(parsed) : [];
    if (personal.length)
      return t(
        `A whole personal domain (${personal.join(", ")}) cannot go to trash. Write the full address.`,
        `Un dominio personal entero (${personal.join(", ")}) no puede ir a la papelera. Escribe la dirección completa.`,
      );
    const bad = suspicious(parsed);
    if (bad.length)
      return t(`Not a sender: ${bad.join(", ")}. Use a domain or an email address.`, `No es un remitente: ${bad.join(", ")}. Usa un dominio o una dirección.`);
    return parsed.length
      ? t("One of these senders is not valid. Use a domain or an email address.", "Alguno de estos remitentes no vale. Usa un dominio o una dirección.")
      : null;
  });
  const textError = $derived(
    rejected && parsed.length === 0
      ? t("“Does not contain” alone would reach almost everything. Add a sender.", "Solo «No contiene» alcanzaría a casi todo. Añade un remitente.")
      : null,
  );
  /** Shown next to the label when nothing else explains the rejection. */
  const labelError = $derived(
    rejected && !sendersError && !textError && label.trim()
      ? t("Gmail does not allow that label name.", "Gmail no admite ese nombre de etiqueta.")
      : null,
  );

  /** How many already stored ones would be touched on saving. */
  const reach = $derived(preview?.total ?? 0);
  const ready = $derived(complete && acts && !rejected && !busy && (!apply || preview !== null || current?.error !== undefined));

  let first = true;
  $effect(() => {
    const request = asked;
    if (request === null) return;
    const timer = setTimeout(
      () => {
        backend.previewRule(JSON.parse(request) as RuleDraft).then(
          (result) => { if (request === asked) answer = { asked: request, preview: result }; },
          (error) => { if (request === asked) answer = { asked: request, error }; },
        );
      },
      untrack(() => (first ? 0 : 300)),
    );
    first = false;
    return () => clearTimeout(timer);
  });

  onMount(() => {
    void backend.listLabels(null).then((list) => (labels = list), () => {});
    if (!initial.rule && !initial.block && initial.senders.length > 0)
      void backend.listRules().then((list) => (rules = list.filter((r) => r.senders.length > 0)), () => {});
  });

  function choose() {
    const chosen = rules.find((r) => r.id === target) ?? null;
    savedId = chosen?.id ?? null;
    load(chosen, initial.senders);
  }

  function done(applied: number | null): string {
    if (initial.block)
      return applied
        ? t(`Blocked. ${emails(applied)} will go to trash; you can undo it below.`, `Bloqueado. ${emails(applied)} a la papelera; puedes deshacerlo abajo.`)
        : t("Blocked. New emails will go to trash while Altrbox is open.", "Bloqueado. Lo nuevo irá a la papelera con Altrbox abierto.");
    if (!applied) return t("Rule saved. It works while Altrbox is open.", "Regla guardada. Funciona con Altrbox abierto.");
    return kind === "trash"
      ? t(`Rule saved. ${emails(applied)} will go to trash; you can undo it below.`, `Regla guardada. ${emails(applied)} a la papelera; puedes deshacerlo abajo.`)
      : t(`Rule saved and applied to ${emails(applied)}.`, `Regla guardada y aplicada a ${emails(applied)}.`);
  }

  /** Saving and applying are two calls: if the second fails, the rule is already saved. */
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    submitted = true;
    if (!ready) return;
    busy = true;
    failure = applyFailure = null;
    const applying = apply && !(preview && preview.total === 0);
    try {
      savedId = (await backend.saveRule(savedId, $state.snapshot(draft) as RuleDraft)).id;
      saved = true;
    } catch (error) {
      if ((error as Partial<AppError>).code === "invalid_input") answer = { asked: asked!, error };
      else failure = errorText(error);
      busy = false;
      return;
    }
    let applied: number | null = null;
    if (applying)
      try {
        applied = await backend.applyRule(savedId);
      } catch (error) {
        applyFailure = (error as Partial<AppError>).code === "invalid_input"
          ? t("Gmail does not allow that label name.", "Gmail no admite ese nombre de etiqueta.")
          : errorText(error);
        busy = false;
        return;
      }
    onclose(done(applied));
  }

  const close = () => onclose(saved ? t("Rule saved. It works while Altrbox is open.", "Regla guardada. Funciona con Altrbox abierto.") : undefined);

  const title = $derived(
    initial.block ? t("Block", "Bloquear") : initial.rule ? t("Edit rule", "Editar regla") : t("New rule", "Nueva regla"),
  );
  const action = $derived.by(() => {
    if (applyFailure) return t("Try again", "Reintentar");
    const trashing = apply && kind === "trash" && reach > 0;
    if (initial.block) return trashing ? t(`Block and trash ${formatCount(reach)}`, `Bloquear y borrar ${formatCount(reach)}`) : t("Block", "Bloquear");
    return trashing ? t(`Save and trash ${formatCount(reach)}`, `Guardar y borrar ${formatCount(reach)}`) : t("Save rule", "Guardar regla");
  });
  const startAtSenders = initial.senders.length === 0 || initial.rule !== null;
</script>

<Modal {title} onclose={close} {busy}>
  <form onsubmit={submit} novalidate>
    {#if rules.length > 0 && !saved}
      <label class="field">
        {t("Add to", "Añadir a")}
        <select bind:value={target} onchange={choose} disabled={busy}>
          <option value={null}>{t("A new rule", "Una regla nueva")}</option>
          {#each rules as option (option.id)}
            <option value={option.id}>{ruleName(option)}</option>
          {/each}
        </select>
      </label>
      {#if target !== null && initial.search && initial.search.text !== text}
        <p class="muted small">{t(`The rule keeps its own text; “${initial.search.text}” is not added.`, `La regla conserva su texto; «${initial.search.text}» no se añade.`)}</p>
      {/if}
      {#if !enabled}
        <p class="warning small">{t("This rule is off. Turn it on in Settings to use it.", "Esta regla está desactivada. Actívala en Ajustes para usarla.")}</p>
      {/if}
    {/if}

    {#if initial.block}
      <p>{t("New emails from these senders will go to trash:", "Lo nuevo de estos remitentes irá a la papelera:")}</p>
      <ul class="who">
        {#each parsed as sender (sender)}<li>{sender}</li>{/each}
      </ul>
      {#if wanted}
        <p>
          {wanted.exclude
            ? t(`Only emails without “${wanted.text}”.`, `Solo los correos sin «${wanted.text}».`)
            : t(`Only emails with “${wanted.text}”.`, `Solo los correos con «${wanted.text}».`)}
        </p>
      {/if}
      {#if sendersError}<p class="error" role="alert">{sendersError}</p>{/if}
    {:else}
      <div class="field">
        <label for="rule-senders">{t("Senders", "Remitentes")}</label>
        <textarea
          id="rule-senders" rows="3" bind:value={sendersText} disabled={busy} data-focus={startAtSenders ? true : undefined}
          onfocus={() => (typing = true)} onblur={() => (typing = false)}
          aria-describedby="rule-senders-help" aria-invalid={sendersError !== null && (!typing || submitted)}
          placeholder={"mybank.com\nalerts@otherbank.com"} spellcheck="false" autocapitalize="off"
        ></textarea>
        <span id="rule-senders-help" class="muted small">
          {t("One per line. A domain covers all its addresses.", "Uno por línea. Un dominio incluye todas sus direcciones.")}
        </span>
        {#if sendersError}
          <span class={["small", !typing || submitted ? "error" : "muted"]} role={!typing || submitted ? "alert" : undefined}>{sendersError}</span>
        {/if}
        {#if addresses && !busy}
          <button type="button" class="link" onclick={() => (sendersText = domains.join("\n"))}>
            {t("Use the whole domain", "Usar el dominio entero")}
          </button>
        {/if}
      </div>

      <div class="field">
        <span id="rule-text-label">{t("Subject or sender text (optional)", "Texto del asunto o remitente (opcional)")}</span>
        <span class="row">
          <select bind:value={exclude} disabled={busy} aria-label={t("Text condition", "Condición del texto")}>
            <option value={false}>{t("Contains", "Contiene")}</option>
            <option value={true}>{t("Does not contain", "No contiene")}</option>
          </select>
          <input type="text" class="grow" bind:value={text} disabled={busy} aria-labelledby="rule-text-label" />
        </span>
        {#if textError}<span class="error small" role="alert">{textError}</span>{/if}
      </div>

      <fieldset disabled={busy}>
        <legend>{t("What to do", "Qué hacer")}</legend>
        <label><input type="radio" value="organize" bind:group={kind} onchange={() => (apply = false)} /> {t("Organize", "Organizar")}</label>
        <label><input type="radio" value="trash" bind:group={kind} onchange={() => (apply = false)} /> {t("Move to trash", "Mandar a la papelera")}</label>
        {#if kind === "organize"}
          <label class="field wide">
            {t("Add label", "Poner etiqueta")}
            <input
              type="text" bind:value={label} list="rule-labels" maxlength="225" autocomplete="off"
              data-focus={startAtSenders ? undefined : true} placeholder={t("Banks", "Bancos")}
            />
          </label>
          <datalist id="rule-labels">
            {#each labels as name (name)}<option value={name}></option>{/each}
          </datalist>
          {#if labelError}<span class="error small wide" role="alert">{labelError}</span>{/if}
          <label><input type="checkbox" bind:checked={archive} /> {t("Archive", "Archivar")}</label>
          <label><input type="checkbox" bind:checked={markSeen} /> {t("Mark as opened", "Marcar como abiertos")}</label>
          {#if submitted && !acts}
            <span class="error small wide" role="alert">{t("Choose a label, archive or mark as opened.", "Elige etiqueta, archivar o marcar como abiertos.")}</span>
          {/if}
        {/if}
      </fieldset>
    {/if}

    {#if kind === "trash"}
      <label class="check"><input type="checkbox" bind:checked={keepTransactional} disabled={busy} /> {t("Keep receipts, orders and codes", "Conservar recibos, pedidos y códigos")}</label>
    {/if}

    <div class="preview" aria-live="polite">
      {#if !complete}
        <p class="muted">{t("Add a sender or a text to see which emails match.", "Añade un remitente o un texto para ver qué correos coinciden.")}</p>
      {:else if preview}
        <p>
          <strong class="num">{t(`${emails(preview.total)} already here`, `${emails(preview.total)} que ya están`)}</strong>
          {#if preview.kept > 0}
            <span class="muted num">· {t(`${formatCount(preview.kept)} more kept (starred, protected${keepTransactional ? " or receipts" : ""})`, `${formatCount(preview.kept)} más ${preview.kept === 1 ? "se conserva" : "se conservan"} (destacados, protegidos${keepTransactional ? " o recibos" : ""})`)}</span>
          {/if}
        </p>
        {#if preview.samples.length > 0}
          <ul class="samples" aria-label={t("Examples", "Ejemplos")}>
            {#each preview.samples as sample (sample.id)}
              <li>
                <span class="from">{sample.name || sample.address || t("Unknown sender", "Remitente desconocido")}</span>
                <span class="subject">{sample.subject || t("(no subject)", "(sin asunto)")}</span>
                <span class="muted num">{formatDate(sample.date)}</span>
              </li>
            {/each}
          </ul>
        {/if}
      {:else if current?.error && !rejected}
        <p class="error">{errorText(current.error)}</p>
      {:else if !current}
        <p class="muted">{t("Calculating…", "Calculando…")}</p>
      {/if}
    </div>

    {#if complete && !(preview && preview.total === 0)}
      <label class="check">
        <input type="checkbox" bind:checked={apply} disabled={busy} />
        {#if kind === "trash"}
          {preview ? t(`Also trash the ${formatCount(reach)} already here`, `Mandar también los ${formatCount(reach)} que ya hay`) : t("Also trash the ones already here", "Mandar también los que ya hay")}
        {:else}
          {preview ? t(`Also apply to the ${formatCount(reach)} already here`, `Aplicar también a los ${formatCount(reach)} que ya hay`) : t("Also apply to the ones already here", "Aplicar también a los que ya hay")}
        {/if}
      </label>
    {/if}

    <p class="muted small">
      {t("Rules work while Altrbox is open.", "Las reglas funcionan con Altrbox abierto.")}
      {kind === "trash" ? t("Starred and protected emails are never trashed.", "Lo destacado y lo protegido nunca va a la papelera.") : ""}
    </p>

    {#if failure}<p class="error" role="alert">{failure}</p>{/if}
    {#if applyFailure}
      <p class="error" role="alert">
        {t("The rule is saved, but it could not be applied to the emails already here.", "La regla está guardada, pero no se pudo aplicar a los correos que ya están.")}
        {applyFailure}
      </p>
    {/if}

    <div class="buttons">
      <button type="button" onclick={close} disabled={busy} data-focus={initial.block ? true : undefined}>
        {saved ? t("Close", "Cerrar") : t("Cancel", "Cancelar")}
      </button>
      <button class={kind === "trash" ? "danger" : "primary"} disabled={busy || !complete || (apply && !current)}>{action}</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 10px; }
  p, ul { margin: 0; }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .row { display: flex; flex-wrap: wrap; gap: 8px; }
  .grow { flex: 1 1 160px; min-width: 0; }
  textarea {
    width: 100%; padding: 6px 12px; resize: vertical; font: inherit; color: inherit;
    background: var(--surface); border: 1px solid var(--field-border); border-radius: var(--radius);
  }
  textarea[aria-invalid="true"] { border-color: var(--danger); }
  fieldset { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; margin: 0; border: 1px solid var(--border); border-radius: var(--radius); }
  .wide { flex: 1 0 100%; }
  .small { font-size: 12px; }
  .link { align-self: flex-start; min-height: 0; padding: 0; background: none; border: 0; color: var(--accent); text-decoration: underline; }
  .check { display: flex; align-items: baseline; gap: 8px; }
  .who { max-height: 96px; padding-left: 20px; overflow: auto; overflow-wrap: anywhere; }
  .samples { padding: 0; list-style: none; font-size: 13px; }
  .samples li { display: flex; gap: 8px; border-top: 1px solid var(--border); padding: 2px 0; }
  .samples span { white-space: nowrap; }
  .from, .subject { overflow: hidden; text-overflow: ellipsis; }
  .from { flex: none; width: 30%; }
  .subject { flex: 1; min-width: 0; }
  /* Always in view, even if the form does not fit. */
  .buttons { position: sticky; bottom: -20px; display: flex; justify-content: flex-end; gap: 8px; margin-bottom: -20px; padding: 10px 0 20px; background: var(--surface); }
</style>
