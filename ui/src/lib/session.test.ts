import { expect, test, vi } from "vitest";
import type { MailScope, SenderGroup } from "./api";
import { createMockBackend } from "./mockBackend";
import { errorText, formatSize } from "./format";
import { COUNT_GAP, Session } from "./session.svelte";

test("the session loads accounts and reacts to events", async () => {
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

test("the mock trash hides, undoes and executes", async () => {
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

test("texts", () => {
  expect(formatSize(95_400_000)).toBe("95,4 MB");
  expect(errorText({ code: "auth_failed" })).toContain("contraseña");
  expect(errorText(new Error("x"))).toContain("Altrbox");
});

test('when the day changes, "Today" moves to the new one and the selection is cleared', () => {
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

test("1 day, 3 days and 1 week count from now and advance without clearing the selection", () => {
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

/** Session with the counts held until their door is knocked on. */
async function counting() {
  const backend = createMockBackend();
  const real = backend.countMessages;
  const requests: { scopes: MailScope[]; answer: () => Promise<unknown> }[] = [];
  backend.countMessages = (scopes) =>
    new Promise((resolve) =>
      requests.push({ scopes, answer: async () => { resolve(await real(scopes)); await vi.advanceTimersByTimeAsync(0); } }),
    );
  const session = new Session(backend);
  const stop = await session.start();
  await vi.advanceTimersByTimeAsync(0);
  return { backend, session, stop, requests };
}

test("consecutive notices are merged and there are never two counts at once", async () => {
  vi.useFakeTimers();
  try {
    const { backend, stop, requests } = await counting();
    const change = async () => {
      backend.emit({ type: "sendersChanged" });
      await vi.advanceTimersByTimeAsync(0);
    };
    expect(requests).toHaveLength(1);
    expect(requests[0]!.scopes).toHaveLength(11);
    await change();
    await change();
    await vi.advanceTimersByTimeAsync(COUNT_GAP * 3);
    expect(requests).toHaveLength(1);
    await requests[0]!.answer();
    await change();
    expect(requests).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(COUNT_GAP);
    expect(requests).toHaveLength(2);
    await requests[1]!.answer();
    await vi.advanceTimersByTimeAsync(COUNT_GAP * 3);
    expect(requests).toHaveLength(2);
    stop();
  } finally {
    vi.useRealTimers();
  }
});

test("a response from another view is not shown, and changing view does not wait for the pause", async () => {
  vi.useFakeTimers();
  try {
    const { session, stop, requests } = await counting();
    session.category = "social";
    await vi.advanceTimersByTimeAsync(0);
    await requests[0]!.answer();
    expect(session.tabCount(null)).toBeUndefined();
    expect(requests).toHaveLength(2);
    await requests[1]!.answer();
    expect(session.tabCount(null)).toBe(85);
    session.category = null;
    await vi.advanceTimersByTimeAsync(0);
    expect(requests).toHaveLength(3);
    stop();
  } finally {
    vi.useRealTimers();
  }
});

test("the open tab counts from the same moment as its list, and the others advance with time", async () => {
  vi.useFakeTimers({ now: new Date(2026, 0, 10, 15, 0) });
  try {
    const { session, stop, requests } = await counting();
    await requests[0]!.answer();
    session.show("week");
    await vi.advanceTimersByTimeAsync(0);
    expect(requests.at(-1)!.scopes[4]).toEqual(session.scope);
    await requests.at(-1)!.answer();
    session.show(null);
    await vi.advanceTimersByTimeAsync(0);
    await requests.at(-1)!.answer();
    const count = requests.length;
    await vi.advanceTimersByTimeAsync(360_000);
    session.updatePeriod();
    await vi.advanceTimersByTimeAsync(0);
    expect(requests).toHaveLength(count + 1);
    expect(requests.at(-1)!.scopes[2]!.since).toBe(Date.now() / 1000 - 86_400);
    stop();
  } finally {
    vi.useRealTimers();
  }
});
