import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import type { MessageRow, SenderQuery } from "../lib/api";
import { createMockBackend, type MockBackend } from "../lib/mockBackend";
import { Session } from "../lib/session.svelte";
import TestHost from "./TestHost.svelte";

afterEach(() => vi.useRealTimers());

const DATE = Date.UTC(2026, 0, 15, 12) / 1000;

function message(id: number, address: string, extra: Partial<MessageRow> = {}): MessageRow {
  return {
    id, accountId: 1, address, name: null, subject: "Hola", date: DATE, size: 1000,
    seen: true, flagged: false, inInbox: true, transactional: false, ...extra,
  };
}

/** `count` remitentes de un correo, ordenables por nombre. */
const many = (count: number) =>
  Array.from({ length: count }, (_, i) => message(i + 1, `r${String(i).padStart(5, "0")}@x.test`));

async function setup(backend: MockBackend = createMockBackend()) {
  const session = new Session(backend);
  await session.start();
  const view = render(TestHost, { session });
  return { backend, session, view, user: userEvent.setup() };
}

const queries = (backend: MockBackend) =>
  backend.calls.filter((c) => c.method === "listSenders").map((c) => c.args[0] as SenderQuery);
const row = (address: string) => screen.getByText(address, { selector: ".address" }).closest("li")!;
const box = (address: string) => within(row(address)).getByRole("checkbox");
const open = (address: string) => within(row(address)).getByRole("button", { name: /^Ver correos/ });
const addresses = () => [...document.querySelectorAll("li .address")].map((e) => e.textContent);
const keys = (session: Session) => session.selected.map((g) => g.key);
const found = (address: string) => screen.findByText(address, { selector: ".address" });
const list = () => screen.getByRole("list", { name: "Remitentes" }).parentElement!;

function scrollTo(top: number) {
  list().scrollTop = top;
  return fireEvent.scroll(list());
}

test("muestra los datos de cada remitente y nada marcado", async () => {
  const backend = createMockBackend({
    messages: [
      message(1, "a@banco.test", { name: "Mi Banco", transactional: true, seen: false, size: 2_000_000 }),
      message(2, "a@banco.test", { name: "Mi Banco" }),
      message(3, "n@tienda.example"),
      message(4, ""),
    ],
  });
  await backend.setSenderProtected(["a@banco.test"], true);
  const preview = await backend.previewUnsubscribe(null, "address", ["n@tienda.example"]);
  await backend.confirmUnsubscribe(preview.previewId);
  const { session } = await setup(backend);
  await found("a@banco.test");
  const bank = within(row("a@banco.test"));
  expect(bank.getByText("Mi Banco")).toBeInTheDocument();
  expect(bank.getByText("2")).toBeInTheDocument();
  expect(bank.getByText("1 sin leer")).toBeInTheDocument();
  expect(bank.getByText("2 MB")).toBeInTheDocument();
  expect(bank.getByText(/15 ene/)).toBeInTheDocument();
  expect(bank.getByRole("img", { name: /recibos/ })).toBeInTheDocument();
  expect(bank.getByRole("button", { name: /^Dejar de proteger/ })).toBeInTheDocument();
  const shop = within(row("n@tienda.example"));
  expect(shop.getByText("baja")).toBeInTheDocument();
  expect(shop.getByText(/^baja solicitada \d/)).toBeInTheDocument();
  expect(screen.getByText("Remitente desconocido")).toBeInTheDocument();
  for (const check of screen.getAllByRole("checkbox", { name: /^Marcar / })) expect(check).not.toBeChecked();
  expect(session.selected).toEqual([]);
  expect(session.focused).toBeNull();
});

test("la búsqueda espera 200 ms", async () => {
  const { backend } = await setup();
  await found("news@tienda.example");
  const before = queries(backend).length;
  vi.useFakeTimers();
  const input = screen.getByRole("searchbox", { name: "Buscar remitente" });
  await fireEvent.input(input, { target: { value: "ban" } });
  await vi.advanceTimersByTimeAsync(150);
  await fireEvent.input(input, { target: { value: "banco" } });
  await vi.advanceTimersByTimeAsync(199);
  expect(queries(backend)).toHaveLength(before);
  await vi.advanceTimersByTimeAsync(1);
  expect(queries(backend)).toHaveLength(before + 1);
  expect(queries(backend).at(-1)?.search).toBe("banco");
  vi.useRealTimers();
  await waitFor(() => expect(addresses()).toEqual(["alertas@banco.example"]));
});

