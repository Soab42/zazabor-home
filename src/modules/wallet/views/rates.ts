import { h } from "../../../ui/dom";
import { icon } from "../../../ui/icons";
import { confirmDialog, field, openDialog, textInput } from "../../time/dialog";
import { DateTimeField } from "../../time/pickers";
import { errorText, walletApi, type RateChange } from "../api";
import { fmt, type Ctx } from "../ctx";
import { dateKey, parseDate, plain, shortDate, symbolOf, todayKey } from "../format";

/**
 * Rate changes on a loan, a DPS or an FDR: from a day on, a new yearly rate, a new installment
 * (a DPS: deposit), or both. Banks reprice mid-term and the installment changes with it; the
 * table follows from that day, and installments that posted by themselves at the old amount
 * since then come right.
 */

export interface RateOwner {
  kind: "loan" | "dps" | "fdr";
  id: string;
  name: string;
  currency: string;
  /** The rate the plan or FDR was set up with. */
  rateBp: number;
  changes: RateChange[];
}

const percent = (bp: number) => `${(bp / 100).toLocaleString(undefined, { maximumFractionDigits: 2 })}%`;

/** "12.05%", "6% from 1 Jun": the rate now, with the day it last changed. */
export function rateNowText(rateBp: number, rateNowBp: number, changes: RateChange[]): string {
  const last = [...changes].reverse().find((c) => c.rateBp != null && c.fromDate <= todayKey());
  return last && rateNowBp !== rateBp ? `${percent(rateNowBp)} from ${shortDate(last.fromDate)}` : percent(rateNowBp);
}

/** What one change says: "11.5% · installment ৳10,500". */
function describe(ctx: Ctx, o: RateOwner, c: RateChange): string {
  return [
    c.rateBp != null ? `${percent(c.rateBp)} a year` : null,
    c.paymentMinor != null ? `${o.kind === "dps" ? "deposit" : "installment"} ${fmt(ctx, c.paymentMinor, o.currency)}` : o.kind === "loan" ? "installment worked out again" : null,
  ].filter(Boolean).join(" · ");
}

/** The list of changes under a table, each with Change and Remove, and the button that adds one. */
export function rateChangesBlock(ctx: Ctx, o: RateOwner): HTMLElement {
  const rows = o.changes.map((c) => h("li", { class: "wl-rate-change" },
    icon("trendDown", 14),
    h("span", { class: "wl-rate-from" }, `From ${shortDate(c.fromDate)}`),
    h("span", null, describe(ctx, o, c)),
    c.note ? h("span", { class: "wl-card-sub" }, c.note) : null,
    h("span", { class: "spacer" }),
    h("button", { class: "text-btn", type: "button", onclick: () => rateChangeSheet(ctx, o, c) }, "Change"),
    h("button", { class: "text-btn tt-danger", type: "button", onclick: () => void remove(c) }, "Remove")));

  async function remove(c: RateChange) {
    const yes = await confirmDialog({
      title: `Remove the change from ${shortDate(c.fromDate)}?`,
      text: o.kind === "fdr"
        ? "The interest still to come goes back to the rate before it. Interest already received stays as it was."
        : "The table goes back to the terms before it. Installments that posted by themselves since then go back to the old amount.",
      confirm: "Remove", danger: true, icon: "trash", tone: "idle",
    });
    if (!yes) return;
    try {
      await walletApi.deleteRateChange(c.id, todayKey());
      ctx.toast("Rate change removed");
      ctx.changed();
    } catch (err) {
      ctx.toast(errorText(err));
    }
  }

  return h("section", { class: "wl-rate-changes" },
    h("div", { class: "wl-rate-head" },
      h("strong", null, "Rate changes"),
      h("span", { class: "wl-card-sub" }, o.changes.length
        ? `Before the first: ${percent(o.rateBp)}, as set up.`
        : o.kind === "fdr" ? "When the bank changes the rate, add it here." : "When the bank changes the rate or the installment, add it here; the table follows from that day."),
      h("span", { class: "spacer" }),
      h("button", { class: "btn small", type: "button", onclick: () => rateChangeSheet(ctx, o, null) }, icon("plus", 13), "Rate Change")),
    rows.length ? h("ul", { class: "wl-rate-list" }, ...rows) : null);
}

/** Add or change one rate change. */
export function rateChangeSheet(ctx: Ctx, o: RateOwner, existing: RateChange | null) {
  const fdr = o.kind === "fdr";
  const from = new DateTimeField({ value: parseDate(existing?.fromDate ?? todayKey()).getTime(), placeholder: "Pick a day", label: "From", dateOnly: true, future: true, host: () => dialog.overlay });
  const rate = textInput({ class: "tt-input wl-every", inputmode: "decimal", placeholder: (o.rateBp / 100).toString(), "aria-label": "New rate", value: existing?.rateBp != null ? String(existing.rateBp / 100) : "" });
  const payment = textInput({ class: "tt-input wl-amount-input", inputmode: "decimal", placeholder: o.kind === "dps" ? "5,000" : "10,500", "aria-label": o.kind === "dps" ? "New deposit" : "New installment",
    value: existing?.paymentMinor != null ? plain(existing.paymentMinor, o.currency) : "" });
  const note = textInput({ placeholder: "e.g. Bank's letter of 1 December", "aria-label": "Note", value: existing?.note ?? "" });
  const save = h("button", { class: "btn primary", type: "button", onclick: () => void submit() }, existing ? "Save" : "Add Change");
  const dialog = openDialog({
    title: existing ? "Change the rate change" : `Rate change on ${o.name}`,
    subtitle: fdr ? "From this day on, the FDR earns the new rate." : "From this day on, the new rate, the new installment, or both.",
    icon: "trendDown",
    tone: "work",
    class: "wl-dialog",
    body: [
      field("From", from.el, { note: fdr ? "Each month from this day earns the new rate." : "The first day the bank charges the new terms, like the next installment's date." }),
      h("div", { class: "tt-pair" },
        field("New rate", h("div", { class: "wl-inline" }, rate, h("span", { class: "tt-hint" }, "% a year")), { optional: !fdr }),
        fdr ? null : field(o.kind === "dps" ? "New deposit" : "New installment", h("div", { class: "wl-amount" }, h("span", { class: "wl-amount-symbol" }, symbolOf(o.currency).trim()), payment), { optional: true })),
      fdr ? null : h("p", { class: "tt-hint" }, o.kind === "loan"
        ? "Type the installment the bank asks for now. With only a new rate, the installment is worked out again over the months left. Installments that posted by themselves since this day take the new amount; ones you typed stay."
        : "The deposit and rate in effect from this day on. Deposits that posted by themselves since then take the new amount."),
      field("Note", note, { optional: true }),
    ],
    foot: [h("span", { class: "spacer" }), h("button", { class: "btn", type: "button", onclick: () => dialog.close() }, "Cancel"), save],
    submit: () => void submit(),
  });

  async function submit() {
    const day = from.get();
    if (day == null) return dialog.error("Pick the day the change starts.");
    dialog.busy(true);
    dialog.error("");
    try {
      await walletApi.saveRateChange({
        id: existing?.id ?? null, planId: fdr ? null : o.id, fdrId: fdr ? o.id : null,
        fromDate: dateKey(new Date(day)), rate: rate.value, payment: fdr ? "" : payment.value, note: note.value,
      }, todayKey());
      ctx.toast(`${o.name}: rate change ${existing ? "saved" : "added"}`);
      ctx.changed();
      dialog.close();
    } catch (err) {
      dialog.error(errorText(err));
    } finally {
      dialog.busy(false);
    }
  }
}
