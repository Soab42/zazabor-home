import { h } from "../../../ui/dom";
import { icon } from "../../../ui/icons";
import { errorText, walletApi, type Bill, type BudgetRow, type CategorySpend, type Earnings, type FdrDetail, type MonthTotals, type Plan, type SyncInfo, type Tx } from "../api";
import { syncedText } from "../devices";
import { ACCOUNT_KIND_ICON, accountOf, categoryName, categoryOf, fmt, type Ctx } from "../ctx";
import { addMonths, dayLabel, monthEnd, monthLabel, monthStart, shortDate, takaWords, todayKey } from "../format";
import { billName, billSheet, dueText, payBill } from "./bills";
import { earningsCard } from "./earnings";
import { personMove } from "./people";
import { chartCard, hbars, meter } from "../charts";
import { categoryGlyph, chip } from "../sheets";

/** Zazabor Wallet on a phone gets its own Home (the same data, laid out for a thumb). */
const PHONE = document.documentElement.classList.contains("phone");

/** Two small painted rickshaw flowers for the corner of the phone's total card. */
const FLOWERS = (() => {
  const flower = (x: number, y: number, r: number, color: string) =>
    `<g transform="translate(${x} ${y}) scale(${r})">${[0, 60, 120, 180, 240, 300].map((a) => `<ellipse cx="0" cy="-6" rx="3" ry="5" fill="${color}" transform="rotate(${a})"/>`).join("")}<circle r="3" fill="var(--neon-yellow)"/></g>`;
  return `<svg viewBox="0 0 60 44" width="60" height="44" aria-hidden="true">${flower(44, 14, 1.05, "var(--neon-pink)")}${flower(20, 28, 0.72, "var(--neon-teal)")}</svg>`;
})();

/** Whole days from "YYYY-MM-DD" `a` to `b`. */
function daysBetween(a: string, b: string): number {
  const at = (k: string) => { const [y, m, d] = k.split("-").map(Number); return Date.UTC(y, m - 1, d); };
  return Math.round((at(b) - at(a)) / 86_400_000);
}

/** "today", "in 19 days", "3 days late". */
function whenText(today: string, date: string): string {
  const n = daysBetween(today, date);
  if (n === 0) return "today";
  if (n === 1) return "tomorrow";
  if (n > 0) return `in ${n} days`;
  return `${-n} day${n === -1 ? "" : "s"} late`;
}

/** The date `n` days after "YYYY-MM-DD". */
function addDays(key: string, n: number): string {
  const [y, m, d] = key.split("-").map(Number);
  const at = new Date(y, m - 1, d + n);
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
}

/** A signed change against last month, coloured by whether that direction is good. */
function delta(now: number, before: number, upIsGood: boolean, format: (v: number) => string): HTMLElement | null {
  if (!before && !now) return null;
  const diff = now - before;
  if (!diff) return h("span", { class: "wl-delta" }, "Same as last month");
  const good = diff > 0 === upIsGood;
  return h("span", { class: `wl-delta ${good ? "good" : "bad"}` }, icon(diff > 0 ? "trendUp" : "trendDown", 13), `${format(Math.abs(diff))} ${diff > 0 ? "more" : "less"} than last month`);
}

/**
 * The month at a glance: the total balance (the one big number), the month's income, spending
 * and what was kept, spending by category, the budgets closest to their limit, the accounts and
 * the latest transactions.
 */
/** The note's guilloché: waving hairlines across it, drawn once. */
let noteSvg = "";
function noteLines(): string {
  if (noteSvg) return noteSvg;
  const lines: string[] = [];
  for (let k = 0; k < 16; k++) {
    const pts: string[] = [];
    for (let x = 0; x <= 720; x += 8) {
      const y = 8 + k * 15 + 4 * Math.sin(x / 41 + k * 0.9) + 2.5 * Math.sin(x / 13 + k * 2.1);
      pts.push(`${x},${y.toFixed(1)}`);
    }
    lines.push(`<polyline points="${pts.join(" ")}"/>`);
  }
  noteSvg = `<svg class="wl-note-lines" viewBox="0 0 720 240" preserveAspectRatio="none"><g fill="none" stroke="#bfe0bb" stroke-opacity="0.2" stroke-width="0.7">${lines.join("")}</g></svg>`;
  return noteSvg;
}

