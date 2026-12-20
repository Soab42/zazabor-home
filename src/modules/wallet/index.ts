import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppModule, ModuleFactory } from "../../shell/module";
import { h } from "../../ui/dom";
import { icon, type IconName } from "../../ui/icons";
import { openMenu } from "../../ui/menu";
import "../files/ops/ops.css";
import { showToast } from "../files/ops/toast";
import "../time/time-module.css";
import { errorText, onWalletChanged, walletApi, type WalletState } from "./api";
import { hideTip } from "./charts";
import { createCalculator } from "./calculator";
import { desktopSync } from "./devices";
import { ACCOUNT_KIND_ICON, fmt, type Ctx, type ViewId } from "./ctx";
import { addMonths, monthLabel, setCurrencies, thisMonth } from "./format";
import { quickAdd } from "./quickadd";
import { detailsLine, txSheet } from "./sheets";
import { accountsView } from "./views/accounts";
import { billsView } from "./views/bills";
import { budgetsView } from "./views/budgets";
import { importView } from "./views/importer";
import { overviewView } from "./views/overview";
import { plansView } from "./views/plans";
import { peopleView } from "./views/people";
import { reportsView } from "./views/reports";
import { transactionsView } from "./views/transactions";
import "./wallet.css";
import "./wallet-desk.css";

/** What the phone app (`src/mobile/main.ts`) drives Wallet with: its tab bar picks views and
 * its Add button opens a new transaction. The desktop doesn't use these. */
export interface WalletPhoneHooks {
  go(view: ViewId): void;
  current(): ViewId;
  newTx(): void;
}

/** The phone's titles where they differ from the desktop's: its Home is the app itself, and the
 * long names would be cut off at its large title size. */
const PHONE_TITLES: Partial<Record<ViewId, string>> = { overview: "Wallet", transactions: "Activity", plans: "Plans", people: "People", import: "Import" };

/** The computer's titles where they differ from the views' own: Home is titled with the app's name. */
const DESK_TITLES: Partial<Record<ViewId, string>> = { overview: "Wallet", transactions: "Activity" };

const EMPTY: WalletState = { base: "BDT", currencies: [], accounts: [], categories: [], rates: [], payees: [] };

/**
 * Wallet: one person's money. A slim sidebar of views (Overview, Transactions, Accounts,
 * Budgets, Bills, Loans & DPS, Reports) and the accounts with their balances; a bar with the month, Quick add,
 * Hide amounts and New. The ledger lives in the backend (`src-tauri/src/wallet`); every window
 * hears `wallet-changed` and reloads.
 */
