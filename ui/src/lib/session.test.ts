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
    accountIds: null, groupBy: "address", inboxOnly: false, category: null, since: null, search: null, suggested: false, sort: "count",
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
    session.show("today");
    const chosen = { key: "a@x.test" } as SenderGroup;
    session.focused = chosen;
    session.updatePeriod();
    expect(session.focused).toEqual(chosen);
    vi.setSystemTime(new Date(2026, 0, 6, 0, 1));
    session.updatePeriod();
    expect(session.focused).toBeNull();
    expect(session.scope).toEqual({
      accountIds: null, inboxOnly: true, category: null, since: new Date(2026, 0, 6).getTime() / 1000,
    });
  } finally {
    vi.useRealTimers();
  }
});

test("1 día, 3 días y 1 semana cuentan desde ahora y avanzan sin quitar lo elegido", () => {
  vi.useFakeTimers({ now: new Date(2026, 0, 10, 15, 0) });
  try {
    const session = new Session(createMockBackend());
    const hours = () => (Date.now() / 1000 - session.scope.since!) / 3600;
    for (const [period, expected] of [["day", 24], ["threeDays", 72], ["week", 168]] as const) {
      session.show(period);
      expect(hours()).toBe(expected);
      expect(session.scope.inboxOnly).toBe(true);
    }
    const chosen = { key: "a@x.test" } as SenderGroup;
    session.selected = [chosen];
    const { view, revision } = session;
    vi.setSystemTime(new Date(2026, 0, 10, 15, 4));
    session.updatePeriod();
    expect(session.revision).toBe(revision);
    vi.setSystemTime(new Date(2026, 0, 10, 16, 0));
    session.updatePeriod();
    expect(hours()).toBe(168);
    expect(session.revision).toBe(revision + 1);
    expect(session.view).toBe(view);
    expect(session.selected).toEqual([chosen]);
  } finally {
    vi.useRealTimers();
  }
});
