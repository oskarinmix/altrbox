import { fireEvent, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import type { MessageRow } from "../lib/api";
import { createMockBackend, sampleAccounts } from "../lib/mockBackend";
import TopBar from "./TopBar.svelte";
import { called, setup } from "./testing";

const settings = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(screen.getByRole("button", { name: "Ajustes" }));
  return within(screen.getByRole("dialog", { name: "Ajustes" }));
};

test("desde Ajustes se elige una cuenta o todas y se limpia la selección", async () => {
  const { session } = await setup(TopBar);
  const user = userEvent.setup();
  expect(screen.queryByText("ana@gmail.com")).toBeNull();
  const dialog = await settings(user);
  const selector = dialog.getByRole<HTMLSelectElement>("combobox", { name: "Ver el correo de" });
  expect([...selector.options].map((o) => o.text)).toEqual(["Todas las cuentas", "ana@gmail.com", "trabajo@gmail.com"]);
  session.selected = [{ key: "x" } as never];
  await user.selectOptions(selector, "trabajo@gmail.com");
  expect(session.accountId).toBe(2);
  expect(session.selected).toEqual([]);
  await user.click(dialog.getByRole("button", { name: "Listo" }));
  // Fuera de Ajustes se avisa de que faltan cuentas por ver.
  await user.click(screen.getByRole("button", { name: /^Solo trabajo@gmail.com/ }));
  expect(session.accountId).toBeNull();
  expect(screen.queryByRole("button", { name: /^Solo/ })).toBeNull();
});

test("cambia entre todo el correo y los periodos", async () => {
  const { session } = await setup(TopBar);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Hoy" }));
  expect(session.period).toBe("today");
  expect(screen.getByRole("button", { name: "Hoy" })).toHaveAttribute("aria-current", "page");
  for (const [name, period] of [["1 día", "day"], ["3 días", "threeDays"], ["1 semana", "week"]] as const) {
    await user.click(screen.getByRole("button", { name }));
    expect(session.period).toBe(period);
  }
  await user.click(screen.getByRole("button", { name: "Todo el correo" }));
  expect(session.period).toBeNull();
});

test("muestra el progreso del análisis y lo quita al terminar", async () => {
  const { backend } = await setup(TopBar);
  expect(screen.queryByRole("progressbar")).toBeNull();
  backend.emit({ type: "syncProgress", accountId: 1, analyzed: 62, total: 100, finished: false });
  expect(await screen.findByText(/Analizando 62 %/)).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", "62");
  backend.emit({ type: "syncProgress", accountId: 1, analyzed: 100, total: 100, finished: true });
  await vi.waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull());
});

