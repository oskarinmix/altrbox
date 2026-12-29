import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";
import Settings from "../accounts/Settings.svelte";
import { called, setup } from "../accounts/testing";
import type { MessageSelection, RuleDraft } from "../lib/api";
import { locale } from "../lib/locale.svelte";
import { createMockBackend } from "../lib/mockBackend";
import { Session } from "../lib/session.svelte";
import TestHarness from "../messages/TestHarness.svelte";
import { groups } from "../messages/testing";
import RuleDialog from "./RuleDialog.svelte";

beforeEach(() => void (locale.current = "es"));

const NEWS = "news@tienda.example";

function open(props: Partial<ComponentProps<typeof RuleDialog>> = {}, backend = createMockBackend()) {
  const onclose = vi.fn();
  render(RuleDialog, { props: { backend, onclose, ...props } });
  return { backend, onclose, user: userEvent.setup() };
}
const drafts = (backend: ReturnType<typeof createMockBackend>) =>
  called(backend, "saveRule").map(([id, draft]) => [id, draft as RuleDraft] as const);
const senders = () => screen.getByRole("textbox", { name: "Remitentes" });
const save = () => screen.getByRole("button", { name: /^Guardar/ });

test("pega varios dominios y etiqueta, sin aplicar a lo que ya hay", async () => {
  const { backend, onclose, user } = open();
  await user.type(senders(), "banco.example, red.example\ntienda.example");
  await user.type(screen.getByRole("combobox", { name: "Poner etiqueta" }), "Bancos");
  await screen.findByText(/que ya están/);
  expect(screen.getByRole("checkbox", { name: /Aplicar también/ })).not.toBeChecked();
  await user.click(save());
  await waitFor(() => expect(onclose).toHaveBeenCalled());
  expect(drafts(backend)[0]![1]).toMatchObject({
    senders: ["banco.example", "red.example", "tienda.example"],
    action: { type: "organize", label: "Bancos" },
  });
  expect(called(backend, "applyRule")).toHaveLength(0);
});

test("explica junto al campo lo que no vale", async () => {
  const { user } = open();
  await user.type(senders(), "banco");
  expect(await screen.findByText(/No es un remitente: banco/)).not.toHaveAttribute("role");
  await user.tab();
  expect(screen.getByText(/No es un remitente: banco/)).toHaveAttribute("role", "alert");
  await user.clear(senders());
  await user.selectOptions(screen.getByRole("combobox", { name: "Condición del texto" }), "No contiene");
  await user.type(screen.getByRole("textbox", { name: /Texto del asunto/ }), "zelle");
  await screen.findByText(/alcanzaría a casi todo/);
});

test("si aplicar falla, la regla queda guardada y reintentar no la duplica", async () => {
  const backend = createMockBackend();
  backend.failNext("applyRule", "network");
  const { onclose, user } = open({ senders: [NEWS] }, backend);
  await user.click(screen.getByRole("checkbox", { name: "Archivar" }));
  await user.click(await screen.findByRole("checkbox", { name: /Aplicar también a los 30/ }));
  await user.click(save());
  await screen.findByText(/La regla está guardada/);
  await user.click(screen.getByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(onclose).toHaveBeenCalledWith("Regla guardada y aplicada a 30 correos."));
  expect(await backend.listRules()).toHaveLength(1);
  const [first, second] = drafts(backend);
  expect([first![0], second![0]]).toEqual([null, (await backend.listRules())[0]!.id]);
});

test("añade remitentes a una regla que ya existe", async () => {
  const backend = createMockBackend();
  const rule = await backend.saveRule(null, {
    enabled: true, senders: ["banco.example"], search: null,
    action: { type: "organize", label: "Bancos", archive: false, markSeen: false },
  });
  const { onclose, user } = open({ senders: ["otrobanco.example"] }, backend);
  await user.selectOptions(await screen.findByRole("combobox", { name: "Añadir a" }), String("Etiquetar «Bancos» · banco.example"));
  expect(senders()).toHaveValue("banco.example\notrobanco.example");
  await user.click(save());
  await waitFor(() => expect(onclose).toHaveBeenCalled());
  expect(await backend.listRules()).toMatchObject([{ id: rule.id, senders: ["banco.example", "otrobanco.example"] }]);
});

test("una vista previa vieja no pisa a la nueva", async () => {
  const backend = createMockBackend();
  const real = backend.previewRule;
  let release = () => {};
  backend.previewRule = (draft) =>
    draft.senders[0] === NEWS ? new Promise((resolve) => (release = () => void real(draft).then(resolve))) : real(draft);
  const { user } = open({ senders: [NEWS] }, backend);
  await waitFor(() => expect(senders()).toHaveValue(NEWS));
  await user.clear(senders());
  await user.type(senders(), "banco.example");
  await screen.findByText("24 correos que ya están");
  release();
  await new Promise((done) => setTimeout(done, 20));
  expect(screen.getByText("24 correos que ya están")).toBeInTheDocument();
});

