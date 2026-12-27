import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";

const inTauri = "__TAURI_INTERNALS__" in window;
// Fuera de Tauri (npm run dev en el navegador) se usan datos de ejemplo.
const backend = inTauri
  ? (await import("./lib/tauriBackend")).tauriBackend
  : (await import("./lib/mockBackend")).createMockBackend();

mount(App, { target: document.getElementById("app")!, props: { backend } });