test("agrupación, orden, dirección y solo recibidos van en la consulta", async () => {
  const { backend, session, user } = await setup();
  await found("news@tienda.example");
  expect(queries(backend).at(-1)).toMatchObject({
    groupBy: "address", sort: "count", descending: true, inboxOnly: false, search: null,
    offset: 0, limit: 100, accountIds: null,
  });
  await user.selectOptions(screen.getByRole("combobox", { name: "Orden" }), "name");
  await user.click(screen.getByRole("button", { name: /^Descendente/ }));
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ sort: "name", descending: false }));
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await user.click(screen.getByRole("checkbox", { name: "Solo recibidos" }));
  expect(session.groupBy).toBe("domain");
  expect(session.inboxOnly).toBe(true);
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ groupBy: "domain", inboxOnly: true }));
  await found("2 direcciones");
});

test("la fila enfoca, la casilla marca, y se marcan o quitan todos", async () => {
  const { session, user } = await setup();
  await found("news@tienda.example");
  await user.click(open("news@tienda.example"));
  expect(session.focused?.key).toBe("news@tienda.example");
  expect(open("news@tienda.example")).toHaveAttribute("aria-current", "true");
  expect(session.selected).toEqual([]);
  await user.click(box("avisos@red.example"));
  expect(keys(session)).toEqual(["avisos@red.example"]);
  expect(session.focused?.key).toBe("news@tienda.example");
  await user.click(screen.getByRole("button", { name: "Marcar todos los cargados" }));
  expect(session.selected).toHaveLength(6);
  await user.click(screen.getByRole("button", { name: "Quitar marcas" }));
  expect(session.selected).toEqual([]);
  expect(box("avisos@red.example")).not.toBeChecked();
});

test("protege y deja de proteger todas las direcciones del grupo", async () => {
  const { backend, session, user } = await setup();
  session.groupBy = "domain";
  await found("2 direcciones");
  const button = () => within(row("2 direcciones")).getByRole("button", { name: /proteger/i });
  await user.click(button());
  await waitFor(() => expect(button()).toHaveAccessibleName(/^Dejar de proteger/));
  const call = backend.calls.filter((c) => c.method === "setSenderProtected").at(-1)!;
  expect([...(call.args[0] as string[])].sort()).toEqual(["news@tienda.example", "ofertas@tienda.example"]);
  expect(call.args[1]).toBe(true);
  await user.click(button());
  await waitFor(() => expect(button()).toHaveAccessibleName(/^Proteger/));
});

test("pide páginas de 100 al acercarse al final y solo dibuja las visibles", async () => {
  const { backend } = await setup(createMockBackend({ messages: many(3000) }));
  await found("r00000@x.test");
  expect(queries(backend)).toHaveLength(1);
  expect(addresses().length).toBeLessThan(40);
  await scrollTo(90 * 48);
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ offset: 100, limit: 100 }));
  await found("r00100@x.test");
  expect(addresses().length).toBeLessThan(40);
  expect(screen.queryByText("r00000@x.test")).not.toBeInTheDocument();
});

test("mantiene selección y posición al refrescar", async () => {
  const messages = many(300);
  const backend = createMockBackend({ messages });
  const { session, user } = await setup(backend);
  await found("r00000@x.test");
  await scrollTo(90 * 48);
  await found("r00100@x.test");
  await user.click(box("r00095@x.test"));
  await user.click(open("r00096@x.test"));
  await user.click(box("r00097@x.test"));
  // Llega otro correo de r00095 y desaparece r00097.
  messages.push(message(1000, "r00095@x.test"));
  messages.splice(messages.findIndex((m) => m.address === "r00097@x.test"), 1);
  await backend.removeAccount(99); // emite sendersChanged
  await waitFor(() => expect(keys(session)).toEqual(["r00095@x.test"]));
  expect(session.selected[0]?.count).toBe(2);
  expect(session.focused?.key).toBe("r00096@x.test");
  expect(queries(backend).slice(-2).map((q) => q.offset).sort()).toEqual([0, 100]);
  expect(list().scrollTop).toBe(90 * 48);
});

