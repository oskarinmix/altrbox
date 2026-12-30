/** Idioma de la interfaz: inglés salvo que se elija otro en los ajustes. */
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
      // Sin almacenamiento, el cambio dura hasta cerrar.
    }
  },
};

/** El texto en el idioma actual. Se escriben juntos para que no falte ninguno. */
export const t = (en: string, es: string): string => (current === "es" ? es : en);
