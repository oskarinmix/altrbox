import type {
  Account, AppError, Backend, Category, EngineEvent, ErrorCode, MessageRow, MessageSearch, MessageSelection, Operation, Rule,
  RuleDraft, SenderGroup, SenderQuery, TrashPreview, UnsubscribePreview, UnsubscribeResult,
} from "./api";

const PERSONAL = ["gmail.com"];
const DAY = 86_400;

export function appError(code: ErrorCode): AppError {
  return { code, message: `simulado: ${code}` };
}

export interface MockOptions {
  accounts?: Account[];
  messages?: MessageRow[];
  categoryOf?: (address: string) => Category;
  labels?: string[];
  /** Milliseconds between confirming and executing. */
  undoMs?: number;
  /** Milliseconds a sync lasts. */
  syncMs?: number;
}

export function sampleAccounts(): Account[] {
  return ["ana@gmail.com", "trabajo@gmail.com"].map((email, i) => ({
    id: i + 1, email, host: "imap.gmail.com", port: 993, status: "ok",
  }));
}

export function sampleMessages(now = Math.floor(Date.now() / 1000)): MessageRow[] {
  const senders: [string, string | null, string[], number][] = [
    ["ofertas@tienda.example", "Tienda Ejemplo", ["Rebajas de invierno", "Solo hoy: 2x1", "Tu pedido 1234"], 120],
    ["news@tienda.example", "Tienda Ejemplo", ["Novedades de la semana"], 30],
    ["avisos@red.example", "Red Social", ["Tienes 5 notificaciones", "Ana ha publicado algo"], 85],
    ["alertas@banco.example", "Mi Banco", ["Recibo de enero", "Aviso de seguridad"], 24],
    ["luis@gmail.com", "Luis Pérez", ["Fotos del viaje", "Re: cena"], 9],
    ["", null, ["(sin asunto)"], 2],
  ];
  let id = 0;
  return senders.flatMap(([address, name, subjects, count], s) =>
    Array.from({ length: count }, (_, i): MessageRow => {
      const subject = subjects[i % subjects.length]!;
      return {
        id: ++id, accountId: i % 4 === 3 ? 2 : 1, address, name, subject,
        date: now - i * DAY - s * 3600, size: 20_000 + ((i * 7919) % 90_000),
        seen: i % 3 !== 0, flagged: i % 25 === 24, inInbox: i % 5 !== 4,
        transactional: /pedido|recibo/i.test(subject),
      };
    }),
  );
}

export interface MockBackend extends Backend {
  emit(event: EngineEvent): void;
  /** The next call to `method` fails with `code`. */
  failNext(method: keyof Backend, code: ErrorCode): void;
  calls: { method: string; args: unknown[] }[];
}