test("al refrescar conserva lo marcado fuera de la búsqueda y quita lo que ya no existe", async () => {
  const messages = many(3);
  const backend = createMockBackend({ messages });
  const { session, user } = await setup(backend);
  await found("r00000@x.test");
  await user.click(box("r00000@x.test"));
  await user.click(box("r00001@x.test"));
  await user.type(screen.getByRole("searchbox"), "r00002");
  await waitFor(() => expect(addresses()).toEqual(["r00002@x.test"]));
  messages.splice(1, 1);
  await backend.removeAccount(99);
  await waitFor(() => expect(keys(session)).toEqual(["r00000@x.test"]));
});

test("cambiar cuenta, agrupación o solo recibidos limpia la selección", async () => {
  const { session, user } = await setup();
  const mark = async () => {
    await found("avisos@red.example");
    await user.click(box("avisos@red.example"));
    await user.click(open("avisos@red.example"));
    expect(session.selected).toHaveLength(1);
  };
  const cleared = () =>
    waitFor(() => {
      expect(session.selected).toEqual([]);
      expect(session.focused).toBeNull();
    });
  await mark();
  session.accountId = 1;
  await cleared();
  await mark();
  await user.click(screen.getByRole("checkbox", { name: "Solo recibidos" }));
  await cleared();
  await mark();
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await cleared();
});

test("una respuesta atrasada no pisa a la última", async () => {
  const backend = createMockBackend();
  const real = backend.listSenders;
  const gates: (() => void)[] = [];
  backend.listSenders = (query) =>
    new Promise((resolve) => gates.push(() => resolve(real(query))));
  const { user } = await setup(backend);
  await waitFor(() => expect(gates).toHaveLength(1));
  await user.type(screen.getByRole("searchbox"), "banco");
  await waitFor(() => expect(gates).toHaveLength(2));
  gates[1]!();
  await found("alertas@banco.example");
  gates[0]!();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(addresses()).toEqual(["alertas@banco.example"]);
});

test("avisos seguidos no encadenan peticiones ni impiden pintar", async () => {
  const backend = createMockBackend();
  const real = backend.listSenders;
  const gates: (() => void)[] = [];
  backend.listSenders = (query) =>
    new Promise((resolve) => gates.push(() => resolve(real(query))));
  const { session } = await setup(backend);
  await waitFor(() => expect(gates).toHaveLength(1));
  session.revision++;
  await Promise.resolve();
  session.revision++;
  await new Promise((resolve) => setTimeout(resolve, 10));
  expect(gates).toHaveLength(1);
  gates[0]!();
  await found("news@tienda.example");
  await waitFor(() => expect(gates).toHaveLength(2));
});

test("estados: cargando, vacío y sin resultados", async () => {
  const { user } = await setup(createMockBackend({ messages: [] }));
  expect(screen.getByRole("status")).toHaveTextContent("Cargando");
  await screen.findByText("Todavía no hay remitentes.");
  await user.type(screen.getByRole("searchbox"), "zzz");
  await screen.findByText("Ningún remitente coincide con la búsqueda.");
});

test("el error se puede reintentar", async () => {
  const backend = createMockBackend();
  backend.failNext("listSenders", "network");
  const { user } = await setup(backend);
  expect(await screen.findByRole("alert")).toHaveTextContent("No hay conexión");
  await user.click(screen.getByRole("button", { name: "Reintentar" }));
  await found("news@tienda.example");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("se usa con el teclado", async () => {
  const { session, user } = await setup(createMockBackend({ messages: many(200) }));
  await user.selectOptions(screen.getByRole("combobox", { name: "Orden" }), "name");
  await user.click(screen.getByRole("button", { name: /^Descendente/ }));
  await waitFor(() => expect(addresses()[0]).toBe("r00000@x.test"));
  box("r00000@x.test").focus();
  await user.keyboard(" ");
  expect(keys(session)).toEqual(["r00000@x.test"]);
  await user.tab();
  expect(open("r00000@x.test")).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(session.focused?.key).toBe("r00000@x.test");
  await user.keyboard("{ArrowDown}");
  expect(open("r00001@x.test")).toHaveFocus();
  await user.keyboard("{End}");
  await waitFor(() => expect(open("r00099@x.test")).toHaveFocus());
  await user.keyboard("{Home}");
  await waitFor(() => expect(open("r00000@x.test")).toHaveFocus());
});

test("al final de la lista, pide lo que aparece al refrescar", async () => {
  const messages = many(100);
  const backend = createMockBackend({ messages });
  await setup(backend);
  await found("r00000@x.test");
  await scrollTo(90 * 48);
  await found("r00099@x.test");
  messages.push(...many(150).slice(100).map((m) => ({ ...m, id: m.id + 1000 })));
  await backend.removeAccount(99);
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ offset: 100 }));
});

