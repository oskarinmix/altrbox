import { render, screen, waitFor } from "@testing-library/svelte";
import type { ComponentProps } from "svelte";
import userEvent from "@testing-library/user-event";
import { beforeAll, expect, test, vi } from "vitest";
import type { TrashSelection } from "../lib/api";
import { createMockBackend, sampleAccounts } from "../lib/mockBackend";
import TrashDialog from "./TrashDialog.svelte";
import { hold, stubDialog } from "./testing";

beforeAll(stubDialog);

// SHOP has orders among its subjects; NEWS does not.
const SHOP = "ofertas@tienda.example";
const NEWS = "news@tienda.example";

function setup(
  keys = [SHOP],
  backend = createMockBackend(),
  target: ComponentProps<typeof TrashDialog>["target"] = { type: "senders", groupBy: "address", keys, picked: [] },
) {
  const onclose = vi.fn();
  const ondone = vi.fn();
  // `props`: the `target` property would clash with the mount option of the same name.
  render(TrashDialog, {
    props: {
      backend, accounts: sampleAccounts(), accountIds: null, inboxOnly: false, category: null, since: null, search: null,
      target, onclose, ondone,
    },
  });
  return { backend, onclose, ondone, user: userEvent.setup() };
}

const confirmButton = () => screen.getByRole("button", { name: /a la papelera$/ });
const ready = () => waitFor(() => expect(confirmButton()).toBeEnabled());
const calls = (backend: ReturnType<typeof createMockBackend>, method: string) =>
  backend.calls.filter((c) => c.method === method);
const lastSelection = (backend: ReturnType<typeof createMockBackend>) =>
  calls(backend, "previewTrash").at(-1)!.args[0] as TrashSelection;

test("shows total, size, breakdown and excluded ones; starred ones are not checked", async () => {
  const { backend } = setup();
  await screen.findByText(/Total: 77 correos/);
  expect(screen.getByText(/MB/)).toBeInTheDocument();
  expect(screen.getByText("ana@gmail.com")).toBeInTheDocument();
  expect(screen.getByText("trabajo@gmail.com")).toBeInTheDocument();
  expect(screen.getAllByText(new RegExp(SHOP))).toHaveLength(2);
  expect(screen.getByText(/4 destacados/)).toBeInTheDocument();
  expect(screen.getByText(/0 de remitentes protegidos/)).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: "Incluir destacados" })).not.toBeChecked();
  expect(lastSelection(backend).target).toMatchObject({ scope: { type: "all" }, includeFlagged: false });
});

test("every change requests a new preview", async () => {
  const { backend, user } = setup();
  await screen.findByText(/Total: 77 correos/);
  await user.click(screen.getByRole("checkbox", { name: "Incluir destacados" }));
  await screen.findByText(/Total: 80 correos/);
  await user.click(screen.getByRole("radio", { name: /Todos menos/ }));
  const count = screen.getByRole("spinbutton", { name: "Cuántos conservar" });
  await user.clear(count);
  await user.type(count, "100");
  await screen.findByText(/Total: 13 correos/);
  await user.click(screen.getByRole("radio", { name: /Anteriores a/ }));
  // Without a date there is no preview to confirm.
  expect(screen.queryByText(/Total:/)).not.toBeInTheDocument();
  expect(confirmButton()).toBeDisabled();
  await user.type(screen.getByLabelText("Fecha límite"), "2001-02-03");
  await screen.findByText(/Total: 0 correos/);
  expect(lastSelection(backend).target).toMatchObject({
    scope: { type: "olderThan", date: new Date(2001, 1, 3).getTime() / 1000 },
  });
  expect(confirmButton()).toBeDisabled();
});

