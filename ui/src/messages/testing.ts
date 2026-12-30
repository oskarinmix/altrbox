// Tests only.
import type { SenderGroup, SenderQuery } from "../lib/api";
import type { MockBackend } from "../lib/mockBackend";

/** jsdom does not implement modal opening of `<dialog>`. */
export function stubDialog(): void {
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
  };
}

export async function groups(backend: MockBackend, over: Partial<SenderQuery> = {}): Promise<SenderGroup[]> {
  const page = await backend.listSenders({
    accountIds: null, groupBy: "address", inboxOnly: false, category: null, since: null, search: null, suggested: false, sort: "count",
    descending: true, offset: 0, limit: 100, ...over,
  });
  return page.groups;
}

/** Holds the responses to release them in whatever order the test wants. */
export function hold<M extends "listMessages" | "previewTrash" | "openMessage">(backend: MockBackend, method: M) {
  const real = backend[method] as (arg: never) => Promise<unknown>;
  const pending: (() => Promise<void>)[] = [];
  backend[method] = ((arg: never) =>
    new Promise((resolve, reject) => {
      pending.push(async () => {
        await real(arg).then(resolve, reject);
      });
    })) as MockBackend[M];
  return pending;
}