const shop = () => [
  message(1, "alertas@tienda.test", { name: "Tienda" }),
  message(2, "alertas@tienda.test", { name: "Tienda" }),
  message(3, "info@tienda.test", { name: "Tienda" }),
  message(4, "pedidos@tienda.test", { name: "Tienda" }),
  message(5, "hola@banco.test"),
  message(6, "luis@gmail.com"),
];
const expander = () => screen.getByRole("button", { name: "Direcciones de tienda.test" });
const mark = (name: RegExp) => screen.getByRole("checkbox", { name });

test("un dominio despliega sus direcciones", async () => {
  const { session, user } = await setup(createMockBackend({ messages: shop() }));
  await found("info@tienda.test");
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await found("3 direcciones");
  // Con una sola dirección no hay nada que desplegar.
  expect(screen.getAllByRole("button", { name: /^Direcciones de/ })).toHaveLength(1);
  expect(screen.queryByText("info@tienda.test")).not.toBeInTheDocument();
  await user.click(expander());
  expect(expander()).toHaveAttribute("aria-expanded", "true");
  const names = [...document.querySelectorAll("li .name")].map((e) => e.textContent);
  expect(names).toEqual([
    "tienda.test", "alertas@tienda.test", "info@tienda.test", "pedidos@tienda.test", "banco.test", "luis@gmail.com",
  ]);
  await user.click(screen.getByRole("button", { name: /^Ver correos de info@tienda.test/ }));
  expect(session.focused).toMatchObject({ key: "info@tienda.test", parent: "tienda.test", count: 1 });
  expect(session.sendersOf([session.focused!])).toEqual({ groupBy: "address", keys: ["info@tienda.test"] });
  await user.keyboard("{ArrowLeft}");
  const domain = screen.getByRole("button", { name: /^Ver correos de tienda.test/ });
  await waitFor(() => expect(domain).toHaveFocus());
  await user.keyboard("{ArrowLeft}");
  expect(screen.queryByText("info@tienda.test")).not.toBeInTheDocument();
  await user.keyboard("{ArrowRight}");
  expect(await screen.findByText("info@tienda.test")).toBeInTheDocument();
});

test("dominio y direcciones se marcan sin contarse dos veces", async () => {
  const { session, user } = await setup(createMockBackend({ messages: shop() }));
  await found("info@tienda.test");
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await found("3 direcciones");
  await user.click(expander());
  const domain = () => mark(/^Marcar tienda.test/) as HTMLInputElement;
  await user.click(mark(/^Marcar info@/));
  expect(keys(session)).toEqual(["info@tienda.test"]);
  expect(domain().indeterminate).toBe(true);
  // Marcar el dominio sustituye a sus direcciones.
  await user.click(domain());
  expect(keys(session)).toEqual(["tienda.test"]);
  expect(domain()).toBeChecked();
  expect(domain().indeterminate).toBe(false);
  expect(mark(/^Marcar alertas@/)).toBeChecked();
  // Quitar una dirección deja las demás.
  await user.click(mark(/^Marcar pedidos@/));
  expect(keys(session)).toEqual(["alertas@tienda.test", "info@tienda.test"]);
  await user.click(mark(/^Marcar pedidos@/));
  expect(keys(session)).toEqual(["tienda.test"]);
  // Al mezclar niveles, todo va por dirección.
  await user.click(mark(/^Marcar info@/));
  await user.click(mark(/^Marcar banco.test/));
  expect(session.sendersOf(session.selected)).toEqual({
    groupBy: "address", keys: ["alertas@tienda.test", "pedidos@tienda.test", "hola@banco.test"],
  });
  await user.click(screen.getByRole("button", { name: "Marcar todos los cargados" }));
  expect(keys(session).sort()).toEqual(["banco.test", "luis@gmail.com", "tienda.test"]);
  expect(session.sendersOf(session.selected).groupBy).toBe("domain");
});

