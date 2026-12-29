import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeAll, expect, test, vi } from "vitest";
import type { MessageQuery, MessageSelection, TrashSelection } from "../lib/api";
import { createMockBackend, sampleMessages } from "../lib/mockBackend";
import { Session } from "../lib/session.svelte";
import TestHarness from "./TestHarness.svelte";
import { groups, hold, stubDialog } from "./testing";

vi.mock("../unsubscribe/UnsubscribeDialog.svelte", () => import("./UnsubscribeStub.svelte"));
beforeAll(stubDialog);

const SHOP = "ofertas@tienda.example";
const NEWS = "news@tienda.example";
const PEOPLE = "luis@gmail.com";

async function setup(focus: string | null = SHOP, backend = createMockBackend()) {
  const session = new Session(backend);
  await session.start();
  const all = await groups(backend);
  const group = (key: string) => all.find((g) => g.key === key)!;
  if (focus !== null) session.focused = group(focus);
  render(TestHarness, { session });
  return { backend, session, group, user: userEvent.setup() };
}

const rows = () => within(screen.getByRole("list", { name: "Correos del remitente" })).getAllByRole("listitem");
const boxes = () => within(screen.getByRole("list", { name: "Correos del remitente" })).getAllByRole("checkbox");
const lists = (backend: ReturnType<typeof createMockBackend>) =>
  backend.calls.filter((c) => c.method === "listMessages").map((c) => c.args[0] as MessageQuery);

test("sin nada elegido explica qué hacer", async () => {
  const { backend } = await setup(null);
  expect(screen.getByText(/Elige un remitente/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /papelera/ })).not.toBeInTheDocument();
  expect(lists(backend)).toHaveLength(0);
});

test("lista por páginas de 100 los correos del remitente enfocado", async () => {
  const { backend, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  expect(screen.getByRole("heading")).toHaveTextContent("Tienda Ejemplo");
  expect(screen.getByText("120 correos")).toBeInTheDocument();
  expect(rows()[0]).toHaveTextContent("Rebajas de invierno");
  await user.click(screen.getByRole("button", { name: "Cargar más" }));
  await waitFor(() => expect(rows()).toHaveLength(120));
  expect(lists(backend).map((q) => [q.offset, q.limit])).toEqual([[0, 100], [100, 100]]);
  expect(screen.queryByRole("button", { name: "Cargar más" })).not.toBeInTheDocument();
  expect(screen.getAllByTitle("Destacado").length).toBeGreaterThan(0);
  expect(screen.getAllByTitle(/Parece un recibo/).length).toBeGreaterThan(0);
});

test("varios remitentes marcados: resumen y papelera de remitentes", async () => {
  const { backend, session, group, user } = await setup(PEOPLE);
  session.selected = [group(NEWS), group(PEOPLE)];
  await screen.findByText("2 remitentes · 39 correos");
  await user.click(screen.getByRole("button", { name: "A la papelera" }));
  await screen.findByText(/Total: 38 correos/);
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.target).toMatchObject({ type: "senders", keys: [NEWS, PEOPLE] });
});

