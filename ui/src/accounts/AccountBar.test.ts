import { fireEvent, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { createMockBackend, sampleAccounts } from "../lib/mockBackend";
import AccountBar from "./AccountBar.svelte";
import { called, setup } from "./testing";

const selector = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Cuenta" });

test("elige una cuenta o todas y limpia la selección", async () => {
  const { session } = await setup(AccountBar);
  const user = userEvent.setup();
  expect([...selector().options].map((o) => o.text)).toEqual(["Todas", "ana@gmail.com", "trabajo@gmail.com"]);
  session.selected = [{ key: "x" } as never];
  await user.selectOptions(selector(), "trabajo@gmail.com");
  expect(session.accountId).toBe(2);
  expect(session.selected).toEqual([]);
  await user.selectOptions(selector(), "Todas");
  expect(session.accountId).toBeNull();
});

test("muestra el progreso del análisis y lo quita al terminar", async () => {
  const { backend } = await setup(AccountBar);
  expect(screen.queryByRole("progressbar")).toBeNull();
  backend.emit({ type: "syncProgress", accountId: 1, analyzed: 62, total: 100, finished: false });
  expect(await screen.findByText(/Analizando 62 %/)).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", "62");
  backend.emit({ type: "syncProgress", accountId: 1, analyzed: 100, total: 100, finished: true });
  await vi.waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull());
});

test("actualizar pide una sincronización y cuenta el fallo", async () => {
  const backend = createMockBackend();
  await setup(AccountBar, { backend });
  backend.failNext("syncNow", "network");
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Actualizar" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("No hay conexión");
  await user.click(screen.getByRole("button", { name: "Actualizar" }));
  expect(called(backend, "syncNow")).toHaveLength(2);
  await vi.waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("añade otra cuenta desde un diálogo que se cierra al terminar", async () => {
  const { session } = await setup(AccountBar);
  const user = userEvent.setup();
  const opener = screen.getByRole("button", { name: "Añadir cuenta" });
  await user.click(opener);
  await user.type(screen.getByLabelText("Dirección de Gmail"), "nueva@gmail.com");
  await user.type(screen.getByLabelText("Contraseña de aplicación"), "secreto");
  await user.click(screen.getByRole("button", { name: "Conectar" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(session.accounts).toHaveLength(3);
  expect(opener).toHaveFocus();
});

test("Escape cierra el diálogo sin hacer nada", async () => {
  const { backend } = await setup(AccountBar);
  await userEvent.setup().click(screen.getByRole("button", { name: "Añadir cuenta" }));
  await fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(called(backend, "addAccount")).toEqual([]);
});

test("quitar pide elegir la cuenta, confirmar y aclara que Gmail no se toca", async () => {
  const { backend, session } = await setup(AccountBar);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Quitar cuenta" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(screen.getByRole("dialog")).toHaveTextContent("En Gmail no se toca nada");
  const confirm = dialog.getByRole("button", { name: "Quitar de Grust" });
  expect(confirm).toBeDisabled();
  await user.selectOptions(dialog.getByRole("combobox"), "trabajo@gmail.com");
  expect(called(backend, "removeAccount")).toEqual([]);
  await user.click(confirm);
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(called(backend, "removeAccount")).toEqual([[2]]);
  expect(session.accounts.map((a) => a.id)).toEqual([1]);
});

test("reconecta la cuenta que lo necesita", async () => {
  const accounts = sampleAccounts();
  accounts[1]!.status = "needsReconnect";
  const { backend, session } = await setup(AccountBar, { backend: createMockBackend({ accounts }) });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Reconectar trabajo@gmail.com" }));
  expect(screen.queryByLabelText("Dirección de Gmail")).toBeNull();
  await user.type(screen.getByLabelText("Contraseña de aplicación"), "secreto");
  await user.click(screen.getByRole("button", { name: "Conectar" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(called(backend, "reconnectAccount")).toEqual([[2, "secreto"]]);
  expect(session.accounts[1]?.status).toBe("ok");
  expect(screen.queryByRole("button", { name: /Reconectar/ })).toBeNull();
});