test("al refrescar conserva la dirección marcada aunque el dominio se quede solo con ella", async () => {
  const messages = shop();
  const { session, user } = await setup(createMockBackend({ messages }));
  await found("info@tienda.test");
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await found("3 direcciones");
  await user.click(expander());
  await user.click(mark(/^Marcar info@/));
  messages.splice(3, 1);
  session.revision++;
  await found("2 direcciones");
  expect(session.selected).toMatchObject([{ key: "info@tienda.test", parent: "tienda.test" }]);
  messages.splice(0, 2);
  session.revision++;
  await waitFor(() => expect(keys(session)).toEqual(["tienda.test"]));
  expect(session.sendersOf(session.selected)).toEqual({ groupBy: "domain", keys: ["tienda.test"] });
});

test("«Hoy» pide solo lo recibido desde medianoche y limpia la selección", async () => {
  const now = Math.floor(Date.now() / 1000);
  const midnight = new Date().setHours(0, 0, 0, 0) / 1000;
  const { backend, session, user } = await setup(createMockBackend({
    messages: [
      message(1, "a@tienda.test", { date: now }),
      message(2, "b@tienda.test", { date: midnight }),
      message(3, "b@tienda.test", { date: midnight - 1 }),
      message(4, "c@tienda.test", { date: now, inInbox: false }),
    ],
  }));
  await found("c@tienda.test");
  await user.click(box("a@tienda.test"));
  session.show("today");
  expect(session.selected).toEqual([]);
  await waitFor(() => expect(addresses()).toEqual(["a@tienda.test", "b@tienda.test"]));
  expect(queries(backend).at(-1)).toMatchObject({ inboxOnly: true, since: midnight });
  expect(screen.queryByRole("checkbox", { name: "Solo recibidos" })).not.toBeInTheDocument();
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await found("2 direcciones");
  session.show(null);
  await found("3 direcciones");
  expect(queries(backend).at(-1)).toMatchObject({ inboxOnly: false, since: null });
});

test("lo fijado sube arriba, con cualquier orden", async () => {
  const { backend, user } = await setup(createMockBackend({ messages: shop() }));
  await found("luis@gmail.com");
  const pin = (address: string) => within(row(address)).getByRole("button", { name: /fijar/i });
  expect(addresses()[0]).toBe("alertas@tienda.test");
  await user.click(pin("luis@gmail.com"));
  await waitFor(() => expect(addresses()[0]).toBe("luis@gmail.com"));
  expect(backend.calls.filter((c) => c.method === "setSenderPinned").at(-1)!.args).toEqual(["luis@gmail.com", true]);
  await user.click(screen.getByRole("button", { name: /^Descendente/ }));
  await waitFor(() => expect(addresses().slice(0, 2)).toEqual(["luis@gmail.com", "hola@banco.test"]));
  expect(pin("luis@gmail.com")).toHaveAccessibleName(/^Dejar de fijar/);
  await user.click(pin("luis@gmail.com"));
  await waitFor(() => expect(addresses()[0]).toBe("hola@banco.test"));
});

test("la categoría filtra los grupos, también por dominio y en «Hoy», y quita lo marcado", async () => {
  const { backend, session, user } = await setup();
  await found("news@tienda.example");
  await user.click(screen.getByRole("checkbox", { name: /^Marcar .*alertas@banco.example/ }));
  expect(session.selected).toHaveLength(1);
  await user.click(screen.getByRole("radio", { name: /^Promociones/ }));
  await waitFor(() => expect(addresses()).toEqual(["ofertas@tienda.example", "news@tienda.example"]));
  expect(session.selected).toEqual([]);
  await user.click(screen.getByRole("radio", { name: "Dominio" }));
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ groupBy: "domain", category: "promotions" }));
  session.show("today");
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ category: "promotions", inboxOnly: true }));
  await user.click(screen.getByRole("radio", { name: /^Foros/ }));
  await screen.findByText(/No hay nada en esta categoría/);
  await user.click(screen.getByRole("radio", { name: /^Todas/ }));
  await waitFor(() => expect(queries(backend).at(-1)).toMatchObject({ category: null, inboxOnly: true }));
});

