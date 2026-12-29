import { getContext, setContext, untrack } from "svelte";
import type { Account, Backend, Category, EngineEvent, ErrorCode, GroupBy, MailScope, SenderGroup } from "./api";
import { categories } from "./format";

/** Una fila de remitentes: un grupo, o una dirección dentro de su dominio. */
export type SenderEntry = SenderGroup & {
  /** Clave del dominio que la contiene. */
  parent?: string;
};

/** «Hoy» empieza a medianoche; los demás cuentan horas hacia atrás desde ahora. */
export const periods = ["today", "day", "threeDays", "week"] as const;
export type Period = (typeof periods)[number];
const DAYS = { day: 1, threeDays: 3, week: 7 };
/** Cada cuánto avanza el límite de los periodos que cuentan desde ahora, en segundos. */
const STEP = 300;
/** Pausa mínima entre dos recuentos por cambios del buzón: en un análisis llegan muchos avisos. */
export const COUNT_GAP = 1000;

/** En el orden de las pestañas; `null`: todo el correo. */
const TABS = [null, ...periods];
/** `null`: todas. */
const CATEGORY_CHOICES = [null, ...categories];

/** Inicio del periodo, en segundos. */
const startOf = (period: Period): number =>
  period === "today" ? new Date().setHours(0, 0, 0, 0) / 1000 : Math.floor(Date.now() / 1000) - DAYS[period] * 86_400;

/** Estado que comparten los paneles. Lo demás vive dentro de cada panel. */
export class Session {
  accounts = $state<Account[]>([]);
  /** `null`: todas las cuentas. */
  accountId = $state<number | null>(null);
  groupBy = $state<GroupBy>("address");
  inboxOnly = $state(false);
  /** `null`: todas. Vale igual en los periodos y en todo el correo. */
  category = $state<Category | null>(null);
  /** Pestaña de un periodo: solo lo recibido en él que sigue en Recibidos. `null`: todo el correo. */
  period = $state<Period | null>(null);
  private cutoff = $state(0);
  /** Remitente cuyos correos se ven a la derecha. */
  focused = $state<SenderEntry | null>(null);
  /** Remitentes marcados para acciones en bloque. Un dominio y sus direcciones nunca van a la vez. */
  selected = $state<SenderEntry[]>([]);
  /** Sube cada vez que hay que volver a pedir listas. */
  revision = $state(0);
  progress = $state<Record<number, { analyzed: number; total: number; finished: boolean }>>({});
  /** Última sincronización de cada cuenta. `finishedAt`: la última que terminó bien. */
  syncs = $state<Record<number, { running: boolean; error: ErrorCode | null; finishedAt: number | null }>>({});

  /** Correos de cada pestaña y categoría. `null`: aún no se saben, o falló el recuento. */
  private counts = $state.raw<{ tabs: number[]; categories: number[] } | null>(null);
  /** Sube cuando los periodos que cuentan desde ahora se han quedado atrás. */
  private recounts = $state(0);
  /** Inicios usados en el último recuento. */
  private counted: { day: number; today: number } | null = null;
  private counting = false;
  private pending = false;
  private pause: ReturnType<typeof setTimeout> | undefined;
  private stopped = false;

  constructor(readonly backend: Backend) {}

  get accountIds(): number[] | null {
    return this.accountId === null ? null : [this.accountId];
  }

  /** Correos a los que se limitan las listas y las acciones. */
  get scope(): MailScope {
    return {
      accountIds: this.accountIds,
      inboxOnly: this.period !== null || this.inboxOnly,
      category: this.category,
      since: this.period === null ? null : this.cutoff,
    };
  }

  /** Identifica la vista. El límite de un periodo avanza sin que la vista sea otra. */
  get view(): string {
    const { since: _, ...rest } = this.scope;
    return JSON.stringify([rest, this.period]);
  }

  /** Cuántos correos se verían al pulsar esa pestaña. */
  tabCount(period: Period | null): number | undefined {
    return this.counts?.tabs[TABS.indexOf(period)];
  }

  /** Cuántos correos se verían al pulsar esa categoría. */
  categoryCount(category: Category | null): number | undefined {
    return this.counts?.categories[CATEGORY_CHOICES.indexOf(category)];
  }

  /** Cómo nombrar esas filas ante el backend. Si se mezclan niveles, por dirección. */
  sendersOf(entries: SenderEntry[]): { groupBy: GroupBy; keys: string[] } {
    const nested = entries.filter((entry) => entry.parent !== undefined).length;
    if (nested > 0 && nested < entries.length)
      return { groupBy: "address", keys: entries.flatMap((entry) => entry.addresses) };
    return { groupBy: nested > 0 ? "address" : this.groupBy, keys: entries.map((entry) => entry.key) };
  }

  show(period: Period | null): void {
    if (period === this.period) return;
    if (period) this.cutoff = startOf(period);
    this.period = period;
    this.clearSelection();
  }

  /** Pone al día el inicio del periodo. Tras medianoche, «Hoy» pasa a ser el día nuevo. */
  updatePeriod(): void {
    // Las pestañas sin abrir también avanzan, aunque se esté viendo todo el correo.
    const { counted } = this;
    if (counted && (startOf("day") - counted.day >= STEP || startOf("today") !== counted.today)) this.recounts++;
    if (!this.period) return;
    const start = startOf(this.period);
    if (this.period === "today" ? start === this.cutoff : start - this.cutoff < STEP) return;
    this.cutoff = start;
    if (this.period === "today") this.clearSelection();
    this.revision++;
  }

  /** Devuelve la función para dejar de escuchar. */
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

  /** Al cambiar de vista, las claves anteriores ya no significan lo mismo. */
  clearSelection(): void {
    this.focused = null;
    this.selected = [];
  }

  /** Lo que cambia los números, aparte del propio buzón. */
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
          // Lo que pide el usuario no espera la pausa; los avisos del buzón sí.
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

  /** Nunca hay dos recuentos a la vez: los que se piden entretanto se juntan en uno. */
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
      // La pestaña abierta cuenta desde el mismo momento que sus listas.
      since: period === null ? null : period === this.period ? current.since : starts[period],
    }));
    const chips = CATEGORY_CHOICES.map((category): MailScope => ({ ...current, category }));
    let counts: typeof this.counts = null;
    try {
      const values = await this.backend.countMessages([...tabs, ...chips]);
      counts = { tabs: values.slice(0, tabs.length), categories: values.slice(tabs.length) };
    } catch {
      // Sin números: no son imprescindibles.
    }
    this.counting = false;
    if (this.stopped) return;
    // Si la vista cambió entretanto, esta respuesta ya no vale.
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
      // Un análisis cortado deja de mostrarse en marcha hasta que se reanude.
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
