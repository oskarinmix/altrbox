import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { createMockBackend, sampleMessages } from "../lib/mockBackend";
import config from "../../../src-tauri/tauri.conf.json";
import { BRIDGE, BRIDGE_HASH, mailDocument } from "./mailDocument";
import Reader from "./Reader.svelte";

const parse = (html: string) => new DOMParser().parseFromString(mailDocument(html), "text/html");

test("the document carries the CSP before any email content", () => {
  const doc = parse(`<style>p { color: red }</style><p>Hola</p>`);
  const first = doc.head.firstElementChild!;
  expect(first.getAttribute("http-equiv")).toBe("Content-Security-Policy");
  expect(first.getAttribute("content")).toBe(
    `default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src '${BRIDGE_HASH}'`,
  );
  expect(doc.body.textContent).toContain("Hola");
});

test("no link can navigate even if the handlers fail", () => {
  const doc = parse(
    `<meta http-equiv="refresh" content="0;url=https://malo.example"><base href="https://malo.example">
     <form action="https://malo.example"><button>x</button></form>
     <map name="m"><area href="https://malo.example"></map>
     <a href="https://bánco.example/a" target="_top" title="banco.com">a</a>
     <a href="javascript:alert(1)">b</a><a href="/relativo">c</a>
     <svg><a xlink:href="https://malo.example">d</a></svg>`,
  );
  expect(doc.querySelectorAll("[href], [target], [action], base, form, meta[http-equiv=refresh]")).toHaveLength(0);
  expect([...doc.querySelectorAll("*")].some((e) => e.hasAttribute("xlink:href"))).toBe(false);
  const links = doc.querySelectorAll("[data-href]");
  expect(links).toHaveLength(3); // the area, the first link and the SVG one
  const link = doc.querySelector("a[data-href]")!;
  expect(link.getAttribute("data-href")).toBe("https://xn--bnco-5na.example/a");
  expect(link.getAttribute("title")).toBe("https://xn--bnco-5na.example/a");
  expect(link.getAttribute("tabindex")).toBe("0");
});

const message = sampleMessages()[0]!;

function setup(backend = createMockBackend()) {
  const onback = vi.fn();
  const view = render(Reader, { backend, message, onback });
  return { backend, onback, view, user: userEvent.setup() };
}

const frame = () => screen.getByTitle<HTMLIFrameElement>("Contenido del correo");

test("only our script can run, and without access to the app", async () => {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(BRIDGE));
  expect(BRIDGE_HASH).toBe(`sha256-${btoa(String.fromCharCode(...new Uint8Array(digest)))}`);
  expect(config.app.security.csp).toContain(`script-src 'self' '${BRIDGE_HASH}';`);
  const doc = parse(`<script>malo()</script><p>Hola</p>`);
  expect([...doc.scripts].map((script) => script.textContent)).toEqual([BRIDGE]);
  setup();
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  // With `allow-same-origin` the email would share origin with the app.
  expect(frame().getAttribute("sandbox")).toBe("allow-scripts");
});

test("the script reports links and stops them from navigating", async () => {
  const sent: unknown[] = [];
  const stop = new AbortController();
  // It runs on this document, with a `parent` that records what is sent.
  const listen = (name: string, run: (event: Event) => void) => addEventListener(name, run, stop);
  new Function("parent", "addEventListener", BRIDGE)({ postMessage: (data: unknown) => sent.push(data) }, listen);
  document.body.innerHTML = `<a data-href="https://a.example/" tabindex="0"><b>a</b></a><p>texto</p>`;
  const [inner, plain] = [document.querySelector("b")!, document.querySelector("p")!];
  for (const name of ["mouseover", "mouseout", "focusin", "focusout"]) inner.dispatchEvent(new Event(name, { bubbles: true }));
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  inner.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  plain.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  await fireEvent.keyDown(inner, { key: "Enter" });
  await fireEvent.keyDown(plain, { key: "Escape" });
  stop.abort();
  document.body.innerHTML = "";
  const url = "https://a.example/";
  expect(sent).toEqual([
    ...["show", "hide", "show", "hide", "open", "open"].map((mail) => ({ mail, url })),
    { mail: "escape" },
  ]);
});

test("links open outside and show their real destination", async () => {
  const { backend, onback } = setup();
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  const url = "https://tienda.example/oferta";
  const send = (data: unknown, source: Window | null = frame().contentWindow) =>
    fireEvent(window, new MessageEvent("message", { data, source }));
  await send({ mail: "show", url });
  expect(screen.getByRole("status")).toHaveTextContent(url);
  await send({ mail: "hide", url });
  expect(screen.getByRole("status")).toHaveTextContent("");
  // Neither another window nor a malformed notice opens anything.
  await send({ mail: "open", url: "https://malo.example" }, window);
  await send({ mail: "open", url: { toString: () => url } });
  await send(null);
  await send({ mail: "open", url });
  const opened = backend.calls.filter((c) => c.method === "openExternal");
  expect(opened.map((c) => c.args)).toEqual([[url]]);
  await send({ mail: "escape" });
  expect(onback).toHaveBeenCalledOnce();
});

test("load images only if there are any, and attachments without download", async () => {
  const { backend, user } = setup();
  await user.click(await screen.findByRole("button", { name: "Cargar imágenes" }));
  await waitFor(() => expect(frame().getAttribute("srcdoc")).toContain("Con imágenes"));
  expect(screen.queryByRole("button", { name: "Cargar imágenes" })).not.toBeInTheDocument();
  expect(backend.calls.filter((c) => c.method === "loadRemoteImages")).toHaveLength(1);
  expect(screen.getByText("documento.pdf")).toBeInTheDocument();
  expect(screen.getByText(/48 kB/)).toBeInTheDocument();
  expect(screen.queryByRole("link")).not.toBeInTheDocument();
});

test("without remote images there is no button", async () => {
  const backend = createMockBackend();
  const real = backend.openMessage;
  backend.openMessage = async (id) => {
    const opened = await real(id);
    opened.content.remoteImages = [];
    return opened;
  };
  setup(backend);
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  expect(screen.queryByRole("button", { name: "Cargar imágenes" })).not.toBeInTheDocument();
});

test("shows the error, allows retrying and goes back with the button or Escape", async () => {
  const backend = createMockBackend();
  backend.failNext("openMessage", "network");
  const { user, onback } = setup(backend);
  expect(screen.getByRole("button", { name: "Volver" })).toHaveFocus();
  await user.click(await screen.findByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  await user.click(screen.getByRole("button", { name: "Volver" }));
  await user.keyboard("{Escape}");
  expect(onback).toHaveBeenCalledTimes(2);
});
