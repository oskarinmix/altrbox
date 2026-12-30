import type { Category, MessageRow } from "./api";
import { createMockBackend } from "./mockBackend";

const DAY = 86_400;

/** Address, name, category, subjects, emails, days between them and how many of each ten are unread. */
type Sender = [address: string, name: string, category: Category, subjects: string[], count: number, gap: number, unread: number];
const SENDERS: Sender[] = [
  ["deals@northshop.example", "Northshop", "promotions", ["Winter sale: up to 60% off", "Last chance: 2 for 1 today", "New arrivals picked for you"], 412, 0.8, 10],
  ["notify@circles.example", "Circles", "social", ["You have 5 new notifications", "Maya posted for the first time in a while", "People you may know"], 268, 1.1, 9],
  ["orders@northshop.example", "Northshop", "updates", ["Your order #20481 has shipped", "Receipt for your order #20481"], 46, 6, 2],
  ["digest@dailybrief.example", "Daily Brief", "updates", ["Your morning summary", "The week in five stories"], 231, 1, 7],
  ["alerts@firstbank.example", "First Bank", "updates", ["Your monthly statement is ready", "Security alert: new sign-in", "Card payment received"], 87, 3, 3],
  ["hello@wanderly.example", "Wanderly", "promotions", ["Weekend getaways from $49", "Your wishlist just dropped in price"], 154, 1.7, 10],
  ["service@unioncard.example", "Union Card", "updates", ["Payment due in 5 days", "You earned 320 points"], 58, 5, 4],
  ["team@taskloop.example", "Taskloop", "primary", ["Sprint review notes", "Dana mentioned you in Roadmap"], 73, 2, 1],
  ["list@rustweekly.example", "Rust Weekly", "forums", ["Issue 412: async closures in practice", "Issue 411: smaller binaries"], 52, 7, 5],
  ["maya.torres@gmail.com", "Maya Torres", "primary", ["Photos from the trip", "Re: dinner on Friday?"], 31, 4, 1],
  ["no-reply@fitpulse.example", "FitPulse", "promotions", ["Your weekly activity report", "We miss you! Come back for 30% off"], 119, 2, 10],
];

function messages(now: number): MessageRow[] {
  let id = 0;
  return SENDERS.flatMap(([address, name, , subjects, count, gap, unread], s) =>
    Array.from({ length: count }, (_, i): MessageRow => {
      const subject = subjects[i % subjects.length]!;
      return {
        id: ++id, accountId: i % 6 === 5 ? 2 : 1, address, name, subject,
        date: Math.floor(now - i * gap * DAY - (s + 1) * 1500), size: 18_000 + ((id * 7919) % 90_000),
        seen: (i * 7) % 10 >= unread, flagged: i % 40 === 3 && unread < 5, inInbox: i % 5 !== 4,
        transactional: /order|receipt|statement|payment/i.test(subject),
      };
    }),
  );
}

/** What `npm run dev` shows in a browser: made-up mail, no Rust and no network. */
export function createDemoBackend() {
  const categories = new Map(SENDERS.map(([address, , category]) => [address, category]));
  return createMockBackend({
    accounts: ["alex@gmail.com", "alex.work@gmail.com"].map((email, i) => ({
      id: i + 1, email, host: "imap.gmail.com", port: 993, status: "ok",
    })),
    messages: messages(Math.floor(Date.now() / 1000)),
    categoryOf: (address) => categories.get(address) ?? "primary",
    labels: ["Family", "Receipts", "Travel", "Work"],
  });
}
