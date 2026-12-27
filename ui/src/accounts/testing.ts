// Solo para pruebas: monta un componente con su sesión y completa `<dialog>` en jsdom.
import { render } from "@testing-library/svelte";
import type { Component } from "svelte";
import { createMockBackend, type MockBackend } from "../lib/mockBackend";
import { Session } from "../lib/session.svelte";
import Harness from "./Harness.svelte";

HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
  this.querySelector<HTMLElement>("button, input, select, a[href]")?.focus();
};
HTMLDialogElement.prototype.close = function () {
  if (!this.open) return;
  this.open = false;
  this.dispatchEvent(new Event("close"));
};

export async function setup(
  component: Component<any>,
  { backend = createMockBackend(), props = {} }: { backend?: MockBackend; props?: object } = {},
) {
  const session = new Session(backend);
  const stop = await session.start();
  const view = render(Harness, { props: { session, component, props } });
  return { ...view, backend, session, stop };
}

export const called = (backend: MockBackend, method: string) =>
  backend.calls.filter((c) => c.method === method).map((c) => c.args);
