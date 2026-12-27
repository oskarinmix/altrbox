import { getContext, setContext } from "svelte";
import type { Account, Backend, EngineEvent, GroupBy, SenderGroup } from "./api";

/** Estado que comparten los paneles. Lo demás vive dentro de cada panel. */
export class Session {
  accounts = $state<Account[]>([]);
  /** `null`: todas las cuentas. */
  accountId = $state<number | null>(null);
  groupBy = $state<GroupBy>("address");
  inboxOnly = $state(false);
  /** Remitente cuyos correos se ven a la derecha. */
  focused = $state<SenderGroup | null>(null);
  /** Remitentes marcados para acciones en bloque. */
  selected = $state<SenderGroup[]>([]);
  /** Sube cada vez que hay que volver a pedir listas. */
  revision = $state(0);
  progress = $state<Record<number, { analyzed: number; total: number; finished: boolean }>>({});

  constructor(readonly backend: Backend) {}

  get accountIds(): number[] | null {
    return this.accountId === null ? null : [this.accountId];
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
    if (event.type === "accountStatusChanged")
      this.accounts = this.accounts.map((a) =>
        a.id === event.accountId ? { ...a, status: event.status } : a,
      );
  }
}

const KEY = Symbol("session");
export const provideSession = (session: Session): Session => setContext(KEY, session);
export const useSession = (): Session => getContext<Session>(KEY);
