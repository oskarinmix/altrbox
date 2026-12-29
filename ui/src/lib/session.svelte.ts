import { getContext, setContext } from "svelte";
import type { Account, Backend, Category, EngineEvent, ErrorCode, GroupBy, SenderGroup, SenderQuery } from "./api";

/** Una fila de remitentes: un grupo, o una dirección dentro de su dominio. */
export type SenderEntry = SenderGroup & {
  /** Clave del dominio que la contiene. */
  parent?: string;
};

/** Medianoche local, en segundos. */
const startOfDay = (): number => new Date().setHours(0, 0, 0, 0) / 1000;

/** Estado que comparten los paneles. Lo demás vive dentro de cada panel. */
export class Session {
  accounts = $state<Account[]>([]);
  /** `null`: todas las cuentas. */
  accountId = $state<number | null>(null);
  groupBy = $state<GroupBy>("address");
  inboxOnly = $state(false);
  /** `null`: todas. Vale igual en «Hoy» y en todo el correo. */
  category = $state<Category | null>(null);
  /** Pestaña «Hoy»: solo lo recibido hoy que sigue en Recibidos. */
  today = $state(false);
  private day = $state(startOfDay());
  /** Remitente cuyos correos se ven a la derecha. */
  focused = $state<SenderEntry | null>(null);
  /** Remitentes marcados para acciones en bloque. Un dominio y sus direcciones nunca van a la vez. */
  selected = $state<SenderEntry[]>([]);
  /** Sube cada vez que hay que volver a pedir listas. */
  revision = $state(0);
  progress = $state<Record<number, { analyzed: number; total: number; finished: boolean }>>({});
  /** Última sincronización de cada cuenta. `finishedAt`: la última que terminó bien. */
  syncs = $state<Record<number, { running: boolean; error: ErrorCode | null; finishedAt: number | null }>>({});

  constructor(readonly backend: Backend) {}

  get accountIds(): number[] | null {
    return this.accountId === null ? null : [this.accountId];
  }

  /** Correos a los que se limitan las listas y las acciones. */
  get scope(): Pick<SenderQuery, "accountIds" | "inboxOnly" | "category" | "since"> {
    return {
      accountIds: this.accountIds,
      inboxOnly: this.today || this.inboxOnly,
      category: this.category,
      since: this.today ? this.day : null,
    };
  }

  /** Cómo nombrar esas filas ante el backend. Si se mezclan niveles, por dirección. */
  sendersOf(entries: SenderEntry[]): { groupBy: GroupBy; keys: string[] } {
    const nested = entries.filter((entry) => entry.parent !== undefined).length;
    if (nested > 0 && nested < entries.length)
      return { groupBy: "address", keys: entries.flatMap((entry) => entry.addresses) };
    return { groupBy: nested > 0 ? "address" : this.groupBy, keys: entries.map((entry) => entry.key) };
  }

  showToday(today: boolean): void {
    if (today === this.today) return;
    this.day = startOfDay();
    this.today = today;
    this.clearSelection();
  }

  /** Tras medianoche, «Hoy» pasa a ser el día nuevo. */
  checkDay(): void {
    const day = startOfDay();
    if (day === this.day) return;
    this.day = day;
    if (this.today) this.clearSelection();
  }

  /** Devuelve la función para dejar de escuchar. */
  async start(): Promise<() => void> {
    const stop = await this.backend.onEvent((event) => this.handle(event));
    await this.reloadAccounts();
    return stop;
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
