import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeAll, expect, test, vi } from "vitest";
import type { MessageQuery, TrashSelection } from "../lib/api";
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
    accountIds: null, inboxOnly: false, since: null, target: { type: "messages", ids: [list.messages[1]!.id] },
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
  session.showToday(true);
  const list = await screen.findByRole("list", { name: "Correos de hoy" });
  await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(2));
  expect(screen.getByRole("heading")).toHaveTextContent("Hoy");
  expect(within(list).getByText(SHOP)).toBeInTheDocument();
  expect(lists(backend).at(-1)).toMatchObject({ key: null, since: midnight, inboxOnly: true });
  // Sin nada elegido, la papelera no actúa.
  expect(screen.getByRole("button", { name: "A la papelera" })).toBeDisabled();

  session.focused = (await groups(backend, session.scope)).find((g) => g.key === SHOP)!;
  await user.click(await screen.findByRole("button", { name: "A la papelera" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText(/Solo los correos de hoy/)).toBeInTheDocument();
  expect(within(dialog).queryByRole("radio", { name: /Anteriores/ })).not.toBeInTheDocument();
  await within(dialog).findByText(/Total: 1 correo/);
  await user.click(within(dialog).getByRole("button", { name: /^Mandar 1/ }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  await user.click(screen.getByRole("button", { name: "Ver todo lo de hoy" }));
  await waitFor(() => expect(within(screen.getByRole("list", { name: "Correos de hoy" })).getAllByRole("listitem")).toHaveLength(1));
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