async function panel(focus: string, backend = createMockBackend()) {
  const session = new Session(backend);
  await session.start();
  session.focused = (await groups(backend)).find((g) => g.key === focus)!;
  render(TestHarness, { session });
  return { backend, session, user: userEvent.setup() };
}

test("bloquear manda también lo que hay y conserva recibos solo si se pide", async () => {
  const { backend, user } = await panel(NEWS);
  await user.click(screen.getByRole("button", { name: "Bloquear" }));
  const dialog = within(screen.getByRole("dialog", { name: "Bloquear" }));
  expect(dialog.getByRole("checkbox", { name: /Conservar recibos/ })).not.toBeChecked();
  expect(await dialog.findByRole("checkbox", { name: /Mandar también los/ })).toBeChecked();
  await user.click(dialog.getByRole("button", { name: /Bloquear y borrar/ }));
  await screen.findByText(/Bloqueado\./);
  expect(drafts(backend)[0]![1]).toMatchObject({ senders: [NEWS], action: { type: "trash", keepTransactional: false } });
  expect(called(backend, "applyRule")).toHaveLength(1);
});

test("la regla se abre con el filtro escrito", async () => {
  const { user } = await panel(NEWS);
  await user.selectOptions(screen.getByRole("combobox", { name: "Cómo buscar" }), "No contiene");
  await user.type(screen.getByRole("searchbox"), "oferta");
  await screen.findByText(/\d+ encontrados/);
  await waitFor(() => expect(screen.getByRole("button", { name: "Regla" })).toBeEnabled());
  await user.click(screen.getByRole("button", { name: "Regla" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByRole("textbox", { name: /Texto del asunto/ })).toHaveValue("oferta");
  expect(dialog.getByRole("combobox", { name: "Condición del texto" })).toHaveDisplayValue("No contiene");
});

test("sin remitente conocido no se ofrece bloquear", async () => {
  await panel("");
  expect(screen.queryByRole("button", { name: "Bloquear" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Regla" })).not.toBeInTheDocument();
});

test("archivar se puede deshacer desde el aviso", async () => {
  const { backend, user } = await panel(NEWS);
  await user.click(screen.getByRole("button", { name: "Archivar" }));
  await screen.findByText("24 correos archivados.");
  await user.click(screen.getByRole("button", { name: "Deshacer" }));
  await screen.findByText(/Deshecho/);
  const [archived, undone] = called(backend, "setInInbox");
  expect(archived![1]).toBe(false);
  expect(undone![1]).toBe(true);
  expect((undone![0] as MessageSelection).target).toMatchObject({ type: "messages" });
  expect((undone![0] as MessageSelection).inboxOnly).toBe(false);
});

test("en Ajustes se desactiva, se borra con confirmación y se desbloquea", async () => {
  const backend = createMockBackend();
  await backend.saveRule(null, { enabled: true, senders: ["banco.example"], search: null, action: { type: "organize", label: "Bancos", archive: true, markSeen: false } });
  await backend.saveRule(null, { enabled: true, senders: [NEWS], search: null, action: { type: "trash", keepTransactional: false } });
  await setup(Settings, { backend, props: { onclose: () => {} } });
  const user = userEvent.setup();
  const sentence = "De banco.example: etiquetar «Bancos» y archivar.";
  await user.click(await screen.findByRole("checkbox", { name: `Activada: ${sentence}` }));
  await waitFor(async () => expect((await backend.listRules())[0]!.enabled).toBe(false));
  await user.click(screen.getByRole("button", { name: `Borrar: ${sentence}` }));
  expect(await backend.listRules()).toHaveLength(2);
  await user.click(screen.getByRole("button", { name: "Borrar regla" }));
  await waitFor(async () => expect(await backend.listRules()).toHaveLength(1));
  await user.click(await screen.findByRole("button", { name: `Desbloquear ${NEWS}` }));
  await waitFor(async () => expect(await backend.listRules()).toHaveLength(0));
});

test("«Marcar todos» lleva a la regla también los remitentes que aún no se han cargado", async () => {
  const backend = createMockBackend();
  const real = backend.listMessages;
  // Más de una página, con un remitente que solo aparece en la segunda.
  backend.listMessages = async (query) => {
    const [row] = (await real({ ...query, offset: 0, limit: 1 })).messages;
    const all = Array.from({ length: 150 }, (_, n) => ({
      ...row!, id: 1000 + n, flagged: false, address: n < 149 ? "banco.uno@example.com" : "ultimo@example.org",
    }));
    return { messages: all.slice(query.offset, query.offset + query.limit), total: all.length };
  };
  const session = new Session(backend);
  await session.start();
  session.period = "week";
  render(TestHarness, { session });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Marcar todos" }));
  await user.click(await screen.findByRole("button", { name: "Regla" }));
  expect(senders()).toHaveValue("banco.uno@example.com\nultimo@example.org");
});
