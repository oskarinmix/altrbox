import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { createMockBackend, sampleMessages } from "../lib/mockBackend";
import { mailDocument } from "./mailDocument";
import Reader from "./Reader.svelte";

const parse = (html: string) => new DOMParser().parseFromString(mailDocument(html), "text/html");

test("el documento lleva la CSP antes que cualquier contenido del correo", () => {
  const doc = parse(`<style>p { color: red }</style><p>Hola</p>`);
  const first = doc.head.firstElementChild!;
  expect(first.getAttribute("http-equiv")).toBe("Content-Security-Policy");
  expect(first.getAttribute("content")).toBe("default-src 'none'; img-src data:; style-src 'unsafe-inline'");
  expect(doc.body.textContent).toContain("Hola");
});

test("ningún enlace puede navegar aunque fallen los manejadores", () => {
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
  expect(links).toHaveLength(3); // el área, el primer enlace y el del SVG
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

test("el marco no permite scripts", async () => {
  setup();
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  expect(frame().getAttribute("sandbox")).toBe("allow-same-origin");
});

/** jsdom no carga `srcdoc`: se copia en el documento del marco y se avisa. */
async function loadFrame(): Promise<Document> {
  await waitFor(() => expect(frame()).toHaveAttribute("srcdoc"));
  const doc = frame().contentDocument!;
  const source = new DOMParser().parseFromString(frame().getAttribute("srcdoc")!, "text/html");
  doc.documentElement.innerHTML = source.documentElement.innerHTML;
  await fireEvent.load(frame());
  return doc;
}

test("los enlaces se abren fuera y enseñan su destino real", async () => {
  const { backend } = setup();
  const link = (await loadFrame()).querySelector("[data-href]")!;
  await fireEvent.mouseOver(link);
  expect(screen.getByRole("status")).toHaveTextContent("https://tienda.example/oferta");
  await fireEvent.mouseOut(link);
  expect(screen.getByRole("status")).toHaveTextContent("");
  await fireEvent.focusIn(link);
  expect(screen.getByRole("status")).toHaveTextContent("https://tienda.example/oferta");
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  link.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  await fireEvent.keyDown(link, { key: "Enter" });
  await waitFor(() => expect(backend.calls.filter((c) => c.method === "openExternal")).toHaveLength(2));
  expect(backend.calls.at(-1)!.args).toEqual(["https://tienda.example/oferta"]);
});

test("cargar imágenes solo si hay, y adjuntos sin descarga", async () => {
  const { backend, user } = setup();
  await user.click(await screen.findByRole("button", { name: "Cargar imágenes" }));
  await waitFor(() => expect(frame().getAttribute("srcdoc")).toContain("Con imágenes"));
  expect(screen.queryByRole("button", { name: "Cargar imágenes" })).not.toBeInTheDocument();
  expect(backend.calls.filter((c) => c.method === "loadRemoteImages")).toHaveLength(1);
  expect(screen.getByText("documento.pdf")).toBeInTheDocument();
  expect(screen.getByText(/48 kB/)).toBeInTheDocument();
  expect(screen.queryByRole("link")).not.toBeInTheDocument();
});

test("sin imágenes remotas no hay botón", async () => {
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

test("muestra el error, deja reintentar y vuelve con el botón o Escape", async () => {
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
