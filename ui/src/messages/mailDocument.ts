const CSP = "default-src 'none'; img-src data:; style-src 'unsafe-inline'";
const STYLE = "body{margin:12px;font:14px/1.5 system-ui,sans-serif;overflow-wrap:anywhere}img{max-width:100%;height:auto}[data-href]{cursor:pointer;text-decoration:underline}";

/** Dirección que se abriría de verdad, o `null` si no se permite. */
function destination(href: string): string | null {
  try {
    const url = new URL(href);
    return ["http:", "https:", "mailto:"].includes(url.protocol) ? url.href : null;
  } catch {
    return null;
  }
}

/**
 * Prepara el `srcdoc` de un correo. Ningún elemento queda capaz de navegar:
 * los enlaces guardan su destino en `data-href` y solo la app los abre. Así,
 * aunque el WebView no ejecute los manejadores de un marco aislado, un clic no hace nada.
 */
export function mailDocument(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll("base, meta[http-equiv], form, iframe, frame, object, embed, script, link")
    .forEach((element) => element.remove());
  for (const element of doc.querySelectorAll("*")) {
    const href = element.getAttribute("href") ?? element.getAttribute("xlink:href");
    for (const name of ["href", "xlink:href", "target", "action", "formaction", "ping"])
      element.removeAttribute(name);
    const url = href === null ? null : destination(href);
    if (url === null) continue;
    element.setAttribute("data-href", url);
    // Sin JavaScript de por medio, el sistema enseña el destino real.
    element.setAttribute("title", url);
    element.setAttribute("tabindex", "0");
    element.setAttribute("role", "link");
  }
  const meta = doc.createElement("meta");
  meta.setAttribute("http-equiv", "Content-Security-Policy");
  meta.setAttribute("content", CSP);
  const style = doc.createElement("style");
  style.textContent = STYLE;
  doc.head.prepend(meta, style);
  return `<!doctype html>${doc.documentElement.outerHTML}`;
}
