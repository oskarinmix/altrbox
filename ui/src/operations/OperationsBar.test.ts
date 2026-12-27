import { fireEvent, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { called, setup } from "../accounts/testing";
import type { Operation } from "../lib/api";
import { createMockBackend, type MockBackend } from "../lib/mockBackend";
import OperationsBar from "./OperationsBar.svelte";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
  vi.setSystemTime(1_000_000_000);
});
afterEach(() => vi.useRealTimers());

const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const operation = (change: Partial<Operation> = {}): Operation => ({
  id: 1, state: "waiting", createdAt: 1_000_000, executeAfter: 1_000_008, total: 812,
  moved: 0, failed: 0, skipped: 0, error: null, ...change,
});
const live = () => document.querySelector("[aria-live='polite']")!;

async function start(listed: Operation[] = []) {
  const backend: MockBackend = createMockBackend();
  backend.listOperations = async () => listed;
  await setup(OperationsBar, { backend });
  await tick();
  return backend;
}
async function change(backend: MockBackend, value: Partial<Operation>) {
  backend.emit({ type: "operationChanged", operation: operation(value) });
  await tick();
}
const text = () => document.body.textContent!.replace(/\s+/g, " ");

test("en espera: cuenta atrás visible, anunciada una sola vez, y Deshacer", async () => {
  const backend = await start();
  await change(backend, {});
  expect(text()).toContain("812 correos irán a la papelera en 8 s");
  const announced = live().textContent;
  expect(announced).toContain("812 correos irán a la papelera");
  await tick(3000);
  expect(text()).toContain("812 correos irán a la papelera en 5 s");
  expect(live().textContent).toBe(announced);
  await fireEvent.click(screen.getByRole("button", { name: "Deshacer" }));
  expect(called(backend, "undoOperation")).toEqual([[1]]);
});

test("carga las pendientes: en pausa se puede continuar o descartar", async () => {
  const backend = await start([operation({ state: "paused" })]);
  expect(text()).toContain("En pausa: 812 correos aún sin mover");
  await fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  await tick();
  await fireEvent.click(screen.getByRole("button", { name: "Descartar" }));
  expect(called(backend, "resumeOperation")).toEqual([[1]]);
  expect(called(backend, "undoOperation")).toEqual([[1]]);
});

test("en curso muestra el progreso", async () => {
  const backend = await start();
  await change(backend, { state: "running", moved: 200 });
  expect(text()).toContain("200 de 812");
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", "200");
  expect(screen.queryByRole("button")).toBeNull();
});

test.each(["partial", "failed"] as const)("%s dice cuántos se movieron, el motivo y reintenta", async (state) => {
  const backend = await start([operation({ state, moved: 300, failed: 512, error: "network" })]);
  expect(text()).toContain("Se movieron 300 de 812 correos");
  expect(text()).toContain("No hay conexión");
  await fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  expect(called(backend, "resumeOperation")).toEqual([[1]]);
});

test("terminada: el aviso se cierra solo a los 6 s", async () => {
  const backend = await start();
  await change(backend, { state: "done", moved: 810, skipped: 2 });
  expect(text()).toContain("810 correos movidos a la papelera de Gmail");
  expect(text()).toContain("2 se omitieron");
  await tick(5999);
  expect(text()).toContain("810 correos");
  await tick(1);
  expect(document.querySelector("li")).toBeNull();
});

test("fallida: se puede ocultar sin reintentar", async () => {
  const backend = await start([operation({ state: "failed", failed: 812, error: "network" })]);
  expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "Cerrar aviso" }));
  expect(document.querySelector("li")).toBeNull();
  expect(backend.calls.some((c) => c.method === "resumeOperation")).toBe(false);
});

test("cancelada: lo explica hasta que se cierra", async () => {
  const backend = await start();
  await change(backend, { state: "cancelled", error: "uid_validity_changed" });
  await tick(10_000);
  expect(text()).toContain("Cancelada: Gmail reorganizó el buzón");
  expect(text()).toContain("No se movió ningún correo");
  await fireEvent.click(screen.getByRole("button", { name: "Cerrar aviso" }));
  expect(document.querySelector("li")).toBeNull();
});

test("deshecha: confirma que no se movió nada", async () => {
  const backend = await start();
  await change(backend, {});
  await change(backend, { state: "undone" });
  expect(text()).toContain("No se movió ningún correo");
  await tick(6000);
  expect(document.querySelector("li")).toBeNull();
});

test("si Deshacer llega tarde, lo dice", async () => {
  const backend = await start([operation()]);
  backend.failNext("undoOperation", "invalid_state");
  await fireEvent.click(screen.getByRole("button", { name: "Deshacer" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent("La acción ya no se puede cambiar.");
});

test("un evento más nuevo que la carga inicial no se pisa", async () => {
  const backend = createMockBackend();
  let answer = (_: Operation[]) => {};
  backend.listOperations = () => new Promise((resolve) => (answer = resolve));
  await setup(OperationsBar, { backend });
  await tick();
  await change(backend, { state: "running", moved: 200 });
  answer([operation()]);
  await tick();
  expect(text()).toContain("200 de 812");
  expect(screen.queryByRole("button", { name: "Deshacer" })).toBeNull();
});
