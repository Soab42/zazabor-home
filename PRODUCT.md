# Product

<!-- impeccable:product-schema 1 -->

Scope of this record: **Zazabor Wallet**, the Android phone app (`mobile/`, package
`dev.soab.zazabor.wallet`). The rest of Zazabor Home (the desktop app) has its own design brief in
`docs/DESIGN.md` and is not covered here.

## Platform

android

## Users

One person, the owner, keeping their own money ledger on their phone in Bangladesh. They pay with
bKash, Nagad, cash and cards through the day, hold accounts at several banks (BRAC, Bank Asia,
NRBC, NCC and others), lend to and borrow from people they know, and run a bank loan, a DPS and
FDRs. The phone is where money moves; the PC (Zazabor Home) holds the same ledger and is where
longer reviews and statement imports happen.

The jobs that matter most, in order (owner, 2026-12-20):

1. **Add spending fast**, right after paying: bKash, cash, card.
2. **Check balances**: what's in each account and in total.
3. **Loans, DPS and FDR**: instalments, what's still owed, what's due next.

## Product Purpose

A full money ledger in the pocket, usable on its own with no computer, kept in step with Zazabor
Home on the PC. Success: entering a payment takes seconds, balances are trusted at a glance, and
the loan/DPS/FDR picture matches the bank's statement.

## Positioning

Local first: the ledger lives on the phone and the owner's PC, syncing directly over the Wi-Fi
(encrypted, paired by QR code), with no cloud account. Loan, DPS and FDR tables are worked out the
way Bangladeshi banks do (interest by the day, rate changes from a date, source tax on FDR
interest), from what was really paid. Quick add reads plain text like "250 lunch bkash".

## Operating Context

- Used one-handed, often standing or in transit, right after a payment, in daylight and at night.
- Money is in taka (৳) by default, grouped in lakhs and crores; other currencies with typed rates.
- Accounts are of kinds: cash, bank, mobile wallet (bKash, Nagad), card, savings, person (money
  lent or owed), DPS, loan, FDR.
- Amounts can be hidden (৳•••) for privacy; the phone's own screen lock guards the app.
- Sync status matters: the owner wants to see that the phone and PC agree.

## Capabilities and Constraints

- Views today: Overview, Transactions, Accounts, Budgets, Bills (recurring), Loans/DPS/FDR, People,
  Earnings, Reports, Import; Quick add; transaction sheet; calculator; receipts; sync sheet.
- Built with Tauri 2: the UI is HTML/CSS/TypeScript in an Android WebView. The phone app shares its
  screens with the PC's Wallet section (`src/modules/wallet`, phone overrides in
  `src/mobile/mobile.css`), so a phone redesign must keep the PC working, or split the phone's
  presentation deliberately.
- Every function on the phone today stays (owner: redesign the look and navigation, not the
  features).
- Undecided: whether the PC's Wallet follows the phone's new design later (owner chose "phone app
  first", 2026-12-20).

## Brand Commitments

- Names: the app is **Zazabor Wallet**; the desktop app is **Zazabor Home**. Its own launcher icon
  exists (`mobile/src-tauri/icons/`).
- Look (owner, 2026-12-20): "modern futuristic iOS vibe". Read as the iOS 26 Liquid Glass feel
  (floating glass bars and panels over a living background), the same family as Zazabor Home's
  video player. Android behaviour stays native (system Back, insets, 48 dp targets).
- Two looks (owner, 2026-12-20): the **phone** Wallet app is **Rickshaw Neon** (rickshaw-paint
  pink, turquoise and yellow glowing behind glass; `src/mobile/neon.css`). The **computer**, the
  whole of Zazabor Home and its Wallet, is **Taka Note** (a Bangladeshi banknote: note green, brass
  and plum on banknote paper, the total drawn as a note face; `src/styles.css` tokens and
  `src/modules/wallet/wallet-desk.css`).

## Evidence on Hand

- The owner's real ledger is private: designs and demos use made-up names and amounts, never real
  balances.
- What bothers the owner today (2026-12-20): it **looks generic** (a desktop page squeezed onto a
  phone, not a finance app), things are **hard to find** (views hidden in a drawer, too many taps),
  and it is **too crowded** (too many controls and filters on a small screen).

## Product Principles

1. The next payment is always one tap away.
2. Balances are the first thing seen, and they are trustworthy (synced state visible).
3. A small screen shows one job at a time; filters and rare tools come when asked for.
4. Bank-grade truth: loan, DPS and FDR figures follow the bank's rules, shown plainly.
5. Private by default: hiding amounts is quick and nothing leaves the owner's devices.