test("actualizar se ve trabajando hasta que termina", async () => {
  const backend = createMockBackend({ syncMs: 50 });
  await setup(TopBar, { backend });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Actualizar" }));
  const working = screen.getByRole("button", { name: "Actualizando…" });
  expect(working).toBeDisabled();
  expect(working).toHaveAttribute("aria-busy", "true");
  expect(await screen.findByText(/^Actualizado \d/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Actualizar" })).toBeEnabled();
  // También cuando la empieza Altrbox por su cuenta.
  backend.emit({ type: "syncStatus", accountId: 1, running: true, error: null });
  expect(await screen.findByRole("button", { name: "Actualizando…" })).toBeInTheDocument();
});

test("cuenta por qué no se pudo actualizar", async () => {
  const backend = createMockBackend();
  const { session } = await setup(TopBar, { backend });
  backend.emit({ type: "syncProgress", accountId: 2, analyzed: 5, total: 10, finished: false });
  backend.emit({ type: "syncStatus", accountId: 2, running: false, error: "network" });
  expect(await screen.findByRole("alert")).toHaveTextContent(/trabajo@gmail.com: No hay conexión/);
  expect(screen.queryByRole("progressbar")).toBeNull();
  backend.emit({ type: "syncStatus", accountId: 2, running: false, error: null });
  await vi.waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(session.syncs[2]?.finishedAt).not.toBeNull();
  backend.failNext("syncNow", "internal");
  await userEvent.setup().click(screen.getByRole("button", { name: "Actualizar" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Algo falló");
});

test("añade otra cuenta desde Ajustes y vuelve a la lista", async () => {
  const { session } = await setup(TopBar);
  const user = userEvent.setup();
  const dialog = await settings(user);
  await user.click(dialog.getByRole("button", { name: "Añadir cuenta" }));
  await user.type(screen.getByLabelText("Dirección de Gmail"), "nueva@gmail.com");
  await user.type(screen.getByLabelText("Contraseña de aplicación"), "secreto");
  await user.click(screen.getByRole("button", { name: "Conectar" }));
  expect(await screen.findByRole("list", { name: "Cuentas" })).toHaveTextContent("nueva@gmail.com");
  expect(session.accounts).toHaveLength(3);
  await user.click(screen.getByRole("button", { name: "Listo" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("button", { name: "Ajustes" })).toHaveFocus();
});

test("Escape cierra el diálogo sin hacer nada", async () => {
  const { backend } = await setup(TopBar);
  const user = userEvent.setup();
  await user.click((await settings(user)).getByRole("button", { name: "Añadir cuenta" }));
  await fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(called(backend, "addAccount")).toEqual([]);
});

test("quitar pide confirmación y aclara que Gmail no se toca", async () => {
  const { backend, session } = await setup(TopBar);
  const user = userEvent.setup();
  const dialog = await settings(user);
  await user.click(dialog.getByRole("button", { name: "Quitar trabajo@gmail.com" }));
  expect(screen.getByRole("dialog", { name: "Quitar cuenta" })).toHaveTextContent("En Gmail no se toca nada");
  expect(screen.getByRole("dialog")).toHaveTextContent("trabajo@gmail.com");
  expect(called(backend, "removeAccount")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Quitar de Altrbox" }));
  await vi.waitFor(() => expect(session.accounts.map((a) => a.id)).toEqual([1]));
  expect(called(backend, "removeAccount")).toEqual([[2]]);
  expect(await screen.findByRole("list", { name: "Cuentas" })).not.toHaveTextContent("trabajo@gmail.com");
});

test("reconecta la cuenta que lo necesita", async () => {
  const accounts = sampleAccounts();
  accounts[1]!.status = "needsReconnect";
  const { backend, session } = await setup(TopBar, { backend: createMockBackend({ accounts }) });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Reconectar trabajo@gmail.com" }));
  expect(screen.queryByLabelText("Dirección de Gmail")).toBeNull();
  await user.type(screen.getByLabelText("Contraseña de aplicación"), "secreto");
  await user.click(screen.getByRole("button", { name: "Conectar" }));
  expect(await screen.findByRole("list", { name: "Cuentas" })).toHaveTextContent("Conectada");
  expect(called(backend, "reconnectAccount")).toEqual([[2, "secreto"]]);
  expect(session.accounts[1]?.status).toBe("ok");
  expect(screen.queryByRole("button", { name: /Reconectar/ })).toBeNull();
});

test("cada pestaña dice cuántos correos se verían al pulsarla", async () => {
  const now = Math.floor(Date.now() / 1000);
  const mail = (id: number, days: number, address = "a@x.test", inInbox = true): MessageRow => ({
    id, accountId: 1, address, name: null, subject: "Hola", date: now - days * 86_400, size: 1,
    seen: true, flagged: false, inInbox, transactional: false,
  });
  const messages = [mail(1, 0), mail(2, 2), mail(3, 5, "a@tienda.test"), mail(4, 30), mail(5, 0, "b@x.test", false)];
  const { backend, session } = await setup(TopBar, { backend: createMockBackend({ messages }) });
  const tab = (name: string) => screen.getByRole("button", { name });
  const names = ["Todo el correo", "Hoy", "1 día", "3 días", "1 semana"];
  const shown = () => names.map((name) => tab(name).querySelector(".count")?.textContent);
  await vi.waitFor(() => expect(shown()).toEqual(["5", "1", "1", "2", "3"]));
  expect(tab("Hoy")).toHaveAccessibleDescription("1 correo");
  expect(tab("Todo el correo")).toHaveAccessibleDescription("5 correos");
  expect(called(backend, "countMessages")).toHaveLength(1);
  // Siguen la categoría elegida.
  session.category = "promotions";
  await vi.waitFor(() => expect(shown()).toEqual(["1", "0", "0", "0", "1"]));
});

test("si no se puede contar, no se enseñan números ni errores", async () => {
  const backend = createMockBackend();
  backend.failNext("countMessages", "storage");
  await setup(TopBar, { backend });
  await vi.waitFor(() => expect(called(backend, "countMessages")).toHaveLength(1));
  expect(document.querySelector(".count")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});
