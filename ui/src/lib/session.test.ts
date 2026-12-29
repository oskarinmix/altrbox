import { expect, test, vi } from "vitest";
import type { SenderGroup } from "./api";
import { createMockBackend } from "./mockBackend";
import { errorText, formatSize } from "./format";
import { Session } from "./session.svelte";

test("la sesión carga cuentas y reacciona a los eventos", async () => {
  const backend = createMockBackend();
  const session = new Session(backend);
  const stop = await session.start();
  expect(session.accounts).toHaveLength(2);
  const before = session.revision;
  backend.emit({ type: "sendersChanged" });
  backend.emit({ type: "accountStatusChanged", accountId: 1, status: "needsReconnect" });
  expect(session.revision).toBe(before + 1);
  expect(session.accounts[0]?.status).toBe("needsReconnect");
  stop();
  backend.emit({ type: "sendersChanged" });
  expect(session.revision).toBe(before + 1);
});

test("la papelera simulada oculta, deshace y ejecuta", async () => {
  const backend = createMockBackend({ undoMs: 5 });
  const query = {
    accountIds: null, groupBy: "address", inboxOnly: false, category: null, since: null, search: null, sort: "count",
    descending: true, offset: 0, limit: 50,
  } as const;
  const count = async () => (await backend.listSenders(query)).totalMessages;
  const total = await count();
  const selection = {
    accountIds: null, inboxOnly: false, category: null, since: null, search: null,
    target: { type: "messages", ids: [2] },
  } as const;
  const preview = async () =>
    backend.previewTrash({ ...selection, target: { type: "messages", ids: [2] } });
  const first = await backend.confirmTrash((await preview()).previewId, true);
  expect(await count()).toBe(total - 1);
  await backend.undoOperation(first.id);
  expect(await count()).toBe(total);
  await backend.confirmTrash((await preview()).previewId, true);
  await expect.poll(async () => (await backend.listOperations()).length).toBe(0);
  expect(await count()).toBe(total - 1);
});

test("textos", () => {
  expect(formatSize(95_400_000)).toBe("95,4 MB");
  expect(errorText({ code: "auth_failed" })).toContain("contraseña");
  expect(errorText(new Error("x"))).toContain("Grust");
});

test("al cambiar el día, «Hoy» pasa al nuevo y se quita lo elegido", () => {
  vi.useFakeTimers({ now: new Date(2026, 0, 5, 23, 59) });
  try {
    const session = new Session(createMockBackend());
    session.showToday(true);
    const chosen = { key: "a@x.test" } as SenderGroup;
    session.focused = chosen;
    session.checkDay();
    expect(session.focused).toEqual(chosen);
    vi.setSystemTime(new Date(2026, 0, 6, 0, 1));
    session.checkDay();
    expect(session.focused).toBeNull();
    expect(session.scope).toEqual({
      accountIds: null, inboxOnly: true, category: null, since: new Date(2026, 0, 6).getTime() / 1000,
    });
  } finally {
    vi.useRealTimers();
  }
});
