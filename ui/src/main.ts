import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";

const inTauri = "__TAURI_INTERNALS__" in window;
// Outside Tauri (npm run dev in the browser) sample data is used.
const backend = inTauri
  ? (await import("./lib/tauriBackend")).tauriBackend
  : (await import("./lib/demoBackend")).createDemoBackend();

mount(App, { target: document.getElementById("app")!, props: { backend } });
