import { getContext, setContext, untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import type { Account, Backend, Category, EngineEvent, ErrorCode, GroupBy, MailScope, MessageSelection, SenderGroup } from "./api";
import { categories } from "./format";

/** A sender row: a group, or an address within its domain. */
export type SenderEntry = SenderGroup & {
  /** Key of the domain that contains it. */
  parent?: string;
};

/** "Today" starts at midnight; the others count hours back from now. */
export const periods = ["today", "day", "threeDays", "week"] as const;
export type Period = (typeof periods)[number];
const DAYS = { day: 1, threeDays: 3, week: 7 };
/** How often the limit of periods counted from now advances, in seconds. */
const STEP = 300;
/** Minimum pause between two recounts from mailbox changes: a scan sends many notices. */
export const COUNT_GAP = 1000;

/** In tab order; `null`: all mail. */
const TABS = [null, ...periods];
/** `null`: all. */
const CATEGORY_CHOICES = [null, ...categories];

/** Start of the period, in seconds. */
const startOf = (period: Period): number =>
  period === "today" ? new Date().setHours(0, 0, 0, 0) / 1000 : Math.floor(Date.now() / 1000) - DAYS[period] * 86_400;

/** State shared by the panels. The rest lives inside each panel. */
export class Session {
  accounts = $state<Account[]>([]);
  /** `null`: all accounts. */
  accountId = $state<number | null>(null);
  groupBy = $state<GroupBy>("address");
  inboxOnly = $state(false);
  /** `null`: all. Applies both to periods and to all mail. */
  category = $state<Category | null>(null);
  /** A period's tab: only what was received in it and is still in the Inbox. `null`: all mail. */
  period = $state<Period | null>(null);
  private cutoff = $state(0);
  /** Sender whose emails are shown on the right. */
  focused = $state<SenderEntry | null>(null);
  /** Senders checked for bulk actions. A domain and its addresses are never both in it. */
  selected = $state<SenderEntry[]>([]);
  /** Emails checked one by one in the list on the right, with their address. Never from a sender in `selected`. */
  readonly picked = new SvelteMap<number, string>();
  /** Starred emails that "Select all" left out. */
  starred = $state(0);
  /** Goes up every time lists must be requested again. */
  revision = $state(0);
  progress = $state<Record<number, { analyzed: number; total: number; finished: boolean }>>({});
  /** Last sync of each account. `finishedAt`: the last one that ended well. */
  syncs = $state<Record<number, { running: boolean; error: ErrorCode | null; finishedAt: number | null }>>({});

  /** Emails in each tab and category. `null`: not known yet, or the count failed. */
  private counts = $state.raw<{ tabs: number[]; categories: number[] } | null>(null);
  /** Goes up when the periods counted from now have fallen behind. */
  private recounts = $state(0);
  /** Starts used in the last count. */
  private counted: { day: number; today: number } | null = null;
  private counting = false;
  private pending = false;
  private pause: ReturnType<typeof setTimeout> | undefined;
  private stopped = false;

  constructor(readonly backend: Backend) {}

  get accountIds(): number[] | null {
    return this.accountId === null ? null : [this.accountId];
  }

  /** Emails that lists and actions are limited to. */
  get scope(): MailScope {
    return {
      accountIds: this.accountIds,
      inboxOnly: this.period !== null || this.inboxOnly,
      category: this.category,
      since: this.period === null ? null : this.cutoff,
    };
  }

  /** Identifies the view. A period's limit advances without making it another view. */
  get view(): string {
    const { since: _, ...rest } = this.scope;
    return JSON.stringify([rest, this.period]);
  }

  /** How many emails would be shown on clicking that tab. */
  tabCount(period: Period | null): number | undefined {
    return this.counts?.tabs[TABS.indexOf(period)];
  }

  /** How many emails would be shown on clicking that category. */
  categoryCount(category: Category | null): number | undefined {
    return this.counts?.categories[CATEGORY_CHOICES.indexOf(category)];
  }

  /** How to name those rows to the backend. If levels are mixed, by address. */
  sendersOf(entries: SenderEntry[]): { groupBy: GroupBy; keys: string[] } {
    const nested = entries.filter((entry) => entry.parent !== undefined).length;
    if (nested > 0 && nested < entries.length)
      return { groupBy: "address", keys: entries.flatMap((entry) => entry.addresses) };
    return { groupBy: nested > 0 ? "address" : this.groupBy, keys: entries.map((entry) => entry.key) };
  }

  /** Checks those senders. A whole sender replaces its emails checked one by one. */
  select(entries: SenderEntry[]): void {
    this.selected = entries;
    const covered = new Set(entries.flatMap((entry) => entry.addresses));
    for (const [id, address] of this.picked) if (covered.has(address)) this.picked.delete(id);
    if (this.picked.size === 0) this.starred = 0;
  }

  /** Checks those emails. If their sender was checked whole, now only these count. */
  pick(emails: { id: number; address: string }[]): void {
    for (const { id, address } of emails) this.picked.set(id, address);
    const addresses = new Set(emails.map((email) => email.address));
    if (!this.selected.some((entry) => entry.addresses.some((address) => addresses.has(address)))) return;
    this.selected = this.selected.flatMap((entry): SenderEntry[] => {
      if (!entry.addresses.some((address) => addresses.has(address))) return [entry];
      // Its emails are being chosen from the domain's own list: none of it stays whole.
      if (entry.key === this.focused?.key) return [];
      return entry.subgroups.filter((child) => !addresses.has(child.key)).map((child) => ({ ...child, parent: entry.key }));
    });
  }

  unpick(): void {
    this.picked.clear();
    this.starred = 0;
  }

  /** How many emails are checked: whole senders plus those checked one by one. */
  get markedCount(): number {
    return this.selected.reduce((sum, entry) => sum + entry.count, this.picked.size);
  }

  /** Everything checked on both sides. */
  get marks(): MessageSelection {
    const ids = [...this.picked.keys()];
    return {
      ...this.scope,
      search: null,
      target: this.selected.length === 0
        ? { type: "messages", ids }
        : { type: "senders", ...this.sendersOf(this.selected), picked: ids },
    };
  }

  show(period: Period | null): void {
    if (period === this.period) return;
    if (period) this.cutoff = startOf(period);
    this.period = period;
    this.clearSelection();
  }

  /** Brings the period start up to date. After midnight, "Today" becomes the new day. */
  updatePeriod(): void {
    // Unopened tabs advance too, even while viewing all mail.
    const { counted } = this;
    if (counted && (startOf("day") - counted.day >= STEP || startOf("today") !== counted.today)) this.recounts++;
    if (!this.period) return;
    const start = startOf(this.period);
    if (this.period === "today" ? start === this.cutoff : start - this.cutoff < STEP) return;
    this.cutoff = start;
    if (this.period === "today") this.clearSelection();
    this.revision++;
  }

  /** Returns the function that stops listening. */
  async start(): Promise<() => void> {
    const stop = await this.backend.onEvent((event) => this.handle(event));
    await this.reloadAccounts();
    const stopCounting = this.watchCounts();
    return () => {
      stop();
      stopCounting();
    };
  }

  async reloadAccounts(): Promise<void> {
    this.accounts = await this.backend.listAccounts();
    if (!this.accounts.some((a) => a.id === this.accountId)) this.accountId = null;
    this.revision++;
  }

  /** When the view changes, the previous keys no longer mean the same. */
  clearSelection(): void {
    this.focused = null;
    this.selected = [];
  }

  /** What changes the numbers, apart from the mailbox itself. */
  private get countKey(): string {
    return JSON.stringify([this.accountIds, this.inboxOnly, this.category, this.period]);
  }

  private watchCounts(): () => void {
    this.stopped = false;
    let last: string | null = null;
    const stop = $effect.root(() => {
      $effect(() => {
        const key = this.countKey;
        void [this.revision, this.recounts];
        untrack(() => {
          // What the user asks for does not wait for the pause; mailbox notices do.
          const now = key !== last;
          last = key;
          this.recount(now);
        });
      });
    });
    return () => {
      this.stopped = true;
      clearTimeout(this.pause);
      this.pause = undefined;
      stop();
    };
  }

  /** There are never two counts at once: those requested meanwhile are merged into one. */
  private recount(now: boolean): void {
    if (this.counting || (this.pause !== undefined && !now)) {
      this.pending = true;
      return;
    }
    clearTimeout(this.pause);
    void this.count();
  }

  private async count(): Promise<void> {
    this.pause = undefined;
    this.counting = true;
    this.pending = false;
    const key = this.countKey;
    const starts = Object.fromEntries(periods.map((p) => [p, startOf(p)])) as Record<Period, number>;
    this.counted = { day: starts.day, today: starts.today };
    const current = this.scope;
    const tabs = TABS.map((period): MailScope => ({
      ...current,
      inboxOnly: period !== null || this.inboxOnly,
      // The open tab counts from the same moment as its lists.
      since: period === null ? null : period === this.period ? current.since : starts[period],
    }));
    const chips = CATEGORY_CHOICES.map((category): MailScope => ({ ...current, category }));
    let counts: typeof this.counts = null;
    try {
      const values = await this.backend.countMessages([...tabs, ...chips]);
      counts = { tabs: values.slice(0, tabs.length), categories: values.slice(tabs.length) };
    } catch {
      // No numbers: they are not essential.
    }
    this.counting = false;
    if (this.stopped) return;
    // If the view changed meanwhile, this response is no longer valid.
    if (key !== this.countKey) return void this.count();
    this.counts = counts;
    this.pause = setTimeout(() => {
      this.pause = undefined;
      if (this.pending) void this.count();
    }, COUNT_GAP);
  }

  private handle(event: EngineEvent): void {
    if (event.type === "sendersChanged") this.revision++;
    if (event.type === "syncProgress") {
      const { accountId, analyzed, total, finished } = event;
      this.progress = { ...this.progress, [accountId]: { analyzed, total, finished } };
    }
    if (event.type === "syncStatus") {
      const { accountId, running, error } = event;
      const finishedAt = running || error ? (this.syncs[accountId]?.finishedAt ?? null) : Date.now() / 1000;
      this.syncs = { ...this.syncs, [accountId]: { running, error, finishedAt } };
      // An interrupted scan stops showing as running until it resumes.
      const progress = this.progress[accountId];
      if (!running && progress) this.progress = { ...this.progress, [accountId]: { ...progress, finished: true } };
    }
    if (event.type === "accountStatusChanged")
      this.accounts = this.accounts.map((a) =>
        a.id === event.accountId ? { ...a, status: event.status } : a,
      );
  }
}

const KEY = Symbol("session");
export const provideSession = (session: Session): Session => setContext(KEY, session);
export const useSession = (): Session => getContext<Session>(KEY);
