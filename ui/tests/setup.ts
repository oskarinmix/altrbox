import "@testing-library/jest-dom/vitest";
import { beforeEach } from "vitest";
import { locale } from "../src/lib/locale.svelte";

// Las pruebas leen la interfaz en español; `locale.test.ts` cubre el inglés, que es el inicial.
beforeEach(() => {
  locale.current = "es";
});