export function createMockBackend(options: MockOptions = {}): MockBackend {
  let accounts = options.accounts ?? sampleAccounts();
  let messages = options.messages ?? sampleMessages();
  const undoMs = options.undoMs ?? 10_000;
  const listeners = new Set<(event: EngineEvent) => void>();
  const failures = new Map<string, ErrorCode>();
  const calls: MockBackend["calls"] = [];
  const protectedSenders = new Set<string>();
  const pinned = new Set<string>();
  let rules: Rule[] = [];
  const labels = new Set(options.labels ?? ["Casa", "Compras", "Trabajo"]);
  const requested = new Map<string, number>();
  const trashPreviews = new Map<string, { ids: number[]; withoutReceipts: number[] }>();
  const unsubscribePreviews = new Map<string, UnsubscribePreview>();
  const operations = new Map<number, { operation: Operation; ids: Set<number> }>();
  let nextId = 1000;
  const now = () => Math.floor(Date.now() / 1000);
  const emit = (event: EngineEvent) => listeners.forEach((listener) => listener(event));

  const keyOf = (address: string, groupBy: string) => {
    const domain = address.split("@")[1] ?? "";
    return groupBy === "address" || PERSONAL.includes(domain) ? address : domain;
  };
  const categoryOf = ({ address }: MessageRow): Category =>
    options.categoryOf ? options.categoryOf(address) : /tienda/.test(address) ? "promotions" : /red/.test(address) ? "social" : /banco/.test(address) ? "updates" : "primary";
  const visible = (
    accountIds: number[] | null, inboxOnly: boolean, category: Category | null, since: number | null,
  ) => {
    const hidden = new Set<number>();
    for (const { operation, ids } of operations.values())
      if (["waiting", "paused", "running"].includes(operation.state)) ids.forEach((id) => hidden.add(id));
    return messages
      .filter((m) => !hidden.has(m.id) && (!accountIds || accountIds.includes(m.accountId)))
      .filter((m) => category === null || categoryOf(m) === category)
      .filter((m) => (!inboxOnly || m.inInbox) && (since === null || m.date >= since))
      .sort((a, b) => b.date - a.date || b.id - a.id);
  };
  const finder = (search: MessageSearch | null) => {
    const fold = (text: string) => text.toLowerCase().normalize("NFD").replace(/[\u0300\u0301\u0308]/g, "");
    const words = fold(search?.text ?? "").split(/\s+/).filter(Boolean);
    return (m: MessageRow) =>
      words.length === 0 ||
      words.every((word) => fold(`${m.subject}\n${m.name ?? ""}\n${m.address}`).includes(word)) !== search!.exclude;
  };
  const selected = ({ accountIds, inboxOnly, category, since, search, target }: MessageSelection) =>
    visible(accountIds, inboxOnly, category, since).filter(finder(search)).filter((m) =>
      target.type === "messages"
        ? target.ids.includes(m.id)
        : target.picked.includes(m.id) || target.keys.includes(keyOf(m.address, target.groupBy)),
    );
  /** Like `rules::clean_rule`, without knowing the public suffixes. */
  const cleanRule = (draft: RuleDraft): RuleDraft => {
    const senders = draft.senders.map((raw) => raw.trim().toLowerCase().replace(/^@/, "")).filter(Boolean);
    const text = draft.search?.text.trim() ?? "";
    const { action } = draft;
    const valid =
      senders.every((sender) => /^([^\s@]+@)?[^\s@.]+(\.[^\s@.]+)+$/.test(sender)) &&
      (senders.length > 0 || (text !== "" && !draft.search!.exclude)) &&
      (action.type === "trash" ? !senders.some((s) => PERSONAL.includes(s)) : action.label?.trim() || action.archive || action.markSeen);
    if (!valid) throw appError("invalid_input");
    return {
      enabled: draft.enabled, senders: [...new Set(senders)],
      search: text ? { text, exclude: draft.search!.exclude } : null,
      action: action.type === "trash" ? action : { ...action, label: action.label?.trim() || null },
    };
  };
  const reached = (rule: RuleDraft) => {
    const all = visible(null, false, null, null).filter(finder(rule.search)).filter(({ address }) =>
      rule.senders.length === 0 || rule.senders.some((s) => (s.includes("@") ? address === s : `.${address.split("@")[1]}`.endsWith(`.${s}`))),
    );
    const { action } = rule;
    if (action.type === "organize") return { chosen: all, kept: 0 };
    const chosen = all.filter((m) => !m.flagged && !protectedSenders.has(m.address) && !(action.keepTransactional && m.transactional));
    return { chosen, kept: all.length - chosen.length };
  };
  const startTrash = (ids: number[]) => {
    const id = ++nextId;
    const operation: Operation = {
      id, state: "waiting", createdAt: now(), executeAfter: now() + Math.ceil(undoMs / 1000),
      total: ids.length, moved: 0, failed: 0, skipped: 0, error: null,
    };
    operations.set(id, { operation, ids: new Set(ids) });
    setTimeout(() => execute(id), undoMs);
    return setState(id, {});
  };
  const setState = (id: number, change: Partial<Operation>) => {
    const saved = operations.get(id);
    if (!saved) throw appError("not_found");
    saved.operation = { ...saved.operation, ...change };
    emit({ type: "operationChanged", operation: saved.operation });
    emit({ type: "sendersChanged" });
    return saved.operation;
  };
  const execute = (id: number) => {
    const saved = operations.get(id);
    if (!saved || saved.operation.state !== "waiting") return;
    setState(id, { state: "running" });
    messages = messages.filter((m) => !saved.ids.has(m.id));
    setState(id, { state: "done", moved: saved.ids.size });
  };

  const groups = (q: SenderQuery): SenderGroup[] => {
    const found = new Map<string, SenderGroup>();
    for (const m of visible(q.accountIds, q.inboxOnly, q.category, q.since)) {
      const key = keyOf(m.address, q.groupBy);
      const g = found.get(key) ?? {
        key, pinned: pinned.has(key), name: m.name, addresses: [], count: 0, unread: 0, sizeBytes: 0, lastDate: m.date,
        canUnsubscribe: m.address.endsWith(".example"), transactional: false, protected: false,
        unsubscribeRequestedAt: null, perAccount: [], subgroups: [],
      };
      found.set(key, g);
      g.count++;
      g.unread += m.seen ? 0 : 1;
      g.sizeBytes += m.size;
      g.transactional ||= m.transactional;
      g.protected ||= protectedSenders.has(m.address);
      g.unsubscribeRequestedAt ??= requested.get(m.address) ?? null;
      if (!g.addresses.includes(m.address)) g.addresses.push(m.address);
      const account = g.perAccount.find((a) => a.accountId === m.accountId);
      if (account) account.count++;
      else g.perAccount.push({ accountId: m.accountId, count: 1 });
    }
    const text = q.search?.trim().toLowerCase();
    const list = [...found.values()].filter(
      (g) => (!q.suggested || (g.count >= 5 && g.unread * 10 >= g.count * 9 && !g.protected && !g.pinned && g.key !== "")) && (!text || g.name?.toLowerCase().includes(text) || g.addresses.some((a) => a.includes(text))),
    );
    const compare = {
      count: (a: SenderGroup, b: SenderGroup) => a.count - b.count,
      size: (a: SenderGroup, b: SenderGroup) => a.sizeBytes - b.sizeBytes,
      lastDate: (a: SenderGroup, b: SenderGroup) => a.lastDate - b.lastDate,
      name: (a: SenderGroup, b: SenderGroup) => (a.name ?? a.key).localeCompare(b.name ?? b.key),
    }[q.sort];
    return list.sort((a, b) => Number(b.pinned) - Number(a.pinned) || (q.descending ? -1 : 1) * compare(a, b) || a.key.localeCompare(b.key));
  };

  const api: Backend = {
    async addAccount(email) {
      if (accounts.some((a) => a.email === email)) throw appError("already_exists");
      const account: Account = { id: ++nextId, email, host: "imap.gmail.com", port: 993, status: "ok" };
      accounts = [...accounts, account];
      return account;
    },
    async reconnectAccount(accountId) {
      accounts = accounts.map((a) => (a.id === accountId ? { ...a, status: "ok" } : a));
      emit({ type: "accountStatusChanged", accountId, status: "ok" });
    },
    listAccounts: async () => accounts,
    passwordsPersist: async () => true,
    async removeAccount(accountId) {
      accounts = accounts.filter((a) => a.id !== accountId);
      messages = messages.filter((m) => m.accountId !== accountId);
      emit({ type: "sendersChanged" });
    },
    async syncNow() {
      const status = (running: boolean) =>
        accounts.forEach(({ id }) => emit({ type: "syncStatus", accountId: id, running, error: null }));
      status(true);
      setTimeout(() => status(false), options.syncMs ?? 1500);
    },
    async listSenders(query) {
      const all = groups(query);
      const page = all.slice(query.offset, query.offset + query.limit);
      if (query.groupBy === "domain")
        for (const child of groups({ ...query, groupBy: "address", search: null })) {
          const parent = page.find((g) => g.key !== "" && g.key === keyOf(child.key, "domain"));
          if (parent && parent.addresses.length > 1) parent.subgroups.push(child);
        }
      return {
        groups: page,
        totalGroups: all.length,
        totalMessages: all.reduce((sum, g) => sum + g.count, 0),
      };
    },
    async listMessages(q) {
      const all = visible(q.accountIds, q.inboxOnly, q.category, q.since)
        .filter((m) => q.key === null || keyOf(m.address, q.groupBy) === q.key)
        .filter(finder(q.search));
      return { messages: all.slice(q.offset, q.offset + q.limit).map((m) => ({ ...m })), total: all.length };
    },
    async openMessage(messageId) {
      const message = messages.find((m) => m.id === messageId);
      if (!message) throw appError("not_found");
      message.seen = true;
      return {
        message: { ...message },
        content: {
          html: `<h1>${message.subject}</h1><p>Texto de ejemplo. <a href="https://tienda.example/oferta">Ver oferta</a></p><img data-remote-src="https://tienda.example/a.png" alt="Foto">`,
          remoteImages: ["https://tienda.example/a.png"],
          attachments: [{ name: "documento.pdf", mime: "application/pdf", size: 48_200 }],
        },
      };
    },
    loadRemoteImages: async () =>
      `<p>Con imágenes</p><img alt="Foto" src="data:image/gif;base64,R0lGODlhAQABAAAAACwAAAAAAQABAAA=">`,
    async previewTrash({ accountIds, inboxOnly, category, since, search, target }) {
      const seen = new Map<string, number>();
      const picked = target.type === "messages" ? target.ids : target.picked;
      const chosen = visible(accountIds, inboxOnly, category, since).filter(finder(search)).filter((m) => {
        if (picked.includes(m.id)) return true;
        if (target.type === "messages") return false;
        const key = keyOf(m.address, target.groupBy);
        if (!target.keys.includes(key)) return false;
        seen.set(key, (seen.get(key) ?? 0) + 1);
        const { scope } = target;
        if (scope.type === "keepLatest") return seen.get(key)! > scope.count;
        return scope.type === "all" || m.date < scope.date;
      });
      const unprotected = chosen.filter((m) => !protectedSenders.has(m.address));
      const allowFlagged = target.type === "senders" && target.includeFlagged;
      const final = unprotected.filter((m) => allowFlagged || !m.flagged || picked.includes(m.id));
      const senders: TrashPreview["senders"] = [];
      for (const m of final) {
        const sender = senders.find((s) => s.accountId === m.accountId && s.address === m.address);
        if (sender) {
          sender.count++;
          sender.transactional += Number(m.transactional);
        } else
          senders.push({
            accountId: m.accountId, address: m.address, name: m.name, count: 1,
            transactional: Number(m.transactional),
          });
      }
      const receipts = final.filter((m) => m.transactional);
      const preview: TrashPreview = {
        previewId: `t${++nextId}`, total: final.length, senders,
        sizeBytes: final.reduce((sum, m) => sum + m.size, 0),
        skippedFlagged: unprotected.length - final.length,
        skippedProtected: chosen.length - unprotected.length,
        transactional: receipts.length,
        transactionalSizeBytes: receipts.reduce((sum, m) => sum + m.size, 0),
      };
      trashPreviews.set(preview.previewId, {
        ids: final.map((m) => m.id),
        withoutReceipts: final.filter((m) => !m.transactional).map((m) => m.id),
      });
      return preview;
    },
    async confirmTrash(previewId, acceptTransactional) {
      const saved = trashPreviews.get(previewId);
      if (!saved) throw appError("preview_expired");
      const ids = acceptTransactional ? saved.ids : saved.withoutReceipts;
      if (saved.ids.length > 0 && ids.length === 0) throw appError("confirmation_required");
      trashPreviews.delete(previewId);
      return startTrash(ids);
    },
    listLabels: async () => [...labels].sort((a, b) => a.localeCompare(b)),
    async addLabel(selection, label) {
      labels.add(label);
      return selected(selection).length;
    },
    async setSeen(selection, seen) {
      const chosen = selected(selection);
      for (const m of chosen) m.seen = seen;
      emit({ type: "sendersChanged" });
      return chosen.length;
    },
    async setInInbox(selection, inInbox) {
      const chosen = selected(selection).filter((m) => m.inInbox !== inInbox);
      for (const m of chosen) m.inInbox = inInbox;
      emit({ type: "sendersChanged" });
      return chosen.map((m) => m.id);
    },
    countMessages: async (scopes) =>
      scopes.map((s) => visible(s.accountIds, s.inboxOnly, s.category, s.since).length),
    listRules: async () => rules.map((rule) => ({ ...rule })),
    async saveRule(ruleId, draft) {
      const old = rules.find((rule) => rule.id === ruleId);
      if (ruleId !== null && !old) throw appError("not_found");
      const rule: Rule = { ...cleanRule(draft), id: old?.id ?? ++nextId, applied: old?.applied ?? 0 };
      rules = old ? rules.map((r) => (r === old ? rule : r)) : [...rules, rule];
      return rule;
    },
    async deleteRule(ruleId) {
      rules = rules.filter((rule) => rule.id !== ruleId);
    },
    async previewRule(draft) {
      const { chosen, kept } = reached(cleanRule(draft));
      return { total: chosen.length, kept, samples: chosen.slice(0, 5).map((m) => ({ ...m })) };
    },
    async applyRule(ruleId) {
      const rule = rules.find((r) => r.id === ruleId);
      if (!rule) throw appError("not_found");
      const { chosen } = reached(rule);
      const { action } = rule;
      if (action.type === "trash") {
        if (chosen.length > 0) startTrash(chosen.map((m) => m.id));
        return chosen.length;
      }
      if (action.label) labels.add(action.label);
      for (const m of chosen) {
        if (action.archive) m.inInbox = false;
        if (action.markSeen) m.seen = true;
      }
      emit({ type: "sendersChanged" });
      return chosen.length;
    },
    async undoOperation(id) {
      if (!["waiting", "paused"].includes(operations.get(id)?.operation.state ?? "")) throw appError("invalid_state");
      return setState(id, { state: "undone" });
    },
    async resumeOperation(id) {
      if (!["paused", "partial", "failed"].includes(operations.get(id)?.operation.state ?? ""))
        throw appError("invalid_state");
      const operation = setState(id, { state: "waiting", failed: 0, error: null });
      setTimeout(() => execute(id), 0);
      return operation;
    },
    listOperations: async () =>
      [...operations.values()]
        .map((o) => o.operation)
        .filter((o) => ["waiting", "paused", "running", "partial", "failed"].includes(o.state)),
    async previewUnsubscribe(accountIds, groupBy, keys) {
      const items: UnsubscribePreview["items"] = [];
      for (const m of visible(accountIds, false, null, null)) {
        if (!keys.includes(keyOf(m.address, groupBy)) || !m.address.endsWith(".example")) continue;
        if (items.some((i) => i.accountId === m.accountId && i.address === m.address)) continue;
        const domain = m.address.split("@")[1]!;
        const url = `https://${domain}/baja`;
        items.push({
          accountId: m.accountId, address: m.address, name: m.name,
          method: domain.startsWith("red") ? { type: "browser", url, domain }
            : domain.startsWith("banco") ? { type: "mail", address: `baja@${domain}` }
            : { type: "oneClick", url, domain },
        });
      }
      const preview = { previewId: `u${++nextId}`, items };
      unsubscribePreviews.set(preview.previewId, preview);
      return preview;
    },
    async confirmUnsubscribe(previewId) {
      const preview = unsubscribePreviews.get(previewId);
      if (!preview) throw appError("preview_expired");
      unsubscribePreviews.delete(previewId);
      const results = preview.items.map(({ accountId, address, method }): UnsubscribeResult => {
        if (method.type === "oneClick") requested.set(address, now());
        return {
          accountId, address,
          outcome: method.type === "oneClick" ? { type: "requested" }
            : method.type === "browser" ? { type: "openBrowser", url: method.url, domain: method.domain }
            : method.type === "mail" ? { type: "needsMail", address: method.address }
            : { type: "failed", code: "unsupported" },
        };
      });
      emit({ type: "sendersChanged" });
      return results;
    },
    async setSenderProtected(addresses, isProtected) {
      addresses.forEach((a) => (isProtected ? protectedSenders.add(a) : protectedSenders.delete(a)));
      emit({ type: "sendersChanged" });
    },
    async setSenderPinned(key, isPinned) {
      if (isPinned) pinned.add(key);
      else pinned.delete(key);
      emit({ type: "sendersChanged" });
    },
    openExternal: async () => {},
    async onEvent(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };

  const wrapped = Object.fromEntries(
    Object.entries(api).map(([method, run]) => [
      method,
      async (...args: unknown[]) => {
        calls.push({ method, args });
        const code = failures.get(method);
        if (code) {
          failures.delete(method);
          throw appError(code);
        }
        return copyOf(await (run as (...a: unknown[]) => Promise<unknown>)(...args));
      },
    ]),
  ) as unknown as Backend;
  return { ...wrapped, emit, calls, failNext: (method, code) => void failures.set(method, code) };
}

/** Copies the data, as the real connection would; lets functions through. */
function copyOf(value: unknown): unknown {
  return typeof value === "function" || value === undefined ? value : structuredClone(value);
}
