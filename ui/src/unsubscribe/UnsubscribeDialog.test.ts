import { fireEvent, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { called, setup } from "../accounts/testing";
import { createMockBackend } from "../lib/mockBackend";
import UnsubscribeDialog from "./UnsubscribeDialog.svelte";

const KEYS = ["ofertas@tienda.example", "avisos@red.example", "alertas@banco.example"];

async function open(keys = KEYS, backend = createMockBackend()) {
  const onclose = vi.fn();
  await setup(UnsubscribeDialog, { backend, props: { accountIds: null, groupBy: "address", keys, onclose } });
  return { backend, onclose, user: userEvent.setup() };
}
const dialog = () => screen.getByRole("dialog");
const section = (name: RegExp) => within(screen.getByRole("region", { name }));

test("agrupa por método y muestra cada dominio antes de contactar", async () => {
  const { backend } = await open();
  await screen.findByRole("region", { name: /Altrbox enviará/ });
  expect(section(/Altrbox enviará/).getAllByText("tienda.example")).not.toHaveLength(0);
  expect(section(/navegador/).getAllByText("red.example")).not.toHaveLength(0);
  expect(section(/Solo por correo/).getAllByText("baja@banco.example")).not.toHaveLength(0);
  expect(called(backend, "previewUnsubscribe")).toEqual([[null, "address", KEYS]]);
  expect(called(backend, "confirmUnsubscribe")).toEqual([]);
});

test("confirma y muestra resultados como solicitada, con Abrir página y la papelera al final", async () => {
  const { backend, onclose, user } = await open();
  await user.click(await screen.findByRole("button", { name: "Pedir la baja" }));
  expect((await screen.findAllByText(/Baja solicitada/)).length).toBeGreaterThan(0);
  expect(dialog()).not.toHaveTextContent(/conseguid|completad|cancelada con éxito/i);
  expect(dialog()).toHaveTextContent("baja@banco.example");
  expect(called(backend, "openExternal")).toEqual([]);
  const pages = screen.getAllByRole("button", { name: /Abrir página/ });
  expect(pages).toHaveLength(1);
  await user.click(pages[0]!);
  expect(called(backend, "openExternal")).toEqual([["https://red.example/baja"]]);
  expect(screen.getByRole("button", { name: "Cerrar" })).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Mandar también lo antiguo a la papelera" }));
  expect(onclose).toHaveBeenCalledWith(true);
});

test("sin remitentes con baja lo dice y no permite confirmar", async () => {
  await open(["luis@gmail.com"]);
  expect(await screen.findByText(/Ninguno de estos remitentes ofrece baja/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Pedir la baja|Continuar/ })).toBeNull();
});

test("solo por correo no permite confirmar", async () => {
  await open(["alertas@banco.example"]);
  await screen.findByRole("region", { name: /Solo por correo/ });
  expect(screen.queryByRole("button", { name: /Pedir la baja|Continuar/ })).toBeNull();
});

test("es modal, enfoca Cancelar y Escape cierra sin contactar", async () => {
  const { backend, onclose } = await open();
  expect(dialog()).toHaveProperty("open", true);
  expect(screen.getByRole("button", { name: "Cancelar" })).toHaveFocus();
  await fireEvent(dialog(), new Event("cancel", { cancelable: true }));
  expect(onclose).toHaveBeenCalledWith(false);
  expect(called(backend, "confirmUnsubscribe")).toEqual([]);
});

test("si la vista previa caducó, pide otra y no cierra", async () => {
  const backend = createMockBackend();
  const { onclose, user } = await open(KEYS, backend);
  const confirm = await screen.findByRole("button", { name: "Pedir la baja" });
  backend.failNext("confirmUnsubscribe", "preview_expired");
  await user.click(confirm);
  expect(await screen.findByRole("alert")).toHaveTextContent("caducó");
  await vi.waitFor(() => expect(called(backend, "previewUnsubscribe")).toHaveLength(2));
  expect(await screen.findByRole("button", { name: "Pedir la baja" })).toBeEnabled();
  expect(onclose).not.toHaveBeenCalled();
});

test("si falla la vista previa, ofrece reintentar", async () => {
  const backend = createMockBackend();
  backend.failNext("previewUnsubscribe", "network");
  const { user } = await open(KEYS, backend);
  await user.click(await screen.findByRole("button", { name: "Reintentar" }));
  expect(await screen.findByRole("button", { name: "Pedir la baja" })).toBeInTheDocument();
});

test("al desmontarse no vuelve a avisar: un onclose(true) no lo pisa un false", async () => {
  const onclose = vi.fn();
  const { unmount } = await setup(UnsubscribeDialog, {
    props: { accountIds: null, groupBy: "address", keys: KEYS, onclose },
  });
  unmount();
  expect(onclose).not.toHaveBeenCalled();
});
