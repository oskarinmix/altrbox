import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import TopBar from "../accounts/TopBar.svelte";
import Welcome from "../accounts/Welcome.svelte";
import { setup } from "../accounts/testing";
import { errorText, formatCount, formatDate, formatSize, formatTime } from "./format";
import { locale } from "./locale.svelte";

test("sin nada elegido, la interfaz está en inglés", async () => {
  localStorage.clear();
  vi.resetModules();
  const fresh = await import("./locale.svelte");
  expect(fresh.locale.current).toBe("en");
  expect(fresh.t("Trash", "Papelera")).toBe("Trash");
  expect(document.documentElement.lang).toBe("en");
});

test("se cambia a español en los ajustes, al momento, y se recuerda", async () => {
  locale.current = "en";
  await setup(TopBar);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const dialog = within(screen.getByRole("dialog", { name: "Settings" }));
  await user.selectOptions(dialog.getByRole("combobox", { name: "Language" }), "Español");
  expect(screen.getByRole("dialog", { name: "Ajustes" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Hoy", hidden: true })).toBeInTheDocument();
  expect(document.documentElement.lang).toBe("es");
  vi.resetModules();
  expect((await import("./locale.svelte")).locale.current).toBe("es");
});

test("también se elige en la bienvenida", async () => {
  locale.current = "en";
  await setup(Welcome);
  expect(screen.getByRole("heading")).toHaveTextContent("Add your Gmail account");
  await userEvent.setup().selectOptions(screen.getByRole("combobox", { name: "Language" }), "es");
  expect(screen.getByRole("heading")).toHaveTextContent("Añade tu cuenta de Gmail");
});

test("números, fechas y errores siguen el idioma", () => {
  const at = new Date(2025, 11, 26, 18, 5).getTime() / 1000;
  locale.current = "en";
  expect([formatCount(12345), formatSize(9_400_000)]).toEqual(["12,345", "9.4 MB"]);
  expect(formatDate(at, new Date(2026, 0, 1))).toBe("Dec 26, 2025");
  expect(formatTime(at)).toMatch(/^6:05\sPM$/);
  expect(errorText({ code: "network" })).toBe("Cannot reach the server. Try again.");
  locale.current = "es";
  expect([formatCount(12345), formatSize(9_400_000)]).toEqual(["12.345", "9,4 MB"]);
  expect(formatDate(at, new Date(2026, 0, 1))).toBe("26 dic 2025");
  expect(formatTime(at)).toBe("18:05");
});
