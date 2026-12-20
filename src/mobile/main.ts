import "../styles.css";
import "./mobile.css";
import "./neon.css";
import { applyAppearance } from "../appearance";
import { parseConfig, type Config } from "../config";
import type { ShellContext } from "../shell/module";
import { createWalletModule, type WalletPhoneHooks } from "../modules/wallet";
import type { ViewId } from "../modules/wallet/ctx";
import { h } from "../ui/dom";
import { icon, type IconName } from "../ui/icons";
import { showToast } from "../modules/files/ops/toast";
import { phoneSync } from "./sync";

/**
 * Zazabor Wallet on Android: the desktop's Wallet module with a phone shell around it: a tab bar
 * and an Add button in place of the sidebar, and its own look (`neon.css`). Settings live in the
 * WebView's storage since there is no desktop config here.
 */

const CONFIG_KEY = "zazabor-wallet-config";

function loadConfig(): Config {
  try {
    const raw = localStorage.getItem(CONFIG_KEY);
    if (raw) return parseConfig(raw);
  } catch (err) {
    console.warn("Wallet settings unreadable, using defaults:", err);
  }
  return parseConfig("{}");
}

const config = loadConfig();
config.appearance.mode = "system";
applyAppearance(config.appearance);
matchMedia("(prefers-color-scheme: light)").addEventListener("change", () => applyAppearance(config.appearance));

let saveTimer: number | undefined;
const shell: ShellContext = {
  config,
  saveConfig() {
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      try {
        localStorage.setItem(CONFIG_KEY, JSON.stringify(config));
      } catch (err) {
        console.error("Saving wallet settings failed:", err);
      }
    }, 300);
  },
  open: () => {},
  openExternally: () => {},
  showModule: () => {},
  openSettings: () => {},
  lock: { enabled: false, lockNow: () => {}, authorize: async () => true, openSettings: () => {} },
};

const wallet = await createWalletModule(shell);
const app = document.getElementById("app")!;
app.append(wallet.el);
wallet.activate();

// The phone's shell (Rickshaw Neon, PRODUCT.md): a floating glass tab bar for the four views used
// most, a round Add button beside it, and More for the rest. The desktop's sidebar isn't shown.
const hooks = wallet as typeof wallet & WalletPhoneHooks;
const bar = wallet.el.querySelector<HTMLElement>(".wl-bar");
const TABS: [ViewId, string, IconName][] = [["overview", "Home", "home"], ["transactions", "Activity", "list"], ["accounts", "Accounts", "wallet"], ["plans", "Plans", "bank"]];
const MORE: [ViewId, string, IconName][] = [["budgets", "Budgets", "target"], ["bills", "Bills", "repeat"], ["people", "Lent & Borrowed", "users"], ["reports", "Reports", "barChart"], ["import", "Import & Export", "download"]];

const more = moreSheet();
const tabButtons = TABS.map(([view, label, glyph]) => h("button", { class: "phone-tab", type: "button", "aria-label": label, onclick: () => hooks.go(view) }, icon(glyph, 22), h("span", null, label)));
const moreButton = h("button", { class: "phone-tab", type: "button", "aria-label": "More", onclick: () => more.open() }, icon("more", 22), h("span", null, "More"));
const tabs = h("nav", { class: "phone-tabs", "aria-label": "Wallet" },
  h("div", { class: "phone-tabbar" }, ...tabButtons, moreButton),
  h("button", { class: "phone-add", type: "button", "aria-label": "Add a transaction", onclick: () => hooks.newTx() }, icon("plus", 26)));
wallet.el.append(tabs);

function markTab(view: ViewId) {
  tabButtons.forEach((b, i) => b.classList.toggle("active", TABS[i][0] === view));
  moreButton.classList.toggle("active", MORE.some(([id]) => id === view));
}
wallet.el.addEventListener("wallet-view", (e) => markTab((e as CustomEvent<ViewId>).detail));
markTab(hooks.current());

if (bar) bar.querySelector(".wl-new")?.before(phoneSync((text) => showToast(text, undefined, 3200)));

/** More: the views that don't have a tab, and the app's version with Check for Updates. */
function moreSheet() {
  // The app updates itself from GitHub (Updater.kt, there's no store); the bridge is only there in the Android app.
  const updates = (window as unknown as { ZazaborUpdates?: { check(): void; version(): string } }).ZazaborUpdates;
  const close = () => overlay.classList.remove("open");
  const items = MORE.map(([view, label, glyph]) => h("button", { class: "phone-more-item", type: "button", onclick: () => { close(); hooks.go(view); } },
    h("span", { class: "phone-more-glyph" }, icon(glyph, 20)), h("span", null, label), icon("chevronRight", 16)));
  const panel = h("div", { class: "phone-more", role: "dialog", "aria-modal": "true", "aria-label": "More" },
    h("div", { class: "phone-grab" }),
    h("h2", null, "More"),
    h("div", { class: "phone-more-list" }, ...items),
    updates ? h("button", { class: "phone-updates", type: "button", onclick: () => updates.check() },
      icon("download", 16), h("span", null, `Zazabor Wallet ${updates.version()}`), h("span", { class: "phone-updates-check" }, "Check for Updates")) : null);
  const overlay = h("div", { class: "phone-more-overlay", onclick: (e: Event) => e.target === overlay && close() }, panel);
  wallet.el.append(overlay);
  return { open: () => overlay.classList.add("open"), close, isOpen: () => overlay.classList.contains("open") };
}

// The gesture or button bar's height, which the WebView doesn't report as a safe area.
const system = (window as unknown as { ZazaborSystem?: { bottomInset(): number } }).ZazaborSystem;
if (system) {
  const inset = () => document.documentElement.style.setProperty("--nav-bottom", `${system.bottomInset()}px`);
  inset();
  window.addEventListener("resize", inset);
}

// Android's Back: closes an open sheet or dialog first, then goes back to Home; on Home it leaves
// the app (the next Back finds no page to go back to).
history.pushState({ wallet: true }, "");
addEventListener("popstate", () => {
  const dialog = document.querySelector<HTMLElement>(".tt-overlay");
  if (more.isOpen()) more.close();
  else if (dialog) dialog.querySelector<HTMLButtonElement>(".modal-head .icon-btn")?.click();
  else if (hooks.current() !== "overview") hooks.go("overview");
  else return;
  history.pushState({ wallet: true }, "");
});

addEventListener("keydown", (e) => {
  if (wallet.handleKey(e)) e.preventDefault();
});