export function overviewView(ctx: Ctx) {
  let months: MonthTotals[] = [];
  let spend: CategorySpend[] = [];
  let budgets: BudgetRow[] = [];
  let recent: Tx[] = [];
  let bills: Bill[] = [];
  let earnings: Earnings | null = null;
  let plans: Plan[] = [];
  let fdrs: FdrDetail[] = [];
  let sync: SyncInfo | null = null;
  /** The phone: what was spent today, and a loan's or DPS's instalment before its last change. */
  let spentToday = 0;
  const wasPayment = new Map<string, number>();
  const el = h("div", { class: "wl-view wl-overview" });

  async function load() {
    const month = ctx.month();
    el.classList.add("refreshing");
    try {
      [months, spend, budgets, recent] = await Promise.all([
        walletApi.months(month, 2),
        walletApi.byCategory(monthStart(month), monthEnd(month)),
        walletApi.budgets(month),
        walletApi.list({ limit: 8 }).then((p) => p.items.filter((t) => !(t.kind === "transfer" && t.amountMinor > 0))),
      ]);
      [bills, earnings] = await Promise.all([walletApi.bills(todayKey()), walletApi.earnings(month).catch(() => null)]);
      {
        [plans, fdrs, sync] = await Promise.all([
          walletApi.plans(todayKey()).catch(() => []),
          walletApi.fdrs(todayKey()).catch(() => []),
          walletApi.syncInfo().catch(() => null),
        ]);
        spentToday = (await walletApi.byCategory(todayKey(), todayKey()).catch(() => [])).reduce((t, c) => t + c.spentMinor, 0);
        await loadWasPayments();
      }
    } catch (err) {
      ctx.toast(errorText(err));
    }
    el.classList.remove("refreshing");
    draw();
  }

  function draw() {
    const s = ctx.state();
    const month = ctx.month();
    const now = months[1] ?? { month, incomeMinor: 0, spendingMinor: 0, netWorthMinor: 0 };
    const before = months[0] ?? { month: addMonths(month, -1), incomeMinor: 0, spendingMinor: 0, netWorthMinor: 0 };
    const live = s.accounts.filter((a) => !a.archived);
    const balance = live.filter((a) => a.inTotal).reduce((t, a) => t + (a.balanceBaseMinor ?? 0), 0);
    const money = (v: number) => fmt(ctx, v);
    const kept = now.incomeMinor - now.spendingMinor;
    const rate = now.incomeMinor > 0 && !ctx.hidden() ? Math.round((kept / now.incomeMinor) * 100) : null;

    const hero = h("section", { class: "wl-card wl-hero-card" },
      h("span", { class: "wl-stat-label" }, "Total balance"),
      h("strong", { class: "wl-hero" }, fmt(ctx, balance, undefined, { hidden: ctx.totalHidden() })),
      h("span", { class: "wl-card-sub" }, `Across ${live.filter((a) => a.inTotal).length} account${live.filter((a) => a.inTotal).length === 1 ? "" : "s"}, in ${s.base}`));
    const tile = (label: string, value: string, d: HTMLElement | null, extra: string | null = null) =>
      h("section", { class: "wl-card wl-tile" }, h("span", { class: "wl-stat-label" }, label), h("strong", { class: "wl-stat-value" }, value), d, extra ? h("span", { class: "wl-card-sub" }, extra) : null);
    const tiles = h("div", { class: "wl-tiles" },
      tile(`Income in ${monthLabel(month, false)}`, money(now.incomeMinor), delta(now.incomeMinor, before.incomeMinor, true, money)),
      tile("Spending", money(now.spendingMinor), delta(now.spendingMinor, before.spendingMinor, false, money)),
      tile("Kept", fmt(ctx, kept, undefined, { signed: true }), delta(kept, before.incomeMinor - before.spendingMinor, true, money), rate != null ? `${rate}% of income` : null));

    const top = spend.slice(0, 6);
    const spendCard = chartCard("Spending by category", monthLabel(month), hbars(top.map((c) => {
      const cat = categoryOf(ctx, c.categoryId);
      return {
        label: cat?.name ?? "Uncategorised", value: c.spentMinor, text: money(c.spentMinor), glyph: categoryGlyph(cat?.icon), chipColor: cat?.color,
        detail: c.children.map((k) => ({ label: categoryName(ctx, k.categoryId), text: money(k.spentMinor) })),
        onClick: () => ctx.go("transactions", { categoryId: c.categoryId, from: monthStart(month), to: monthEnd(month) }),
      };
    })), { head: ["Category", "Spent"], rows: top.map((c) => [categoryName(ctx, c.categoryId), money(c.spentMinor)]) },
    spend.length > 6 ? h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("reports") }, "All") : null);

    // A budget that rolls over counts what came from last month too.
    const limit = (b: BudgetRow) => (b.budgetMinor ?? 0) + b.carryMinor;
    const withBudget = budgets.filter((b) => b.budgetMinor != null && !categoryOf(ctx, b.categoryId)?.parentId)
      .sort((a, b) => b.spentMinor / Math.max(1, limit(b)) - a.spentMinor / Math.max(1, limit(a))).slice(0, 5);
    const budgetCard = h("section", { class: "wl-card" },
      h("header", { class: "wl-card-head" }, h("div", null, h("h3", null, "Budgets"), h("p", { class: "wl-card-sub" }, "Closest to the limit first")), h("span", { class: "spacer" }),
        h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("budgets") }, withBudget.length ? "All" : "Set up")),
      withBudget.length
        ? h("div", { class: "wl-mini-budgets" }, ...withBudget.map((b) => {
          const cat = categoryOf(ctx, b.categoryId);
          const ratio = limit(b) ? b.spentMinor / limit(b) : 2;
          return h("div", { class: "wl-mini-budget" },
            h("div", { class: "wl-budget-line" }, chip(categoryGlyph(cat?.icon), cat?.color ?? "gray", 22), h("span", { class: "wl-mini-name" }, cat?.name ?? ""), h("span", { class: "spacer" }),
              ratio > 1
                ? h("span", { class: "wl-mini-amount over" }, icon("info", 12), `${money(b.spentMinor - limit(b))} over`)
                : h("span", { class: "wl-mini-amount" }, `${money(b.spentMinor)} of ${money(limit(b))}`)),
            meter(ratio));
        }))
        : h("p", { class: "wl-chart-empty" }, "No budgets for this month. Give a category a monthly limit to see how it's going."));

    const accountsCard = h("section", { class: "wl-card" },
      h("header", { class: "wl-card-head" }, h("h3", null, "Accounts"), h("span", { class: "spacer" }), h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("accounts") }, "All")),
      h("div", { class: "wl-mini-accounts" }, ...live.map((a) => h("button", { class: "wl-mini-account", type: "button", onclick: () => ctx.go("transactions", { accountId: a.id }) },
        h("span", { class: `wl-chip wl-c-${a.color}`, style: { width: "26px", height: "26px" } }, icon(ACCOUNT_KIND_ICON[a.kind], 14)),
        h("span", { class: "wl-mini-name" }, a.name), h("span", { class: "spacer" }),
        h("span", { class: `wl-mini-amount${a.balanceMinor < 0 ? " negative" : ""}` }, fmt(ctx, a.balanceMinor, a.currency))))));

    const recentCard = h("section", { class: "wl-card wl-recent" },
      h("header", { class: "wl-card-head" }, h("h3", null, "Latest"), h("span", { class: "spacer" }), h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("transactions") }, "All")),
      recent.length
        ? h("div", { class: "wl-mini-txs" }, ...recent.map((t) => {
          const cat = categoryOf(ctx, t.categoryId);
          const transfer = t.kind === "transfer";
          const label = transfer ? `${accountOf(ctx, t.accountId)?.name ?? ""} → ${accountOf(ctx, t.counterAccountId)?.name ?? ""}` : t.payee || categoryName(ctx, t.categoryId);
          return h("button", { class: "wl-mini-tx", type: "button", onclick: () => ctx.openTx(t) },
            transfer ? chip("transfer", "gray", 26) : chip(categoryGlyph(cat?.icon), cat?.color ?? "gray", 26),
            h("span", { class: "wl-mini-text" }, h("span", { class: "wl-mini-name" }, label), h("span", { class: "wl-card-sub" }, dayLabel(t.date) === "Today" || dayLabel(t.date) === "Yesterday" ? dayLabel(t.date) : shortDate(t.date))),
            h("span", { class: "spacer" }),
            h("span", { class: `wl-mini-amount ${t.kind === "income" ? "in" : ""}` }, transfer ? fmt(ctx, -t.amountMinor, t.currency) : fmt(ctx, t.amountMinor, t.currency, { signed: true })));
        }))
        : h("p", { class: "wl-chart-empty" }, "Nothing yet. Try Quick add above: “250 lunch bkash”."));

    // Bills due within two weeks, and reminders still unpaid.
    const today = todayKey();
    const horizon = addDays(today, 14);
    const due = bills.filter((b) => b.nextDate && !b.paused && b.nextDate <= horizon && (b.nextDate >= today || b.overdue > 0)).slice(0, 6);
    const billsCard = h("section", { class: "wl-card" },
      h("header", { class: "wl-card-head" }, h("div", null, h("h3", null, "Coming up"), h("p", { class: "wl-card-sub" }, "Bills in the next two weeks")), h("span", { class: "spacer" }),
        h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("bills") }, bills.length ? "All" : "Add")),
      due.length
        ? h("div", { class: "wl-mini-txs" }, ...due.map((b) => {
          const cat = categoryOf(ctx, b.categoryId);
          const late = b.nextDate! < today;
          return h("div", { class: "wl-mini-tx wl-mini-bill" },
            b.kind === "transfer" ? chip("transfer", "blue", 26) : chip(categoryGlyph(cat?.icon ?? "repeat"), cat?.color ?? "gray", 26),
            h("button", { class: "wl-mini-text text-btn", type: "button", onclick: () => billSheet(ctx, b) }, h("span", { class: "wl-mini-name" }, billName(ctx, b)), h("span", { class: `wl-card-sub${late ? " wl-late" : ""}` }, dueText(b))),
            h("span", { class: "spacer" }),
            h("span", { class: `wl-mini-amount ${b.kind === "income" ? "in" : ""}` }, b.kind === "transfer" ? (b.amountMode === "statement" ? "Statement" : fmt(ctx, b.amountMinor, b.currency)) : fmt(ctx, b.kind === "income" ? b.amountMinor : -b.amountMinor, b.currency, { signed: true })),
            !b.autoPost ? h("button", { class: `btn small${late ? " primary" : ""}`, type: "button", title: b.kind === "income" ? "Mark as received" : "Mark as paid", onclick: () => void payBill(ctx, b) }, icon("check", 13)) : null);
        }))
        : h("p", { class: "wl-chart-empty" }, bills.length ? "Nothing due in the next two weeks." : "Add rent, bills and subscriptions to see what's coming."));
    const earn = earnings && (earnings.rows.length || earnings.rates.length) ? earningsCard(ctx, month, earnings) : null;

    if (PHONE) {
      el.replaceChildren(phoneHero(balance, live.filter((a) => a.inTotal).length), ...phoneNextDue(), ...phoneAccounts(), ...phonePeople(), phoneMonth(now, kept, rate), billsCard, budgetCard, spendCard, ...(earn ? [earn] : []), recentCard);
      return;
    }
    // The computer: Rickshaw Neon's grid. The total and what's due next on top; under them three
    // columns, each its own stack so a long one doesn't push the others' cards down: the accounts;
    // this month (totals, where it went, budgets); the latest days, bills and earnings.
    void hero; void tiles; void accountsCard; void recentCard;
    const nextDue = phoneNextDue();
    el.replaceChildren(h("div", { class: "wl-desk-home" },
      h("div", { class: "wl-desk-hero" }, deskNote(balance, live.filter((a) => a.inTotal).length)),
      h("div", { class: "wl-desk-due" }, ...(nextDue.length ? nextDue : [phoneHead("Next due", "Plans", () => ctx.go("plans")), h("p", { class: "wl-card wl-chart-empty" }, "Nothing due: no loan, DPS, FDR or bill is coming up.")]), ...phonePeople()),
      h("div", { class: "wl-desk-col" }, deskAccounts()),
      h("div", { class: "wl-desk-col wl-desk-month" }, phoneMonth(now, kept, rate), spendCard, budgetCard),
      h("div", { class: "wl-desk-col" }, deskLatest(), billsCard, ...(earn ? [earn] : []))));
  }

  // ---- the phone's Home

  /** A heading above a group on the phone's Home, with a link to where the rest is. */
  function phoneHead(title: string, link: string, go: () => void): HTMLElement {
    return h("header", { class: "wl-ph-head" }, h("h3", null, title), h("button", { class: "text-btn", type: "button", onclick: go }, link));
  }

  /** The total on its glass card, written out in words too, with how sync with the computer stands. */
  function phoneHero(balance: number, count: number): HTMLElement {
    // The phone names the computer it syncs with; the computer names the phone.
    const desktops = sync?.peers.filter((p) => p.kind === (PHONE ? "desktop" : "phone")) ?? [];
    const last = desktops.reduce((best, p) => (p.lastSync > best.lastSync ? p : best), desktops[0] ?? { name: "", lastSync: 0 });
    const synced = desktops.length > 0 && last.lastSync > 0;
    const line = !desktops.length ? (PHONE ? "Not syncing with a computer" : "Not syncing with a phone") : synced ? `Synced with ${last.name} · ${syncedText(last.lastSync).replace(/^Synced /, "")}` : `Not synced with ${last.name} yet`;
    const flowers = h("span", { class: "wl-neon-flowers" });
    flowers.innerHTML = FLOWERS;
    const tap = PHONE ? "Tap" : "Click";
    const words = ctx.hidden() ? `Amounts are hidden. ${tap} the eye to show them.` : ctx.totalHidden() ? `The total is hidden. ${tap} the eye to show it.` : ctx.state().base === "BDT" ? takaWords(balance) : "";
    return h("section", { class: "wl-card wl-neon-hero" },
      flowers,
      h("span", { class: "wl-stat-label" }, `Total in ${count === 1 ? "1 account" : `all ${count} accounts`}`),
      h("strong", { class: "wl-hero" }, fmt(ctx, balance, undefined, { hidden: ctx.totalHidden() })),
      words ? h("span", { class: "wl-neon-words" }, words) : null,
      h("span", { class: `wl-neon-sync${synced ? "" : " off"}` }, icon(synced ? "check" : "info", 13), line));
  }

  /**
   * The computer's total, as the face of a Taka note: guilloché lines, microprint, a security
   * thread and a brass seal (all decoration, hidden from screen readers), a serial number made of
   * today's date and the account count, the total, and the total in words.
   */
  function deskNote(balance: number, count: number): HTMLElement {
    const phones = sync?.peers.filter((p) => p.kind === "phone") ?? [];
    const last = phones.reduce((best, p) => (p.lastSync > best.lastSync ? p : best), phones[0] ?? { name: "", lastSync: 0 });
    const synced = phones.length > 0 && last.lastSync > 0;
    const line = !phones.length ? "Not syncing with a phone" : synced ? `Synced with ${last.name} · ${syncedText(last.lastSync).replace(/^Synced /, "")}` : `Not synced with ${last.name} yet`;
    const hidden = ctx.totalHidden();
    const words = ctx.hidden() ? "Amounts are hidden. Click the eye to show them." : hidden ? "The total is hidden. Click the eye to show it." : ctx.state().base === "BDT" ? takaWords(balance) : "";
    const today = todayKey();
    const serial = `Nº ${today.slice(8, 10)}·${today.slice(5, 7)}·${today.slice(2, 4)}`;
    const art = h("div", { class: "wl-note-art", "aria-hidden": "true" });
    art.innerHTML = noteLines() + `<div class="wl-note-micro top">${"ZAZABOR WALLET · ".repeat(24)}</div><div class="wl-note-micro bottom">${"ZAZABOR WALLET · ".repeat(24)}</div><div class="wl-note-thread"></div><div class="wl-note-seal">৳</div>`;
    return h("section", { class: "wl-note" },
      art,
      h("div", { class: "wl-note-face" },
        h("span", { class: "wl-note-serial" }, serial, h("span", null, `${count} ${count === 1 ? "ACCOUNT" : "ACCOUNTS"}`)),
        h("span", { class: "wl-note-label" }, "Total in all accounts"),
        h("strong", { class: "wl-hero" }, fmt(ctx, balance, undefined, { hidden })),
        words ? h("span", { class: "wl-note-words" }, words) : null,
        h("span", { class: `wl-note-sync${synced ? "" : " off"}` }, icon(synced ? "check" : "info", 13), line)));
  }

  /** For each loan and DPS whose instalment changed, what it was before (from its table). */
  async function loadWasPayments() {
    wasPayment.clear();
    const today = todayKey();
    await Promise.all(plans.filter((p) => p.nextDate && p.changes.some((c) => c.fromDate <= today)).map(async (p) => {
      const since = p.changes.filter((c) => c.fromDate <= today).map((c) => c.fromDate).sort().at(-1)!;
      const rows = (await walletApi.plan(p.id, today).catch(() => null))?.rows ?? [];
      // The last instalment due before the latest change took effect.
      const before = rows.filter((r) => r.no != null && r.kind !== "missed" && r.date < since).at(-1);
      if (before && before.paymentMinor !== p.paymentMinor) wasPayment.set(p.id, before.paymentMinor);
    }));
  }

  /** "Rate cut to 11.5% from 8 Dec", for the latest change already in effect. */
  function rateNote(p: Plan, today: string): string {
    const done = p.changes.filter((c) => c.rateBp != null && c.fromDate <= today).sort((a, b) => a.fromDate.localeCompare(b.fromDate));
    const last = done.at(-1);
    if (!last || last.rateBp == null) return "";
    const before = done.length > 1 ? done[done.length - 2].rateBp ?? p.rateBp : p.rateBp;
    const pct = (bp: number) => `${(bp / 100).toFixed(2).replace(/\.?0+$/, "")}%`;
    const verb = last.rateBp < before ? "cut" : last.rateBp > before ? "raised" : "set";
    return `Rate ${verb} to ${pct(last.rateBp)} from ${shortDate(last.fromDate)}`;
  }

  /** The next loan instalment, DPS deposit, FDR interest or bill, whichever comes first. */
  function phoneNextDue(): HTMLElement[] {
    const today = todayKey();
    type Due = { date: string; name: string; sub: string; amount: number; was: number | null; currency: string; note: string; open: () => void; late: boolean };
    const dues: Due[] = [];
    for (const p of plans) {
      if (!p.nextDate) continue;
      const what = p.kind === "loan" ? "instalment" : "deposit";
      dues.push({
        date: p.nextDate, name: p.name, sub: p.nextNo ? `${what[0].toUpperCase()}${what.slice(1)} ${p.nextNo} of ${p.installments}` : "",
        amount: p.paymentMinor, was: wasPayment.get(p.id) ?? null, currency: p.currency, note: rateNote(p, today),
        open: () => ctx.go("plans", { accountId: p.accountId }), late: p.overdue > 0,
      });
    }
    for (const { fdr } of fdrs) {
      if (!fdr.nextDate || fdr.matured) continue;
      dues.push({ date: fdr.nextDate, name: fdr.name, sub: "Interest, after tax", amount: fdr.nextNetMinor ?? 0, was: null, currency: fdr.currency, note: "", open: () => ctx.go("plans", { accountId: fdr.accountId }), late: fdr.overdue > 0 });
    }
    for (const b of bills) {
      if (!b.nextDate || b.paused || b.kind === "income") continue;
      dues.push({ date: b.nextDate, name: billName(ctx, b), sub: "Bill", amount: b.amountMinor, was: null, currency: b.currency, note: b.autoPost ? "Pays itself" : "", open: () => billSheet(ctx, b), late: b.nextDate < today || b.overdue > 0 });
    }
    dues.sort((a, b) => Number(b.late) - Number(a.late) || a.date.localeCompare(b.date));
    const next = dues[0];
    if (!next) return [];
    const days = daysBetween(today, next.date);
    // The badge: days to go, "today", or days late.
    const badge = h("span", { class: "wl-neon-days", "aria-hidden": "true" },
      h("strong", null, days === 0 ? "!" : String(Math.abs(days))),
      h("span", null, days === 0 ? "today" : days < 0 ? "late" : days === 1 ? "day" : "days"));
    return [
      phoneHead("Next due", "Plans", () => ctx.go("plans")),
      h("button", { class: `wl-card wl-neon-due${next.late ? " late" : ""}`, type: "button", onclick: next.open, "aria-label": `${next.name}, ${fmt(ctx, next.amount, next.currency)}, ${shortDate(next.date)}, ${whenText(today, next.date)}` },
        badge,
        h("span", { class: "wl-neon-due-text" },
          h("strong", null, next.name),
          h("span", { class: "wl-card-sub" }, [next.sub, shortDate(next.date)].filter(Boolean).join(" · ")),
          next.note ? h("span", { class: "wl-neon-due-note" }, next.note) : null),
        h("span", { class: "wl-neon-due-amount" },
          h("strong", null, fmt(ctx, next.amount, next.currency)),
          next.was != null ? h("span", { class: "wl-neon-was" }, "was ", h("s", null, fmt(ctx, next.was, next.currency))) : null)),
    ];
  }

  /** The accounts as glass tiles, each edged in its own colour; a tap shows its transactions. */
  function phoneAccounts(): HTMLElement[] {
    // People show in their own cards below (who owes whom), not as accounts.
    const live = ctx.state().accounts.filter((a) => !a.archived && a.kind !== "person");
    if (!live.length) {
      return [phoneHead("Accounts", "Add", () => ctx.go("accounts")),
        h("p", { class: "wl-card wl-chart-empty" }, "No accounts yet. Add your cash, bank and bKash to start.")];
    }
    return [
      phoneHead("Accounts", "All", () => ctx.go("accounts")),
      h("div", { class: "wl-neon-tiles" }, ...live.map((a) => {
        const owed = a.kind === "loan";
        return h("button", { class: `wl-neon-tile wl-c-${a.color}${a.balanceMinor < 0 && !owed ? " negative" : ""}`, type: "button", onclick: () => ctx.go("transactions", { accountId: a.id }) },
          h("span", { class: "wl-neon-tile-name" }, a.name),
          h("strong", null, fmt(ctx, owed ? Math.abs(a.balanceMinor) : a.balanceMinor, a.currency)),
          owed ? h("span", { class: "wl-card-sub" }, "Still owed") : null);
      })),
    ];
  }

  /** Who owes you and whom you owe, the two largest, with the step that settles each. */
  function phonePeople(): HTMLElement[] {
    const people = ctx.state().accounts.filter((a) => a.kind === "person" && !a.archived && a.balanceMinor !== 0)
      .sort((a, b) => Math.abs(b.balanceMinor) - Math.abs(a.balanceMinor)).slice(0, 2);
    if (!people.length) return [];
    return [h("div", { class: "wl-neon-people" }, ...people.map((p) => {
      const owes = p.balanceMinor > 0;
      return h("section", { class: `wl-card wl-neon-person${owes ? " in" : " out"}` },
        h("button", { class: "wl-neon-person-text", type: "button", onclick: () => ctx.go("transactions", { accountId: p.id }) },
          h("span", { class: "wl-card-sub" }, owes ? `${p.name} owes you` : `You owe ${p.name}`),
          h("strong", null, fmt(ctx, Math.abs(p.balanceMinor), p.currency))),
        h("button", { class: "text-btn", type: "button", onclick: () => personMove(ctx, p, owes ? "back" : "repay") }, "Settle up"));
    }))];
  }

  /** Today's spending, then the month so far: in, out, and what was kept. */
  function phoneMonth(now: MonthTotals, kept: number, rate: number | null): HTMLElement {
    const money = (v: number) => fmt(ctx, v);
    // The bar is what came in: the part that went out, then the part kept.
    const split = now.incomeMinor > 0 ? Math.min(100, Math.round((now.spendingMinor / now.incomeMinor) * 100)) : 100;
    const total = now.incomeMinor + now.spendingMinor;
    const cell = (label: string, value: string, tone: string) => h("div", { class: `wl-neon-cell ${tone}` }, h("span", { class: "wl-card-sub" }, label), h("strong", null, value));
    return h("section", { class: "wl-card wl-neon-month" },
      h("div", { class: "wl-neon-today" }, h("span", null, "Spent today"), h("strong", null, money(spentToday))),
      h("h3", null, `${monthLabel(ctx.month(), false)} so far`),
      h("div", { class: "wl-neon-cells" }, cell("In", money(now.incomeMinor), "in"), cell("Out", money(now.spendingMinor), "out"), cell("Kept", fmt(ctx, kept, undefined, { signed: kept < 0 }), kept < 0 ? "out" : "kept")),
      total ? h("div", { class: "wl-neon-split", "aria-hidden": "true" }, h("span", { class: "out", style: { flexBasis: `${split}%` } }), split < 100 ? h("span", { class: "in", style: { flexBasis: `${100 - split}%` } }) : null) : null,
      rate != null ? h("p", { class: "wl-card-sub" }, kept >= 0 ? `You kept ${rate}% of what came in.` : "More went out than came in.") : null);
  }

  // ---- the computer's Home

  /** The accounts as one card, grouped by kind, a name tag and the balance on each row. */
  function deskAccounts(): HTMLElement {
    const live = ctx.state().accounts.filter((a) => !a.archived && a.kind !== "person");
    const groups: [string, string[]][] = [["Cash & bank", ["cash", "bank", "savings"]], ["Mobile wallets", ["mobile_wallet"]], ["Cards & plans", ["card", "dps", "fdr", "loan"]]];
    const tag = (a: typeof live[number]) => ({ cash: "Cash", card: "Card", dps: "DPS", fdr: "FDR", loan: "Loan" } as Record<string, string>)[a.kind] ?? (a.name.trim().split(/\s+/)[0] ?? "").slice(0, 6);
    const rows = groups.flatMap(([label, kinds]) => {
      const list = live.filter((a) => kinds.includes(a.kind));
      return list.length ? [h("div", { class: "wl-desk-group" }, label), ...list.map((a) => {
        const plan = a.kind === "dps" || a.kind === "loan" || a.kind === "fdr";
        const owed = a.kind === "loan";
        return h("button", { class: `wl-desk-acc wl-c-${a.color}`, type: "button", onclick: () => plan ? ctx.go("plans", { accountId: a.id }) : ctx.go("transactions", { accountId: a.id }) },
          h("span", { class: "wl-neon-tag" }, tag(a)),
          h("span", { class: "wl-desk-acc-name" }, a.name, owed || !a.inTotal ? h("small", null, owed ? `Still owed${a.inTotal ? "" : " · not in total"}` : "Not in total") : null),
          h("span", { class: `wl-desk-acc-amount${owed ? " owed" : a.balanceMinor < 0 ? " negative" : ""}` }, fmt(ctx, owed ? Math.abs(a.balanceMinor) : a.balanceMinor, a.currency)));
      })] : [];
    });
    return h("section", { class: "wl-card wl-desk-accounts" },
      h("header", { class: "wl-card-head" }, h("h3", null, "Accounts"), h("span", { class: "spacer" }), h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("accounts") }, live.length ? "All" : "Add")),
      rows.length ? h("div", { class: "wl-desk-acc-list" }, ...rows) : h("p", { class: "wl-chart-empty" }, "No accounts yet. Add your cash, bank and bKash to start."));
  }

  /** The latest transactions, a heading for each day with what the day came to. */
  function deskLatest(): HTMLElement {
    const days: HTMLElement[] = [];
    let i = 0;
    while (i < recent.length) {
      const date = recent[i].date;
      const day: Tx[] = [];
      while (i < recent.length && recent[i].date === date) day.push(recent[i++]);
      const net = day.filter((t) => t.kind !== "transfer").reduce((sum, t) => sum + t.baseMinor, 0);
      const label = dayLabel(date);
      days.push(h("div", { class: "wl-day-head" }, h("span", null, label === "Today" || label === "Yesterday" ? `${label} · ${shortDate(date)}` : label),
        net ? h("span", { class: `wl-day-net ${net > 0 ? "in" : "out"}` }, fmt(ctx, net, undefined, { signed: true })) : null));
      for (const t of day) {
        const cat = categoryOf(ctx, t.categoryId);
        const transfer = t.kind === "transfer";
        const label = transfer ? `${accountOf(ctx, t.accountId)?.name ?? ""} → ${accountOf(ctx, t.counterAccountId)?.name ?? ""}` : t.payee || categoryName(ctx, t.categoryId);
        const sub = transfer ? t.note : [t.payee ? categoryName(ctx, t.categoryId, true) : null, accountOf(ctx, t.accountId)?.name].filter(Boolean).join(" · ");
        days.push(h("button", { class: "wl-mini-tx", type: "button", onclick: () => ctx.openTx(t) },
          transfer ? chip("transfer", "gray", 30) : chip(categoryGlyph(cat?.icon), cat?.color ?? "gray", 30),
          h("span", { class: "wl-mini-text" }, h("span", { class: "wl-mini-name" }, label), sub ? h("span", { class: "wl-card-sub" }, sub) : null),
          h("span", { class: "spacer" }),
          h("span", { class: `wl-mini-amount ${t.kind === "income" ? "in" : transfer ? "" : "out"}` }, transfer ? fmt(ctx, -t.amountMinor, t.currency) : fmt(ctx, t.amountMinor, t.currency, { signed: true }))));
      }
    }
    return h("section", { class: "wl-card wl-desk-latest" },
      h("header", { class: "wl-card-head" }, h("h3", null, "Latest"), h("span", { class: "spacer" }), h("button", { class: "text-btn", type: "button", onclick: () => ctx.go("transactions") }, "Activity")),
      days.length ? h("div", { class: "wl-desk-days" }, ...days) : h("p", { class: "wl-chart-empty" }, "Nothing yet. Try Quick add above: “250 lunch bkash”."));
  }

  return { id: "overview" as const, title: "Overview", el, usesMonth: true, load };
}
