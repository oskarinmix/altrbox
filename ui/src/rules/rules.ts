import type { Rule, RuleDraft } from "../lib/api";
import { formatCount } from "../lib/format";
import { t } from "../lib/locale.svelte";

/** Dominios en los que escribe cualquiera: enteros no pueden ir a la papelera. Núcleo: `sender.rs`. */
const PERSONAL = new Set(
  ("gmail.com googlemail.com outlook.com outlook.es hotmail.com hotmail.es live.com msn.com yahoo.com yahoo.es " +
    "ymail.com icloud.com me.com mac.com aol.com proton.me protonmail.com gmx.com gmx.net gmx.es mail.com zoho.com fastmail.com " +
    "hey.com tutanota.com yandex.com qq.com 163.com").split(" "),
);

/** Uno por línea, o separados por comas, puntos y coma o espacios. Sin repetidos. */
export const parseSenders = (text: string): string[] => [...new Set(text.toLowerCase().split(/[\s,;]+/).filter(Boolean))];

/** Solo para señalar cuál falla: quien decide si vale es el backend. */
export const suspicious = (senders: string[]): string[] =>
  senders.filter((raw) => {
    const bare = raw.replace(/^https?:\/\//, "").replace(/^[*@.<]+/, "").replace(/>$/, "").split(/[/?#]/)[0]!;
    return !/^([^\s@<>]+@)?[^\s@<>.]+(\.[^\s@<>.]+)+\.?$/.test(bare);
  });

export const personalDomains = (senders: string[]): string[] =>
  senders.map((sender) => sender.replace(/^@/, "")).filter((sender) => PERSONAL.has(sender));

/** Las direcciones cuyo dominio se puede usar entero pasan a ser ese dominio. */
export const wholeDomains = (senders: string[]): string[] => [
  ...new Set(
    senders.map((sender) => {
      const domain = sender.split("@")[1];
      return domain && !PERSONAL.has(domain) ? domain : sender;
    }),
  ),
];

/** Bloquear es esto: a la papelera todo lo de unos remitentes. */
export const isBlock = (rule: RuleDraft): boolean =>
  rule.action.type === "trash" && rule.senders.length > 0 && rule.search === null;

export const emails = (n: number): string => `${formatCount(n)} ${n === 1 ? t("email", "correo") : t("emails", "correos")}`;

function who(senders: string[], shown: number): string {
  const more = senders.length - shown;
  const names = senders.slice(0, shown).join(", ");
  return more > 0 ? `${names} ${t(`and ${formatCount(more)} more`, `y ${formatCount(more)} más`)}` : names;
}

const list = (parts: string[]): string =>
  parts.length < 2 ? (parts[0] ?? "") : `${parts.slice(0, -1).join(", ")} ${t("and", "y")} ${parts.at(-1)}`;

function action({ action }: RuleDraft): string {
  if (action.type === "trash")
    return action.keepTransactional
      ? t("move to trash, keeping receipts", "a la papelera, conservando recibos")
      : t("move to trash", "a la papelera");
  return list([
    ...(action.label ? [t(`label “${action.label}”`, `etiquetar «${action.label}»`)] : []),
    ...(action.archive ? [t("archive", "archivar")] : []),
    ...(action.markSeen ? [t("mark as opened", "marcar como abiertos")] : []),
  ]);
}

/** Qué hace una regla, en una frase. */
export function ruleSentence(rule: Rule | RuleDraft): string {
  if (isBlock(rule))
    return t(`Blocked: ${who(rule.senders, 3)} (new emails go to trash)`, `Bloqueado: ${who(rule.senders, 3)} (lo nuevo va a la papelera)`);
  const { senders, search } = rule;
  const text = !search
    ? ""
    : search.exclude
      ? t(`without “${search.text}”`, `sin «${search.text}»`)
      : t(`with “${search.text}”`, `con «${search.text}»`);
  const from = senders.length
    ? t(`From ${who(senders, 3)}${text && `, ${text}`}`, `De ${who(senders, 3)}${text && `, ${text}`}`)
    : t(`Emails ${text}`, `Correos ${text}`);
  return `${from}: ${action(rule)}.`;
}

/** Para elegirla en una lista: lo que hace y con quién. */
export const ruleName = (rule: Rule): string => {
  const what = action(rule);
  return `${what.charAt(0).toUpperCase()}${what.slice(1)} · ${who(rule.senders, 2)}`;
};