test("con correos marcados la acción los manda solo a ellos y después limpia la selección", async () => {
  const { backend, session, group, user } = await setup(NEWS);
  session.selected = [group(NEWS)];
  await waitFor(() => expect(rows()).toHaveLength(30));
  await user.click(boxes()[0]!);
  await user.click(boxes()[2]!);
  await user.click(screen.getByRole("button", { name: "Mandar 2 a la papelera" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).queryByRole("radio")).not.toBeInTheDocument();
  await within(dialog).findByText(/Total: 2 correos/);
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.target).toMatchObject({ type: "messages" });
  await user.click(within(dialog).getByRole("button", { name: /a la papelera$/ }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  expect(session.selected).toEqual([]);
  await waitFor(() => expect(rows()).toHaveLength(28));
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(0);
});

test("al cambiar la revisión recarga y conserva las casillas de los que siguen", async () => {
  const { backend, session, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.click(screen.getByRole("button", { name: "Cargar más" }));
  await waitFor(() => expect(rows()).toHaveLength(120));
  const list = await backend.listMessages({ ...lists(backend)[0]!, limit: 200 });
  await user.click(boxes()[1]!);
  await user.click(boxes()[110]!);
  // Otra vía borra el segundo correo marcado.
  const preview = await backend.previewTrash({
    accountIds: null, inboxOnly: false, category: null, since: null, search: null, target: { type: "messages", ids: [list.messages[1]!.id] },
  });
  await backend.confirmTrash(preview.previewId, true);
  await waitFor(() => expect(rows()).toHaveLength(119));
  expect(session.revision).toBeGreaterThan(1);
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(1);
  expect(boxes()[109]).toBeChecked();
});

test("una respuesta atrasada de otro remitente no se muestra", async () => {
  const backend = createMockBackend();
  const pending = hold(backend, "listMessages");
  const { session, group } = await setup(SHOP, backend);
  await waitFor(() => expect(pending).toHaveLength(1));
  session.focused = group(PEOPLE);
  await waitFor(() => expect(pending).toHaveLength(2));
  await pending[1]!();
  await waitFor(() => expect(rows()).toHaveLength(9));
  await pending[0]!();
  expect(rows()).toHaveLength(9);
  expect(screen.queryByText("Rebajas de invierno")).not.toBeInTheDocument();
});

test("un error de la lista ofrece reintentar", async () => {
  const backend = createMockBackend();
  backend.failNext("listMessages", "network");
  const { user } = await setup(SHOP, backend);
  await user.click(await screen.findByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(rows()).toHaveLength(100));
});

test("volver del lector conserva la lista, la posición y el foco", async () => {
  const { user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  const list = screen.getByRole("list", { name: "Correos del remitente" });
  const scroller = list.parentElement!;
  scroller.scrollTop = 240;
  const row = within(rows()[5]!).getByRole("button");
  await user.click(row);
  await screen.findByTitle("Contenido del correo");
  expect(list).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Volver" }));
  expect(screen.queryByTitle("Contenido del correo")).not.toBeInTheDocument();
  expect(scroller.scrollTop).toBe(240);
  await waitFor(() => expect(row).toHaveFocus());
});

test("cambiar rápido de correo nunca muestra el anterior", async () => {
  const backend = createMockBackend();
  const pending = hold(backend, "openMessage");
  const { user } = await setup(SHOP, backend);
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.click(within(rows()[0]!).getByRole("button"));
  await user.click(screen.getByRole("button", { name: "Volver" }));
  await user.click(within(rows()[1]!).getByRole("button"));
  await pending[1]!();
  const frame = await screen.findByTitle("Contenido del correo");
  await waitFor(() => expect(frame.getAttribute("srcdoc")).toContain("Solo hoy: 2x1"));
  await pending[0]!();
  expect(frame.getAttribute("srcdoc")).not.toContain("Rebajas de invierno");
});

test("darse de baja solo si alguno lo permite, y luego papelera de los mismos", async () => {
  const { backend, session, group, user } = await setup(PEOPLE);
  await screen.findByRole("button", { name: "A la papelera" });
  expect(screen.queryByRole("button", { name: "Darse de baja" })).not.toBeInTheDocument();
  session.selected = [group(NEWS), group(PEOPLE)];
  await user.click(await screen.findByRole("button", { name: "Darse de baja" }));
  expect(screen.getByTestId("baja")).toHaveTextContent(NEWS);
  await user.click(screen.getByRole("button", { name: "Mandar lo antiguo" }));
  expect(screen.queryByTestId("baja")).not.toBeInTheDocument();
  await screen.findByText(/Total: 29 correos/);
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.target).toMatchObject({ type: "senders", keys: [NEWS] });
});

test("con un correo abierto la papelera solo manda ese y conserva lo marcado", async () => {
  const { backend, session, group, user } = await setup(NEWS);
  session.selected = [group(PEOPLE)];
  await waitFor(() => expect(rows()).toHaveLength(30));
  await user.click(within(rows()[3]!).getByRole("button"));
  await user.click(screen.getByRole("button", { name: "Mandar este a la papelera" }));
  const dialog = await screen.findByRole("dialog");
  await within(dialog).findByText(/Total: 1 correo/);
  await user.click(within(dialog).getByRole("button", { name: "Mandar 1 a la papelera" }));
  await waitFor(() => expect(rows()).toHaveLength(29));
  expect(screen.queryByTitle("Contenido del correo")).not.toBeInTheDocument();
  expect(session.selected.map((g) => g.key)).toEqual([PEOPLE]);
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.target).toMatchObject({ type: "messages" });
});

test("«Hoy» muestra los correos de todos y limita la papelera a hoy", async () => {
  const midnight = new Date().setHours(0, 0, 0, 0) / 1000;
  const [sample] = sampleMessages();
  const mail = (id: number, address: string, date: number) =>
    ({ ...sample!, id, address, name: null, date, inInbox: true, flagged: false, transactional: false });
  const backend = createMockBackend({
    messages: [
      mail(1, SHOP, midnight + 1), mail(2, NEWS, midnight), mail(3, SHOP, midnight - 1), mail(4, PEOPLE, midnight - 9),
    ],
  });
  const { session, user } = await setup(null, backend);
  session.show("today");
  const list = await screen.findByRole("list", { name: "Correos: Hoy" });
  await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(2));
  expect(screen.getByRole("heading")).toHaveTextContent("Hoy");
  expect(within(list).getByText(SHOP)).toBeInTheDocument();
  expect(lists(backend).at(-1)).toMatchObject({ key: null, since: midnight, inboxOnly: true });
  // Sin nada elegido, la papelera no actúa.
  expect(screen.getByRole("button", { name: "A la papelera" })).toBeDisabled();

  session.focused = (await groups(backend, session.scope)).find((g) => g.key === SHOP)!;
  await user.click(await screen.findByRole("button", { name: "A la papelera" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText(/Solo los correos recibidos desde el .* a las 00:00/)).toBeInTheDocument();
  expect(within(dialog).queryByRole("radio", { name: /Anteriores/ })).not.toBeInTheDocument();
  await within(dialog).findByText(/Total: 1 correo/);
  await user.click(within(dialog).getByRole("button", { name: /^Mandar 1/ }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  await user.click(screen.getByRole("button", { name: "Ver todo: Hoy" }));
  await waitFor(() => expect(within(screen.getByRole("list", { name: "Correos: Hoy" })).getAllByRole("listitem")).toHaveLength(1));
});

test("una dirección dentro de un dominio se pide y se borra por dirección", async () => {
  const { backend, session, user } = await setup(null);
  session.groupBy = "domain";
  const domain = (await groups(backend, { groupBy: "domain" })).find((g) => g.key === "tienda.example")!;
  const child = domain.subgroups.find((g) => g.key === NEWS)!;
  session.focused = { ...child, parent: domain.key };
  await waitFor(() => expect(rows()).toHaveLength(30));
  expect(screen.getByRole("heading")).toHaveTextContent(NEWS);
  expect(lists(backend).at(-1)).toMatchObject({ groupBy: "address", key: NEWS });
  await user.click(screen.getByRole("button", { name: "A la papelera" }));
  await screen.findByText(/Total: 29 correos/);
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.target).toMatchObject({ groupBy: "address", keys: [NEWS] });
});

const finder = () => screen.getByRole("searchbox", { name: "Buscar en estos correos" });

test("busca dentro del grupo y manda solo lo encontrado", async () => {
  const { backend, session, group, user } = await setup();
  session.selected = [group(NEWS)];
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.click(boxes()[0]!);
  await user.type(finder(), "PEDIDO");
  // Mientras no se vea el resultado, no se puede mandar el grupo entero.
  await user.click(boxes()[0]!);
  expect(screen.getByRole("button", { name: /papelera/ })).toBeDisabled();
  await screen.findByText("40 encontrados");
  expect(rows()).toHaveLength(40);
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(0);
  expect(lists(backend).at(-1)).toMatchObject({ key: SHOP, search: { text: "PEDIDO", exclude: false }, offset: 0 });
  expect(screen.getByRole("heading")).toHaveTextContent("Tienda Ejemplo");

  await user.click(screen.getByRole("button", { name: "Mandar lo encontrado a la papelera" }));
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent("Solo los que contienen «PEDIDO»");
  await waitFor(() => expect(backend.calls.some((c) => c.method === "previewTrash")).toBe(true));
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection).toMatchObject({ search: { text: "PEDIDO", exclude: false }, target: { type: "senders", keys: [SHOP] } });
  await user.click(within(dialog).getByRole("button", { name: "Cancelar" }));

  await user.clear(finder());
  await user.type(finder(), "nada de esto");
  await screen.findByText("Ningún correo coincide con la búsqueda.");
  expect(screen.getByRole("button", { name: /papelera/ })).toBeDisabled();
});

test("al cambiar de remitente se quita el filtro", async () => {
  const { backend, session, group, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.type(finder(), "pedido");
  await screen.findByText("40 encontrados");
  session.focused = group(NEWS);
  await waitFor(() => expect(rows()).toHaveLength(30));
  expect(finder()).toHaveValue("");
  expect(lists(backend).at(-1)).toMatchObject({ key: NEWS, search: null });
});

test("marca todo el grupo, también lo no cargado, menos los destacados", async () => {
  const { backend, session, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  const mine = sampleMessages().filter((m) => m.address === SHOP);
  const plain = mine.filter((m) => !m.flagged).map((m) => m.id);
  expect(plain.length).toBeLessThan(mine.length);

  await user.click(screen.getByRole("button", { name: "Marcar todos" }));
  const send = await screen.findByRole("button", { name: `Mandar ${plain.length} a la papelera` });
  expect(rows()).toHaveLength(100);
  expect(screen.getByRole("note")).toHaveTextContent(`${mine.length - plain.length} destacado`);

  // Al refrescarse la lista, lo marcado sin cargar sigue marcado.
  const before = lists(backend).length;
  session.revision++;
  await waitFor(() => expect(lists(backend).length).toBeGreaterThan(before + 1));
  await user.click(send);
  await screen.findByRole("dialog");
  const { target } = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(target.type === "messages" && [...target.ids].sort()).toEqual([...plain].sort());
});

test("con filtro marca solo lo encontrado, y se puede desmarcar", async () => {
  const { user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.type(screen.getByRole("searchbox"), "invierno");
  const found = sampleMessages().filter((m) => m.address === SHOP && /invierno/i.test(m.subject) && !m.flagged);
  await user.click(await screen.findByRole("button", { name: "Marcar todo lo encontrado" }));
  await screen.findByRole("button", { name: `Mandar ${found.length} a la papelera` });
  await user.click(screen.getByRole("button", { name: "Desmarcar" }));
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(0);
  expect(screen.queryByRole("note")).not.toBeInTheDocument();
});

test("en «Hoy», sin grupo elegido, lo encontrado se puede marcar y mandar", async () => {
  const { session, user } = await setup(null);
  session.show("today");
  const list = await screen.findByRole("list", { name: "Correos: Hoy" });
  await waitFor(() => expect(within(list).getAllByRole("listitem").length).toBeGreaterThan(0));
  const word = within(list).getAllByRole("listitem")[0]!.querySelector(".subject")!.textContent!;
  await user.type(screen.getByRole("searchbox"), word);
  await user.click(await screen.findByRole("button", { name: "Marcar todo lo encontrado" }));
  expect(await screen.findByRole("button", { name: /^Mandar \d+ a la papelera$/ })).toBeEnabled();
});

test("«No contiene» marca y manda justo los que no llevan lo escrito", async () => {
  const { backend, session, group, user } = await setup();
  const mode = () => screen.getByRole("combobox", { name: "Cómo buscar" });
  await waitFor(() => expect(rows()).toHaveLength(100));
  // Sin nada escrito no filtra.
  await user.selectOptions(mode(), "No contiene");
  expect(rows()).toHaveLength(100);
  await user.selectOptions(mode(), "Contiene");
  await user.type(finder(), "pedido");
  await screen.findByText("40 encontrados");
  await user.click(screen.getByRole("button", { name: "Marcar todo lo encontrado" }));

  // Al dar la vuelta al filtro, lo marcado antes ya no vale.
  await user.selectOptions(mode(), "No contiene");
  await screen.findByText("80 encontrados");
  expect(rows().some((row) => /pedido/i.test(row.textContent!))).toBe(false);
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(0);

  const others = sampleMessages().filter((m) => m.address === SHOP && !/pedido/i.test(m.subject) && !m.flagged);
  await user.click(screen.getByRole("button", { name: "Marcar todo lo encontrado" }));
  await screen.findByRole("button", { name: `Mandar ${others.length} a la papelera` });
  await user.click(screen.getByRole("button", { name: "Desmarcar" }));

  await user.click(screen.getByRole("button", { name: "Mandar lo encontrado a la papelera" }));
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent("Solo los que no llevan «pedido»");
  await within(dialog).findByText(new RegExp(`Total: ${others.length} correos`));
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection.search).toEqual({ text: "pedido", exclude: true });
  await user.click(within(dialog).getByRole("button", { name: "Cancelar" }));

  // Otro remitente empieza sin filtro y en «Contiene».
  session.focused = group(NEWS);
  await waitFor(() => expect(rows()).toHaveLength(30));
  expect(mode()).toHaveDisplayValue("Contiene");
});

const labelRequests = (backend: ReturnType<typeof createMockBackend>) =>
  backend.calls.filter((c) => c.method === "addLabel").map((c) => c.args as [MessageSelection, string]);

test("etiqueta lo marcado con una etiqueta que ya existe y conserva las marcas", async () => {
  const { backend, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.click(boxes()[0]!);
  await user.click(boxes()[1]!);
  await user.click(screen.getByRole("button", { name: "Etiquetar" }));
  const dialog = await screen.findByRole("dialog", { name: "Etiquetar 2 correos" });
  const names = within(await within(dialog).findByRole("list", { name: "Tus etiquetas" }));
  expect(names.getAllByRole("button")).toHaveLength(3);
  await user.type(within(dialog).getByRole("textbox"), "comp");
  expect(names.getAllByRole("button")).toHaveLength(1);
  await user.click(names.getByRole("button", { name: "Compras" }));
  await user.click(within(dialog).getByRole("button", { name: "Etiquetar" }));

  await screen.findByText("«Compras» añadida a 2 correos.");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  const [selection, label] = labelRequests(backend)[0]!;
  expect(label).toBe("Compras");
  expect(selection).toMatchObject({ search: null, target: { type: "messages" } });
  expect(selection.target.type === "messages" && selection.target.ids).toHaveLength(2);
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(2);
  expect(backend.calls.some((c) => c.method === "previewTrash")).toBe(false);
  await user.click(screen.getByRole("button", { name: "Ocultar aviso" }));
  expect(screen.queryByText(/añadida a/)).not.toBeInTheDocument();
});

test("etiqueta con una nueva lo que no lleva el texto; si falla, se puede repetir", async () => {
  const { backend, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.selectOptions(screen.getByRole("combobox", { name: "Cómo buscar" }), "No contiene");
  await user.type(finder(), "pedido");
  await screen.findByText("80 encontrados");
  backend.failNext("addLabel", "network");
  for (const result of [/No hay conexión.*puedes repetirlo/, "«Avisos/Zelle» añadida a 80 correos."]) {
    await user.click(screen.getByRole("button", { name: "Etiquetar" }));
    const dialog = await screen.findByRole("dialog", { name: "Etiquetar 80 correos" });
    await within(dialog).findByRole("list");
    expect(within(dialog).getByRole("button", { name: "Etiquetar" })).toBeDisabled();
    await user.type(within(dialog).getByRole("textbox"), " Avisos/Zelle ");
    await user.click(within(dialog).getByRole("button", { name: "Crear y etiquetar" }));
    await screen.findByText(result);
  }
  expect(labelRequests(backend)[1]).toMatchObject([
    { search: { text: "pedido", exclude: true }, target: { type: "senders", keys: [SHOP] } }, "Avisos/Zelle",
  ]);
});

test("marca como abiertos y como no abiertos lo elegido, y conserva las marcas", async () => {
  const { backend, user } = await setup(NEWS);
  await waitFor(() => expect(rows()).toHaveLength(30));
  const unopened = () => screen.queryAllByRole("img", { name: "Sin abrir" }).length;
  const before = unopened();
  expect(before).toBeGreaterThan(0);
  expect(before).toBeLessThan(30);
  await user.click(screen.getByRole("button", { name: "Marcar como abiertos" }));
  await screen.findByText("30 correos marcados como abiertos.");
  await waitFor(() => expect(unopened()).toBe(0));

  await user.click(boxes()[0]!);
  await user.click(boxes()[2]!);
  backend.failNext("setSeen", "network");
  await user.click(screen.getByRole("button", { name: "Marcar como no abiertos" }));
  await screen.findByText(/No hay conexión.*puedes repetirlo/);
  expect(unopened()).toBe(0);
  await user.click(screen.getByRole("button", { name: "Marcar como no abiertos" }));
  await screen.findByText("2 correos marcados como no abiertos.");
  await waitFor(() => expect(unopened()).toBe(2));
  expect(boxes().filter((b) => (b as HTMLInputElement).checked)).toHaveLength(2);
  expect((await groups(backend)).find((group) => group.key === NEWS)?.unread).toBe(2);
});

test("marcar como no abierto el correo que se lee vuelve a la lista", async () => {
  const { user } = await setup(NEWS);
  await waitFor(() => expect(rows()).toHaveLength(30));
  await user.click(within(rows()[0]!).getByRole("button"));
  await screen.findByRole("button", { name: /Volver/ });
  expect(screen.queryByRole("button", { name: "Marcar como abiertos" })).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Marcar como no abiertos" }));
  await screen.findByText("1 correo marcado como no abierto.");
  expect(screen.queryByRole("button", { name: /Volver/ })).not.toBeInTheDocument();
  await waitFor(() => expect(within(rows()[0]!).getByRole("img", { name: "Sin abrir" })).toBeInTheDocument());
});

test("sin poder cargar las etiquetas se puede escribir el nombre", async () => {
  const { backend, user } = await setup();
  await waitFor(() => expect(rows()).toHaveLength(100));
  backend.failNext("listLabels", "network");
  await user.click(screen.getByRole("button", { name: "Etiquetar" }));
  const dialog = await screen.findByRole("dialog", { name: "Etiquetar 120 correos" });
  await within(dialog).findByText(/No se pudieron cargar tus etiquetas/);
  await user.type(within(dialog).getByRole("textbox"), "Zelle{Enter}");
  await screen.findByText("«Zelle» añadida a 120 correos.");
});

test("una categoría lista los correos de todos, y sus acciones no salen de ella", async () => {
  const { backend, session, group, user } = await setup(null);
  session.category = "promotions";
  const list = await screen.findByRole("list", { name: "Correos: Promociones" });
  await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(100));
  expect(screen.getByRole("heading")).toHaveTextContent("Promociones");
  expect(screen.getByText("150 correos")).toBeInTheDocument();
  expect(lists(backend).at(-1)).toMatchObject({ key: null, category: "promotions", inboxOnly: false, since: null });

  // También en «Hoy», y al elegir un remitente dentro de ella.
  session.show("today");
  await screen.findByRole("heading", { name: "Hoy · Promociones" });
  await waitFor(() => expect(lists(backend).at(-1)).toMatchObject({ category: "promotions", inboxOnly: true }));
  expect(lists(backend).at(-1)!.since).not.toBeNull();
  session.show(null);
  session.focused = group(SHOP);
  await screen.findByRole("button", { name: "Ver todo: Promociones" });
  await waitFor(() => expect(rows()).toHaveLength(100));
  await user.click(screen.getByRole("button", { name: "A la papelera" }));
  expect(await screen.findByRole("dialog")).toHaveTextContent("Solo los correos de Promociones.");
  await waitFor(() => expect(backend.calls.some((c) => c.method === "previewTrash")).toBe(true));
  const selection = backend.calls.find((c) => c.method === "previewTrash")!.args[0] as TrashSelection;
  expect(selection).toMatchObject({ category: "promotions", target: { type: "senders", keys: [SHOP] } });
});

test("un periodo muestra solo lo suyo y, al avanzar, conserva lo marcado que sigue dentro", async () => {
  const [sample] = sampleMessages();
  const now = Math.floor(Date.now() / 1000);
  const mail = (id: number, hours: number) =>
    ({ ...sample!, id, subject: `Correo ${id}`, date: now - hours * 3600, inInbox: true, flagged: false });
  const backend = createMockBackend({ messages: [mail(1, 1), mail(2, 23.5), mail(3, 30), mail(4, 100), mail(5, 200)] });
  const { session, user } = await setup(null, backend);
  const shown = (name: string) => within(screen.getByRole("list", { name })).getAllByRole("listitem").length;
  session.show("week");
  await waitFor(() => expect(shown("Correos: Últimos 7 días")).toBe(4));
  session.show("threeDays");
  await waitFor(() => expect(shown("Correos: Últimos 3 días")).toBe(3));
  session.show("day");
  await waitFor(() => expect(shown("Correos: Últimas 24 horas")).toBe(2));
  await user.click(screen.getByRole("button", { name: "Marcar todos" }));
  await screen.findByRole("button", { name: "Mandar 2 a la papelera" });

  const later = vi.spyOn(Date, "now").mockReturnValue((now + 3600) * 1000);
  session.updatePeriod();
  await waitFor(() => expect(shown("Correos: Últimas 24 horas")).toBe(1));
  await screen.findByRole("button", { name: "Mandar 1 a la papelera" });
  later.mockRestore();
});

test("distingue los correos sin abrir, y al abrir uno deja de estarlo", async () => {
  const { session, user } = await setup(NEWS);
  await waitFor(() => expect(rows()).toHaveLength(30));
  const unopened = () => rows().filter((row) => within(row).queryByRole("img", { name: "Sin abrir" }));
  expect(unopened()).toHaveLength(10);
  expect(rows()[0]).not.toHaveClass("read");
  expect(rows()[1]).toHaveClass("read");
  await user.click(within(rows()[0]!).getByRole("button"));
  await user.click(await screen.findByRole("button", { name: /Volver/ }));
  session.revision++;
  await waitFor(() => expect(unopened()).toHaveLength(9));
  expect(rows()[0]).toHaveClass("read");
});
