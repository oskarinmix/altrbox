import type { AppError, Category, ErrorCode } from "./api";
import { locale, t } from "./locale.svelte";
import type { Period } from "./session.svelte";

const numbers = { en: new Intl.NumberFormat("en"), es: new Intl.NumberFormat("es") };
export const formatCount = (value: number): string => numbers[locale.current].format(value);

export function formatSize(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${Math.round(bytes / 1000)} kB`;
  const [value, unit] = bytes < 1e9 ? [bytes / 1e6, "MB"] : [bytes / 1e9, "GB"];
  return `${value.toLocaleString(locale.current, { maximumFractionDigits: 1 })} ${unit}`;
}

export const emailCount = (value: number): string =>
  `${formatCount(value)} ${value === 1 ? t("email", "correo") : t("emails", "correos")}`;

/** "26 dic" or "Dec 26" this year; with the year otherwise. */
export function formatDate(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  const year = date.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString(locale.current, { day: "numeric", month: "short", year });
}

/** "09:05" or "9:05 AM" */
export const formatTime = (seconds: number): string =>
  new Date(seconds * 1000).toLocaleTimeString(locale.current, {
    hour: locale.current === "es" ? "2-digit" : "numeric",
    minute: "2-digit",
  });

const CATEGORIES: Record<Category, [en: string, es: string]> = {
  primary: ["Primary", "Principal"],
  promotions: ["Promotions", "Promociones"],
  social: ["Social", "Social"],
  updates: ["Updates", "Notificaciones"],
  forums: ["Forums", "Foros"],
};
export const categories = Object.keys(CATEGORIES) as Category[];
/** With the names Gmail uses. */
export const categoryName = (category: Category): string => t(...CATEGORIES[category]);

const PERIODS: Record<Period, { tab: [en: string, es: string]; title: [en: string, es: string] }> = {
  today: { tab: ["Today", "Hoy"], title: ["Today", "Hoy"] },
  day: { tab: ["1 day", "1 día"], title: ["Last 24 hours", "Últimas 24 horas"] },
  threeDays: { tab: ["3 days", "3 días"], title: ["Last 3 days", "Últimos 3 días"] },
  week: { tab: ["1 week", "1 semana"], title: ["Last 7 days", "Últimos 7 días"] },
};
export const periodTab = (period: Period): string => t(...PERIODS[period].tab);
export const periodTitle = (period: Period): string => t(...PERIODS[period].title);

const ERRORS: Record<ErrorCode, [en: string, es: string]> = {
  auth_failed: [
    "Gmail rejected the app password.",
    "Gmail rechazó la contraseña de aplicación.",
  ],
  network: [
    "Cannot reach the server. Try again.",
    "No hay conexión con el servidor. Inténtalo de nuevo.",
  ],
  rate_limited: [
    "Gmail asks to wait. Altrbox will retry.",
    "Gmail pide esperar. Altrbox lo reintentará.",
  ],
  all_mail_hidden: [
    "Turn on “Show in IMAP” for “All Mail” in the Gmail label settings.",
    "Activa «Mostrar en IMAP» para «Todos» en los ajustes de etiquetas de Gmail.",
  ],
  unsupported: [
    "The server does not support this action.",
    "El servidor no admite esta acción.",
  ],
  uid_validity_changed: [
    "Gmail reorganized the mailbox. It must be scanned again.",
    "Gmail reorganizó el buzón. Hay que analizarlo de nuevo.",
  ],
  not_found: [
    "That item no longer exists.",
    "Ese elemento ya no existe.",
  ],
  already_exists: [
    "That account is already added.",
    "Esa cuenta ya está añadida.",
  ],
  preview_expired: [
    "The preview expired. Open it again.",
    "La vista previa caducó. Vuelve a abrirla.",
  ],
  confirmation_required: [
    "They all look like receipts, orders or codes. Tick the box to include them.",
    "Todos parecen recibos, pedidos o códigos. Marca la casilla para incluirlos.",
  ],
  invalid_state: [
    "The action can no longer be changed.",
    "La acción ya no se puede cambiar.",
  ],
  blocked_url: [
    "Altrbox blocked that address for security.",
    "Altrbox bloqueó esa dirección por seguridad.",
  ],
  secrets_unavailable: [
    "The system keychain is not available.",
    "El llavero del sistema no está disponible.",
  ],
  invalid_input: [
    "Check the data.",
    "Revisa los datos.",
  ],
  storage: [
    "Could not save on this computer.",
    "No se pudo guardar en este equipo.",
  ],
  internal: [
    "Something failed inside Altrbox.",
    "Algo falló dentro de Altrbox.",
  ],
};

export function errorText(error: unknown): string {
  const code = (error as Partial<AppError> | null)?.code;
  return t(...((code && ERRORS[code]) || ERRORS.internal));
}
