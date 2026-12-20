# Prompt: Zazabor Wallet redesign (Taka Note)

Design the Android phone app **Zazabor Wallet**: a personal money ledger for one person in
Bangladesh. Portrait phone screens, 390 × 844, Material 3 structure (bottom navigation bar,
one floating Add button, bottom sheets, snackbars with Undo, system Back works everywhere).
Light and dark schemes, both designed. Amounts in taka (৳) grouped the Bangladeshi way
(৳2,48,350; lakhs and crores), in tabular figures. Use made-up names and amounts.

## Look: "Taka Note"

The app borrows from a Bangladeshi banknote, as type, palette and one signature, never as a
costume:

- **Note face**: the total balance (and, on a plan screen, the amount still owed) sits on a
  deep green panel with a fine guilloche rosette, micro-text edges ("ZAZABOR WALLET ·"), a
  serial line (today's date and the number of accounts), the amount large, and **the amount in
  words** underneath, as on a cheque ("Two lakh forty-eight thousand three hundred fifty taka").
- **Security thread = sync state**: a gold thread runs down the note face. Solid gold when the
  phone and the PC agree, grey dashes when they don't, with a line like "Synced with PC · 4 min
  ago" or "Not synced since yesterday".
- **Watermark = hidden amounts**: the eye button hides every amount as ৳ ••••, and the words
  line says amounts are hidden.
- Each account has a **denomination tag** in its own colour (CITY, bKASH, NAGAD, CASH).
- Palette: note green #0f3527 on a pale green-grey ground #edf2ec, plum #5b3a6e for the main
  action, brass #a87422 for what's due, blue #1f5f8b for links, red #b3261e for spending and
  overdue, green #1e7a4a for income. Type: Barlow, with Barlow Semi Condensed for figures.
- Plan states as marks: PAID (filled green), NEXT (plum), DUE (dashed outline), MISSED (red).

## Navigation

Five tabs at the bottom: **Home, Activity, Accounts, Plans, More**. The current app hides
everything in a side drawer and crams filters on screen; the new one shows one job per screen
and brings filters and rare tools only when asked for. The Add button is always one tap away.

## What every screen must do (keep all of it)

**Home**
- Note face with the total, amount in words and sync thread; eye toggle and search in the top
  bar.
- Quick add field: type plain text like "250 lunch bkash", "+45000 salary city bank 25 oct" or
  "1,200 eating out Kacchi Bhai cash yesterday". Chips show what was understood as you type.
- Next due: the next loan instalment, DPS deposit, FDR maturity or bill, with days left, the
  amount and what changed ("was ৳11,135").
- Accounts with balances; money people owe you or you owe them.
- Today's spending, and this month's in, out and kept.

**Add / edit a transaction (bottom sheet)**
- Kinds: spending, income, transfer between own accounts (with an optional fee, like a bKash
  cash-out).
- Amount with the amount in words, category (two levels, with icons and colours), account,
  date, payee, note, receipt photos or PDFs, and "Repeat…" to make it a bill.
- A calculator in the amount field. Undo after adding.

**Activity**
- Transactions grouped by day, with each day's total right-aligned.
- Search; filters (span, account, category, kind) in a sheet, not on screen.
- Long-press to select several: see their sum, change category, duplicate or delete.

**Accounts**
- Kinds: cash, bank, mobile wallet (bKash, Nagad), card, savings, person (lent or borrowed), DPS,
  loan, FDR. Opening balance, currency (any, with a typed rate), archive.
- People: who owes you and whom you owe, with a settle-up action.

**Plans (loans, DPS, FDR)**
- Loan: amount, rate, term, interest method (by the day as Bangladeshi banks do, monthly
  reducing, or flat), instalment; what's paid, interest paid and still owed; the full instalment
  table with PAID / NEXT / DUE marks. Instalments post by themselves from the chosen account.
- **Rate changes**: from a date, a new rate and/or a new instalment (e.g. 12.05% · ৳11,135 →
  11.5% · ৳10,968 from 8 Dec). Shown as one line on the plan, and the table follows it.
- DPS: monthly deposit, rate, maturity value, deposits made and missed; rate and deposit changes.
- FDR: principal, rate, term, interest each period with source tax taken off, renewal, maturity
  date; rate changes from a period.

**More**
- **Budgets**: per category per month, meters that turn amber at 80% and red past 100% (with
  words, not colour alone), roll-over of what's left, Copy Last Month.
- **Bills**: repeating bills and subscriptions (daily, weekly, monthly, yearly, every N); ones that
  post by themselves and ones that remind ("2 unpaid · since 10 Sep") with Mark Paid and Skip;
  cost per year.
- **Reports**: spending by category, income and spending per month, net worth over time; each
  chart with a table view.
- **Earnings**: hours worked per project × hourly rate, Record as Income.
- **Import**: bank statements (PDF, CSV, Excel) read into rows, matched to an account,
  duplicates shown, Undo for a whole import; rules that turn words into categories. Export to
  CSV / Excel.
- **Sync**: pair with Zazabor Home on the PC by scanning a QR code; syncs over the home Wi-Fi,
  encrypted, no cloud account; shows the paired PC, the last sync and a Sync Now button; forget
  a PC.
- **Settings**: base currency, hide amounts by default, categories (add, rename, icon, colour,
  move, archive), backups and restore.

## States to show

Empty (first run: no accounts yet, a clear first step), not synced (grey thread with a Sync Now
action), amounts hidden, an overdue instalment (red MISSED mark), a budget past 100%, a quick-add
text it couldn't read ("Which account?" chip), and Undo after a delete.

## Screens to produce

1. Home (light) 2. Home (dark, amounts hidden) 3. Quick add sheet 4. Activity with a day
selected 5. Accounts 6. A loan with a rate change 7. DPS 8. Budgets 9. Sync sheet 10. First run.
