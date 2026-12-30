/** Interface language: English unless another is chosen in settings. */
export type Locale = "en" | "es";

const KEY = "altrbox.locale";

function saved(): Locale {
  try {
    return localStorage.getItem(KEY) === "es" ? "es" : "en";
  } catch {
    return "en";
  }
}

let current = $state<Locale>(saved());
document.documentElement.lang = saved();

export const locale = {
  get current(): Locale {
    return current;
  },
  set current(value: Locale) {
    current = value;
    document.documentElement.lang = value;
    try {
      localStorage.setItem(KEY, value);
    } catch {
      // Without storage, the change lasts until closing.
    }
  },
};

/** The text in the current language. Both are written together so none is missing. */
export const t = (en: string, es: string): string => (current === "es" ? es : en);
