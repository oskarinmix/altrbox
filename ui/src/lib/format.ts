import type { AppError, ErrorCode } from "./api";

const number = new Intl.NumberFormat("es");
export const formatCount = (value: number): string => number.format(value);

export function formatSize(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${Math.round(bytes / 1000)} kB`;
  const [value, unit] = bytes < 1e9 ? [bytes / 1e6, "MB"] : [bytes / 1e9, "GB"];
  return `${value.toLocaleString("es", { maximumFractionDigits: 1 })} ${unit}`;
}

/** "26 dic" este año; "26 dic 2025" en otros. */
export function formatDate(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  const year = date.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString("es", { day: "numeric", month: "short", year });
}

/** "09:05" */
export const formatTime = (seconds: number): string =>
  new Date(seconds * 1000).toLocaleTimeString("es", { hour: "2-digit", minute: "2-digit" });

const ERRORS: Record<ErrorCode, string> = {
  auth_failed: "Gmail rechazó la contraseña de aplicación.",
  network: "No hay conexión con el servidor. Inténtalo de nuevo.",
  rate_limited: "Gmail pide esperar. Grust lo reintentará.",
  all_mail_hidden: "Activa «Mostrar en IMAP» para «Todos» en los ajustes de etiquetas de Gmail.",
  unsupported: "El servidor no admite esta acción.",
  uid_validity_changed: "Gmail reorganizó el buzón. Hay que analizarlo de nuevo.",
  not_found: "Ese elemento ya no existe.",
  already_exists: "Esa cuenta ya está añadida.",
  preview_expired: "La vista previa caducó. Vuelve a abrirla.",
  confirmation_required: "Todos parecen recibos, pedidos o códigos. Marca la casilla para incluirlos.",
  invalid_state: "La acción ya no se puede cambiar.",
  blocked_url: "Grust bloqueó esa dirección por seguridad.",
  secrets_unavailable: "El llavero del sistema no está disponible.",
  invalid_input: "Revisa los datos.",
  storage: "No se pudo guardar en este equipo.",
  internal: "Algo falló dentro de Grust.",
};

export function errorText(error: unknown): string {
  const code = (error as Partial<AppError> | null)?.code;
  return (code && ERRORS[code]) || ERRORS.internal;
}
