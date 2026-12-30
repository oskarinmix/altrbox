/**
 * The only script that can run in the frame: it tells the app about links. WebKit ignores the
 * handlers the app puts on a frame without scripts. The frame has its own origin, so neither
 * this script nor anything in the email reaches the app. When changing it, update `BRIDGE_HASH` here and in
 * `tauri.conf.json`; a test checks it.
 */
export const BRIDGE = `const tell=(type,event)=>{const link=event.target.closest?.("[data-href]");if(link)parent.postMessage({mail:type,url:link.getAttribute("data-href")},"*");return link};addEventListener("click",(event)=>{if(tell("open",event))event.preventDefault()});addEventListener("keydown",(event)=>{if(event.key==="Enter")tell("open",event);if(event.key==="Escape")parent.postMessage({mail:"escape"},"*")});for(const name of ["mouseover","focusin"])addEventListener(name,(event)=>tell("show",event));for(const name of ["mouseout","focusout"])addEventListener(name,(event)=>tell("hide",event));`;
export const BRIDGE_HASH = "sha256-vZqQT6/j68NgDUIDcggbLcFEYOYIo59HdHPiB5gJMag=";

const CSP = `default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src '${BRIDGE_HASH}'`;
const STYLE = "body{margin:12px;font:14px/1.5 system-ui,sans-serif;overflow-wrap:anywhere}img{max-width:100%;height:auto}[data-href]{cursor:pointer;text-decoration:underline}";

/** Address that would really open, or `null` if not allowed. */
function destination(href: string): string | null {
  try {
    const url = new URL(href);
    return ["http:", "https:", "mailto:"].includes(url.protocol) ? url.href : null;
  } catch {
    return null;
  }
}

/**
 * Prepares the `srcdoc` of an email. No element is left able to navigate:
 * links keep their destination in `data-href` and only the app opens them.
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
    // With no JavaScript involved, the system shows the real destination.
    element.setAttribute("title", url);
    element.setAttribute("tabindex", "0");
    element.setAttribute("role", "link");
  }
  const meta = doc.createElement("meta");
  meta.setAttribute("http-equiv", "Content-Security-Policy");
  meta.setAttribute("content", CSP);
  const style = doc.createElement("style");
  style.textContent = STYLE;
  const bridge = doc.createElement("script");
  bridge.textContent = BRIDGE;
  doc.head.prepend(meta, style, bridge);
  return `<!doctype html>${doc.documentElement.outerHTML}`;
}