test("cada categoría dice cuántos correos se verían al elegirla", async () => {
  const { session, user } = await setup();
  const chip = (name: RegExp) => screen.getByRole("radio", { name });
  await waitFor(() => expect(chip(/^Todas/)).toHaveAccessibleName("Todas 270"));
  expect(chip(/^Promociones/)).toHaveAccessibleName("Promociones 150");
  expect(chip(/^Foros/)).toHaveAccessibleName("Foros 0");
  // Elegir una no cambia los números de las demás.
  await user.click(chip(/^Promociones/));
  expect(chip(/^Todas/)).toHaveAccessibleName("Todas 270");
  session.inboxOnly = true;
  await waitFor(() => expect(chip(/^Promociones/)).toHaveAccessibleName("Promociones 120"));
});

/** `count` correos de una dirección; los `opened` primeros, abiertos. */
const from = (address: string, count: number, opened = 0, first = 1) =>
  Array.from({ length: count }, (_, i) => message(first + i, address, { seen: i < opened }));
const ignored = () => [
  ...from("nunca@x.test", 10, 0, 100),
  ...from("casi@y.test", 10, 1, 200),
  ...from("abre@z.test", 10, 5, 300),
  ...from("pocos@w.test", 4, 0, 400),
];
const rarely = () => screen.getByRole("checkbox", { name: "Casi nunca los abres" });

test("«Casi nunca los abres» deja solo esos, lo explica y quita las marcas", async () => {
  const { backend, session, user } = await setup(createMockBackend({ messages: ignored() }));
  await found("abre@z.test");
  await user.click(box("abre@z.test"));
  await user.click(open("abre@z.test"));
  expect(screen.queryByText(/9 de cada 10/)).not.toBeInTheDocument();
  await user.click(rarely());
  await waitFor(() => expect(addresses()).toEqual(["casi@y.test", "nunca@x.test"]));
  expect(queries(backend).at(-1)).toMatchObject({ suggested: true });
  expect(session.selected).toEqual([]);
  expect(session.focused).toBeNull();
  expect(screen.getByText(/9 de cada 10/)).toBeInTheDocument();
  await user.click(rarely());
  await found("pocos@w.test");
  expect(queries(backend).at(-1)).toMatchObject({ suggested: false });
});

test("sin ninguno que casi nunca se abra, lo dice", async () => {
  const { user } = await setup(createMockBackend({ messages: from("abre@z.test", 10, 10) }));
  await found("abre@z.test");
  await user.click(rarely());
  await screen.findByText(/aquí no hay remitentes que casi nunca abras/);
});

test("en las sugerencias, abrir correos quita la marca pero no cierra al remitente", async () => {
  const messages = ignored();
  const { session, user } = await setup(createMockBackend({ messages }));
  await user.click(rarely());
  await found("nunca@x.test");
  await waitFor(() => expect(addresses()).toHaveLength(2));
  await user.click(box("nunca@x.test"));
  await user.click(box("casi@y.test"));
  await user.click(open("nunca@x.test"));
  for (const m of messages) if (m.address === "nunca@x.test") m.seen = true;
  session.revision++;
  await waitFor(() => expect(keys(session)).toEqual(["casi@y.test"]));
  expect(addresses()).toEqual(["casi@y.test"]);
  expect(session.focused).toMatchObject({ key: "nunca@x.test", unread: 0 });
});

test("en las sugerencias, lo marcado fuera de la búsqueda se conserva si sigue en ellas", async () => {
  const { session, user } = await setup(createMockBackend({ messages: ignored() }));
  await user.click(rarely());
  await waitFor(() => expect(addresses()).toHaveLength(2));
  await user.click(box("nunca@x.test"));
  await user.type(screen.getByRole("searchbox"), "casi");
  await waitFor(() => expect(addresses()).toEqual(["casi@y.test"]));
  session.revision++;
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(keys(session)).toEqual(["nunca@x.test"]);
});
