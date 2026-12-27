import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { createMockBackend } from "../lib/mockBackend";
import { called, setup } from "./testing";
import Welcome from "./Welcome.svelte";

const email = () => screen.getByLabelText<HTMLInputElement>("Dirección de Gmail");
const password = () => screen.getByLabelText<HTMLInputElement>("Contraseña de aplicación");
const submit = () => screen.getByRole<HTMLButtonElement>("button", { name: /Conectar|Conectando/ });

async function fill() {
  const user = userEvent.setup();
  await user.type(email(), "nueva@gmail.com");
  await user.type(password(), "abcd efgh ijkl mnop");
  return user;
}

test("explica los requisitos y abre las páginas de Google fuera de la app", async () => {
  const { backend } = await setup(Welcome);
  expect(document.body).toHaveTextContent("verificación en dos pasos");
  expect(document.body).toHaveTextContent("cuentas de empresa");
  const user = userEvent.setup();
  await user.click(screen.getByRole("link", { name: /Crear la contraseña/ }));
  await user.click(screen.getByRole("link", { name: /Ayuda de Google/ }));
  expect(called(backend, "openExternal")).toEqual([
    ["https://myaccount.google.com/apppasswords"],
    ["https://support.google.com/accounts/answer/185833"],
  ]);
});

test("añade la cuenta, recarga y borra la contraseña sin escribirla en consola", async () => {
  const spies = (["log", "info", "warn", "error", "debug"] as const).map((m) => vi.spyOn(console, m));
  const { backend, session } = await setup(Welcome);
  expect(password()).toHaveAttribute("type", "password");
  const user = await fill();
  await user.click(submit());
  expect(called(backend, "addAccount")).toEqual([["nueva@gmail.com", "abcd efgh ijkl mnop"]]);
  await vi.waitFor(() => expect(session.accounts).toHaveLength(3));
  expect(password().value).toBe("");
  for (const spy of spies) expect(spy).not.toHaveBeenCalled();
});

test("si falla, muestra el motivo, conserva la dirección y borra la contraseña", async () => {
  const backend = createMockBackend();
  await setup(Welcome, { backend });
  backend.failNext("addAccount", "auth_failed");
  const user = await fill();
  await user.click(submit());
  expect(await screen.findByRole("alert")).toHaveTextContent("Gmail rechazó la contraseña de aplicación.");
  expect(email().value).toBe("nueva@gmail.com");
  expect(password().value).toBe("");
  expect(submit()).toBeEnabled();
});

test("bloquea el botón mientras conecta", async () => {
  const backend = createMockBackend();
  let finish = () => {};
  const add = vi.fn(() => new Promise<never>((_, reject) => (finish = () => reject({ code: "network" }))));
  backend.addAccount = add;
  await setup(Welcome, { backend });
  const user = await fill();
  await user.click(submit());
  expect(submit()).toBeDisabled();
  await user.click(submit());
  expect(add).toHaveBeenCalledTimes(1);
  finish();
  await vi.waitFor(() => expect(submit()).toBeEnabled());
});

test("avisa si la contraseña no se podrá guardar", async () => {
  const backend = createMockBackend();
  backend.passwordsPersist = async () => false;
  await setup(Welcome, { backend });
  expect(await screen.findByText(/no tiene un llavero disponible/)).toBeVisible();
});