export const createWalletModule: ModuleFactory = (shell) => {
  let state: WalletState = EMPTY;
  let month = thisMonth();
  let visible = false;
  let current: ViewId = "overview";
  let problem: string | null = null;
  const unlisten: Promise<UnlistenFn>[] = [];

  const ctx: Ctx = {
    shell,
    state: () => state,
    hidden: () => shell.config.wallet.hideAmounts,
    totalHidden: () => shell.config.wallet.hideAmounts || shell.config.wallet.hideTotal,
    month: () => month,
    setMonth(next) {
      month = next;
      drawBar();
      void views[current].load();
    },
    openTx: (tx, preset) => {
      // A DPS or loan payment is changed in Loans & DPS, which works its interest out again.
      if (tx?.planId) {
        ctx.go("plans", { accountId: tx.planId });
        ctx.toast("Loan, DPS and FDR entries are changed here, in their table");
        return;
      }
      // A new entry starts in the account on screen unless the caller chose one.
      const focus = tx ? null : ctx.focusAccount();
      txSheet(ctx, tx ?? null, focus && !preset?.accountId && !preset?.toAccountId ? { ...preset, accountId: focus } : preset);
    },
    focusAccount: () => (current === "transactions" ? views.transactions.account() : null),
    go(view, filter) {
      if (view === "transactions") views.transactions.setFilter(filter ?? {});
      if (view === "plans" && filter?.accountId) views.plans.select(filter.accountId);
      show(view);
    },
    toast: (text, action) => showToast(text, action, action ? 6000 : 3200),
    changed: () => void refresh(true),
  };

  const views = {
    overview: overviewView(ctx),
    transactions: transactionsView(ctx),
    accounts: accountsView(ctx),
    budgets: budgetsView(ctx),
    bills: billsView(ctx),
    plans: plansView(ctx),
    people: peopleView(ctx),
    reports: reportsView(ctx),
    import: importView(ctx),
  };

  // ---- sidebar

  const nav: [ViewId, string, IconName][] = [
    ["overview", "Home", "home"], ["transactions", "Activity", "list"], ["accounts", "Accounts", "wallet"], ["plans", "Loans, DPS & FDR", "bank"],
    ["budgets", "Budgets", "target"], ["bills", "Bills", "repeat"], ["people", "Lent & Borrowed", "users"], ["reports", "Reports", "barChart"], ["import", "Import & Export", "download"],
  ];
  const navButtons = nav.map(([id, label, glyph]) => h("button", { class: "wl-nav", type: "button", title: label, onclick: () => show(id) }, icon(glyph, 17), h("span", null, label)));
  const sideAccounts = h("div", { class: "wl-side-accounts" });
  const sideTotal = h("div", { class: "wl-side-total" });
  const side = h("aside", { class: "wl-side" },
    h("div", { class: "wl-side-head" }, h("span", { class: "wl-side-mark" }, icon("wallet", 18)), h("h1", null, "Wallet")),
    h("nav", { class: "wl-navs", "aria-label": "Wallet views" }, ...navButtons),
    h("div", { class: "wl-side-label" }, "Accounts"),
    sideAccounts,
    h("div", { class: "spacer" }),
    sideTotal);

  // ---- bar

  const title = h("h2", { class: "wl-title" });
  const monthLabelEl = h("span", { class: "wl-month-label" });
  const stepper = h("div", { class: "wl-month" },
    h("button", { class: "icon-btn small", type: "button", title: "Previous month", "aria-label": "Previous month", onclick: () => ctx.setMonth(addMonths(month, -1)) }, icon("chevronLeft", 14)),
    monthLabelEl,
    h("button", { class: "icon-btn small wl-next-month", type: "button", title: "Next month", "aria-label": "Next month", onclick: () => ctx.setMonth(addMonths(month, 1)) }, icon("chevronRight", 14)));
  const quick = quickAdd(ctx);
  const hideButton = h("button", { class: "icon-btn", type: "button", onclick: () => {
    // All amounts, the total only, or nothing hidden.
    const r = hideButton.getBoundingClientRect();
    const w = shell.config.wallet;
    const pick = (all: boolean, total: boolean) => ((w.hideAmounts = all), (w.hideTotal = total), shell.saveConfig(), redraw());
    openMenu(Math.max(8, r.right - 230), r.bottom + 4, [
      // A tick marks the one in use.
      { label: "Show all amounts", icon: !w.hideAmounts && !w.hideTotal ? "check" : undefined, action: () => pick(false, false) },
      { label: "Hide the total only", icon: !w.hideAmounts && w.hideTotal ? "check" : undefined, action: () => pick(false, true) },
      { label: "Hide all amounts", icon: w.hideAmounts ? "check" : undefined, action: () => pick(true, w.hideTotal), shortcut: "Ctrl+H" },
    ]);
  } });
  // A calculator floating over Wallet, for quick sums (Alt+C).
  const calculator = createCalculator();
  const calcButton = h("button", { class: "icon-btn", type: "button", title: "Calculator (Alt+C)", "aria-label": "Calculator", onclick: () => calculator.toggle() }, icon("calculator", 17));
  const newButton = h("button", { class: "btn primary", type: "button", onclick: () => ctx.openTx(null) }, icon("plus", 15), "New Transaction");
  const newMore = h("button", {
    class: "btn primary wl-new-more", type: "button", title: "Spending, income or a transfer", "aria-label": "More kinds of transaction",
    onclick: () => {
      const r = newMore.getBoundingClientRect();
      openMenu(r.right - 200, r.bottom + 4, [
        { label: "Spending", icon: "trendDown", action: () => ctx.openTx(null, { kind: "expense" }), shortcut: "Ctrl+E" },
        { label: "Income", icon: "trendUp", action: () => ctx.openTx(null, { kind: "income" }) },
        { label: "Transfer", icon: "transfer", action: () => ctx.openTx(null, { kind: "transfer" }) },
      ]);
    },
  }, icon("chevronDown", 13));
  // On the computer: sync with the phone (the phone app puts its own Sync button here).
  const sync = document.documentElement.classList.contains("phone") ? null : desktopSync();
  // On the computer the look is Taka Note (wallet-desk.css); sync sits at the sidebar's foot.
  const desk = !document.documentElement.classList.contains("phone");
  if (sync) side.append(sync.panel);
  const bar = h("header", { class: "wl-bar" }, h("div", { class: "wl-heading" }, title, stepper), quick.el, calcButton, hideButton, desk ? null : sync?.el ?? null, h("div", { class: "wl-new" }, newButton, newMore));
  const scroll = h("div", { class: "wl-scroll" });
  const main = h("div", { class: "wl-main" }, bar, scroll);
  const el = h("section", { class: `wallet-module${desk ? " wl-desk" : ""}` }, side, main);
  scroll.addEventListener("scroll", hideTip, { passive: true });

  function toggleHidden() {
    shell.config.wallet.hideAmounts = !shell.config.wallet.hideAmounts;
    shell.saveConfig();
    redraw();
  }

  function drawBar() {
    const view = views[current];
    // The phone's large titles match its tab names; the desktop keeps the views' own.
    title.textContent = (document.documentElement.classList.contains("phone") ? PHONE_TITLES[current] : DESK_TITLES[current]) || view.title;
    stepper.hidden = !view.usesMonth;
    monthLabelEl.textContent = monthLabel(month);
    stepper.querySelector<HTMLButtonElement>(".wl-next-month")!.disabled = month >= thisMonth();
    const hidden = ctx.hidden();
    const some = hidden || ctx.totalHidden();
    hideButton.replaceChildren(icon(some ? "eyeOff" : "eye", 17));
    hideButton.classList.toggle("active", some);
    hideButton.title = hidden ? "Amounts are hidden" : some ? "The total is hidden" : "Hide amounts";
    hideButton.setAttribute("aria-label", "Hide amounts");
    hideButton.setAttribute("aria-haspopup", "menu");
  }

  /** An account's balance in the sidebar: what's owed on a loan shows without a minus, quietly. */
  function sideBalance(a: WalletState["accounts"][number]): HTMLElement {
    const owed = a.kind === "loan";
    const cls = owed ? " owed" : a.balanceMinor < 0 ? " negative" : "";
    return h("span", { class: `wl-side-balance${cls}${a.inTotal ? "" : " out"}`, title: a.inTotal ? "" : "Not counted in the total balance" },
      fmt(ctx, owed ? Math.abs(a.balanceMinor) : a.balanceMinor, a.currency));
  }

  function drawSide() {
    navButtons.forEach((b, i) => b.classList.toggle("active", nav[i][0] === current));
    const live = state.accounts.filter((a) => !a.archived);
    sideAccounts.replaceChildren(...live.map((a) => h("button", { class: "wl-side-account", type: "button", title: [`${a.name}: show its transactions`, detailsLine(a)].filter(Boolean).join("\n"), onclick: () => ctx.go("transactions", { accountId: a.id }) },
      h("span", { class: `wl-chip wl-c-${a.color}`, style: { width: "22px", height: "22px" } }, icon(ACCOUNT_KIND_ICON[a.kind], 12)),
      h("span", { class: "wl-side-name" }, a.name),
      sideBalance(a))),
    h("button", { class: "wl-side-add", type: "button", onclick: () => show("accounts") }, icon("plus", 13), "Add Account"));
    const total = live.filter((a) => a.inTotal).reduce((t, a) => t + (a.balanceBaseMinor ?? 0), 0);
    sideTotal.replaceChildren(h("span", { class: "wl-stat-label" }, "Total balance"), h("strong", null, fmt(ctx, total, undefined, { hidden: ctx.totalHidden() })));
  }

  function show(view: ViewId) {
    current = view;
    // The phone styles each view's bar and highlights its tab from this.
    el.dataset.view = view;
    el.dispatchEvent(new CustomEvent("wallet-view", { detail: view }));
    hideTip();
    scroll.replaceChildren(problem ? problemState() : views[view].el);
    scroll.scrollTop = 0;
    drawBar();
    drawSide();
    if (!problem) void views[view].load();
  }

  function redraw() {
    drawBar();
    drawSide();
    quick.redraw();
    if (!problem) void views[current].load();
  }

  function problemState(): HTMLElement {
    const locked = problem === "locked";
    return h("div", { class: "wl-empty" },
      h("div", { class: "wl-empty-tile glass" }, icon(locked ? "lock" : "info", 30)),
      h("h2", null, locked ? "Wallet is locked" : "Wallet couldn't open"),
      h("p", null, locked ? "Unlock Zazabor Home to see your accounts." : problem ?? ""),
      locked ? null : h("button", { class: "btn", type: "button", onclick: () => void refresh(true) }, icon("refresh", 15), "Try Again"));
  }

  let inflight: Promise<void> | null = null;
  let again = false;
  let soon = 0;

  /** Reloads the state, then the view; bursts of changes fold into one load at a time. */
  function refresh(now = false): Promise<void> {
    if (!now) {
      clearTimeout(soon);
      soon = window.setTimeout(() => void refresh(true), 50);
      return Promise.resolve();
    }
    if (inflight) {
      again = true;
      return inflight;
    }
    inflight = (async () => {
      const before = problem;
      try {
        state = await walletApi.state();
        setCurrencies(state.currencies, state.base);
        problem = null;
      } catch (err) {
        problem = errorText(err);
      } finally {
        inflight = null;
      }
      if (visible) {
        if (problem || before || !scroll.firstChild) show(current);
        else redraw();
      }
      if (again) {
        again = false;
        await refresh(true);
      }
    })();
    return inflight;
  }

  unlisten.push(onWalletChanged(() => visible && void refresh()));
  // Unlocking (here or in another window) brings the views back.
  unlisten.push(listen<boolean>("lock-changed", (e) => !e.payload && visible && void refresh(true)));

  const module: AppModule & WalletPhoneHooks = {
    go: (view) => show(view),
    current: () => current,
    newTx: () => ctx.openTx(null),
    id: "wallet",
    title: "Wallet",
    icon: "wallet",
    el,
    activate() {
      visible = true;
      // Wallet's dialogs and menus open outside its section; this lets them take its look.
      if (desk) document.documentElement.classList.add("wl-desk-on");
      calculator.setVisible(true);
      if (!scroll.firstChild) show(current);
      void refresh(true);
    },
    deactivate() {
      visible = false;
      document.documentElement.classList.remove("wl-desk-on");
      calculator.setVisible(false);
      hideTip();
    },
    handleKey(e) {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && key === "e") {
        ctx.openTx(null);
        return true;
      }
      if (mod && key === "h") {
        toggleHidden();
        return true;
      }
      if (mod && key === "f") {
        if (current !== "transactions") show("transactions");
        views.transactions.focusSearch();
        return true;
      }
      if (mod && key === "k") {
        quick.focus();
        return true;
      }
      return false;
    },
    onLock() {
      calculator.close();
      // No amounts stay on screen behind the lock; the views reload after unlocking.
      for (const overlay of document.querySelectorAll(".tt-overlay")) overlay.remove();
      hideTip();
      scroll.replaceChildren();
      state = EMPTY;
      drawSide();
    },
    lockChanged: () => void refresh(true),
    dispose() {
      clearTimeout(soon);
      hideTip();
      calculator.dispose();
      sync?.stop();
      for (const u of unlisten) void u.then((fn) => fn());
      el.remove();
    },
  };
  return module;
};
