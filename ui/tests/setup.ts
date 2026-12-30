import "@testing-library/jest-dom/vitest";
import { beforeEach } from "vitest";
import { locale } from "../src/lib/locale.svelte";

// Tests read the interface in Spanish; `locale.test.ts` covers English, which is the initial one.
beforeEach(() => {
  locale.current = "es";
});