test("only the latest preview is confirmed, even if responses arrive out of order", async () => {
  const backend = createMockBackend();
  const pending = hold(backend, "previewTrash");
  const { user, ondone } = setup([SHOP], backend);
  await waitFor(() => expect(pending).toHaveLength(1));
  await user.click(screen.getByRole("checkbox", { name: "Incluir destacados" }));
  await waitFor(() => expect(pending).toHaveLength(2));
  await pending[1]!();
  await screen.findByText(/Total: 80 correos/);
  await pending[0]!();
  expect(screen.getByText(/Total: 80 correos/)).toBeInTheDocument();
  expect(screen.queryByText(/Total: 77/)).not.toBeInTheDocument();
  await user.click(screen.getByRole("checkbox", { name: /recibos, pedidos o códigos/ }));
  await ready();
  await user.click(confirmButton());
  await waitFor(() => expect(ondone).toHaveBeenCalled());
  const operation = (await backend.listOperations())[0]!;
  expect(operation.total).toBe(120);
});

test("while the new preview is on its way the previous one cannot be confirmed", async () => {
  const backend = createMockBackend();
  const pending = hold(backend, "previewTrash");
  const { user } = setup([NEWS], backend);
  await waitFor(() => expect(pending).toHaveLength(1));
  await pending[0]!();
  await ready();
  await user.click(screen.getByRole("checkbox", { name: "Incluir destacados" }));
  expect(confirmButton()).toBeDisabled();
  expect(screen.queryByText(/Total:/)).not.toBeInTheDocument();
});

test("without checking the box, everything but the receipts is sent", async () => {
  const { backend, user, ondone } = setup();
  const accept = await screen.findByRole("checkbox", { name: /recibos, pedidos o códigos/ });
  expect(accept).not.toBeChecked();
  const shown = () => Number(/Mandar (\d+)/.exec(confirmButton().textContent!)![1]);
  const { total, transactional } = await backend.previewTrash(lastSelection(backend));
  expect(shown()).toBe(total - transactional);
  await user.click(accept);
  expect(shown()).toBe(total);
  await user.click(accept);
  await user.click(confirmButton());
  await waitFor(() => expect(ondone).toHaveBeenCalled());
  expect(calls(backend, "confirmTrash")[0]!.args[1]).toBe(false);
  expect((await backend.listOperations())[0]!.total).toBe(total - transactional);
});

test("if they all look like receipts the box must be checked", async () => {
  const backend = createMockBackend();
  const { messages } = await backend.listMessages({
    accountIds: null, groupBy: "address", key: SHOP, inboxOnly: false, category: null, since: null, search: null, offset: 0, limit: 200,
  });
  const ids = messages.filter((m) => m.transactional).map((m) => m.id);
  const { user, ondone } = setup([], backend, { type: "messages", ids });
  const accept = await screen.findByRole("checkbox", { name: /recibos, pedidos o códigos/ });
  expect(confirmButton()).toBeDisabled();
  await user.click(accept);
  await user.click(confirmButton());
  await waitFor(() => expect(ondone).toHaveBeenCalled());
  expect(calls(backend, "confirmTrash")[0]!.args[1]).toBe(true);
});

test("preview_expired requests another preview without closing", async () => {
  const { backend, user, ondone, onclose } = setup([NEWS]);
  await ready();
  backend.failNext("confirmTrash", "preview_expired");
  await user.click(confirmButton());
  await screen.findByText(/caducó/);
  await ready();
  expect(calls(backend, "previewTrash")).toHaveLength(2);
  expect(ondone).not.toHaveBeenCalled();
  expect(onclose).not.toHaveBeenCalled();
  await user.click(confirmButton());
  await waitFor(() => expect(ondone).toHaveBeenCalled());
});

test("if the preview fails it can be retried", async () => {
  const backend = createMockBackend();
  backend.failNext("previewTrash", "network");
  const { user } = setup([SHOP], backend);
  await user.click(await screen.findByRole("button", { name: "Reintentar" }));
  await screen.findByText(/Total: 77/);
});

test("Escape and Cancel close without confirming; focus starts on Cancel", async () => {
  const { backend, user, onclose } = setup([NEWS]);
  await ready();
  expect(screen.getByRole("button", { name: "Cancelar" })).toHaveFocus();
  screen.getByRole("dialog").dispatchEvent(new Event("cancel", { cancelable: true }));
  await user.click(screen.getByRole("button", { name: "Cancelar" }));
  expect(onclose).toHaveBeenCalledTimes(2);
  expect(calls(backend, "confirmTrash")).toHaveLength(0);
});
