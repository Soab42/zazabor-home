//! Rate changes on a loan, a DPS or an FDR: from a day on, a new yearly rate, a new installment
//! (a DPS: a new deposit), or both. Banks reprice loans and DPS mid-term; the installment the
//! bank asks for then changes too. Before the first change the plan's own terms hold.
//!
//! The table works each stretch of time out at the rate in effect then (`Rates::daily` splits a
//! day count at the changes), and the installments still to come use the installment in effect
//! on their date. A change with a rate and no installment works a loan's installment out again,
//! from what's owed then over the installments left, as a bank keeping the term does.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::db::{db_err, valid_date, Result};
use super::money;
use crate::notes::new_id;

/// One change, as stored.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RateChange {
    pub id: String,
    pub from_date: String,
    /// The yearly rate from then, in hundredths of a percent; none: it stays.
    pub rate_bp: Option<i64>,
    /// The installment (a DPS: the deposit) from then; none: it stays (a loan with a new rate:
    /// worked out again).
    pub payment_minor: Option<i64>,
    pub note: String,
}

/// A change as typed in its sheet.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RateChangeInput {
    pub id: Option<String>,
    /// The loan or DPS it's for (one of the two).
    pub plan_id: Option<String>,
    /// The FDR it's for.
    pub fdr_id: Option<String>,
    pub from_date: String,
    /// Percent a year, as typed; empty: it stays.
    #[serde(default)]
    pub rate: String,
    /// As typed; empty: it stays.
    #[serde(default)]
    pub payment: String,
    #[serde(default)]
    pub note: String,
}

/// A plan's or an FDR's rate as it goes: its own, then each change in date order.
#[derive(Clone, Debug, Default)]
pub struct Rates {
    pub base_bp: i64,
    pub changes: Vec<RateChange>,
}

impl Rates {
    pub fn new(base_bp: i64, changes: Vec<RateChange>) -> Self {
        Self { base_bp, changes }
    }

    /// The rate in effect on `date`.
    pub fn on(&self, date: &str) -> i64 {
        self.changes.iter().rev().find(|c| c.from_date.as_str() <= date && c.rate_bp.is_some()).and_then(|c| c.rate_bp).unwrap_or(self.base_bp)
    }

    /// The installment set by a change in effect on `date`, if one set it.
    pub fn payment_on(&self, date: &str) -> Option<i64> {
        self.changes.iter().rev().find(|c| c.from_date.as_str() <= date && c.payment_minor.is_some()).and_then(|c| c.payment_minor)
    }

    /// The latest change in effect on `date`.
    pub fn change_on(&self, date: &str) -> Option<&RateChange> {
        self.changes.iter().rev().find(|c| c.from_date.as_str() <= date)
    }

    /// Interest on `balance` from `from` to `to`, by the day (actual days over 365), each stretch
    /// at the rate in effect then. With no change in between it is the plain day count's.
    pub fn daily(&self, balance: i64, from: &str, to: &str) -> i64 {
        let mut total = 0.0;
        let mut at = from.to_string();
        for c in self.changes.iter().filter(|c| c.rate_bp.is_some() && c.from_date.as_str() > from && c.from_date.as_str() < to) {
            total += stretch(balance, self.on(&at), &at, &c.from_date);
            at = c.from_date.clone();
        }
        total += stretch(balance, self.on(&at), &at, to);
        total.round() as i64
    }
}

fn stretch(balance: i64, rate_bp: i64, from: &str, to: &str) -> f64 {
    let days = (super::dates::day_number(to) - super::dates::day_number(from)).max(0);
    balance as f64 * rate_bp as f64 / 10_000.0 * days as f64 / 365.0
}

/// The changes on a plan (`column` "plan_id") or an FDR ("fdr_id"), in date order.
pub fn list(conn: &Connection, column: &str, id: &str) -> Result<Vec<RateChange>> {
    let column = if column == "fdr_id" { "fdr_id" } else { "plan_id" };
    let mut stmt = conn
        .prepare(&format!("SELECT id, from_date, rate_bp, payment_minor, note FROM rate_changes WHERE {column} = ?1 ORDER BY from_date, created, id"))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([id], |r| Ok(RateChange { id: r.get(0)?, from_date: r.get(1)?, rate_bp: r.get(2)?, payment_minor: r.get(3)?, note: r.get(4)? }))
        .map_err(db_err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(db_err)
}

/// "9.5" percent a year, in hundredths of a percent; empty: none.
fn percent(text: &str) -> Result<Option<i64>> {
    let text = text.trim().trim_end_matches('%').trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value: f64 = text.parse().map_err(|_| format!("“{text}” isn't a rate. Type it as a percent a year, like 9.5."))?;
    if !(0.0..=100.0).contains(&value) {
        return Err("A rate is between 0 and 100 percent a year.".into());
    }
    Ok(Some((value * 100.0).round() as i64))
}

/// What a typed change says, checked: (owner column, owner id, from, rate, installment).
pub struct Checked {
    pub column: &'static str,
    pub owner: String,
    pub from_date: String,
    pub rate_bp: Option<i64>,
    pub payment_minor: Option<i64>,
}

/// Checks a typed change; `currency` is the plan's or the FDR's.
pub fn check(input: &RateChangeInput, currency: &str) -> Result<Checked> {
    let (column, owner) = match (&input.plan_id, &input.fdr_id) {
        (Some(p), None) => ("plan_id", p.clone()),
        (None, Some(f)) => ("fdr_id", f.clone()),
        _ => return Err("A rate change is for one loan, DPS or FDR.".into()),
    };
    if !valid_date(&input.from_date) {
        return Err("Pick the day the change starts.".into());
    }
    let rate_bp = percent(&input.rate)?;
    let payment_minor = if input.payment.trim().is_empty() { None } else { Some(money::parse_amount(&input.payment, currency).ok_or("Type the installment as a number, like 9,500.")?) };
    if let Some(p) = payment_minor {
        if p <= 0 {
            return Err("The new installment is more than zero.".into());
        }
    }
    if column == "fdr_id" && payment_minor.is_some() {
        return Err("An FDR has no installment; only its rate changes.".into());
    }
    if rate_bp.is_none() && payment_minor.is_none() {
        return Err("Type the new rate, the new installment, or both.".into());
    }
    Ok(Checked { column, owner, from_date: input.from_date.clone(), rate_bp, payment_minor })
}

/// Writes a checked change (new, or over `id`); returns its id.
pub fn write(conn: &Connection, id: Option<&str>, c: &Checked, note: &str, now: i64) -> Result<String> {
    match id {
        Some(id) => {
            let n = conn
                .execute(
                    "UPDATE rate_changes SET from_date = ?2, rate_bp = ?3, payment_minor = ?4, note = ?5, updated = ?6 WHERE id = ?1",
                    params![id, c.from_date, c.rate_bp, c.payment_minor, note.trim(), now],
                )
                .map_err(db_err)?;
            if n == 0 {
                return Err("That rate change no longer exists.".into());
            }
            Ok(id.to_string())
        }
        None => {
            let id = new_id();
            conn.execute(
                &format!("INSERT INTO rate_changes (id, {}, from_date, rate_bp, payment_minor, note, created, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)", c.column),
                params![id, c.owner, c.from_date, c.rate_bp, c.payment_minor, note.trim(), now],
            )
            .map_err(db_err)?;
            Ok(id)
        }
    }
}

/// Removes a change; returns whose it was: (plan, fdr).
pub fn delete(conn: &Connection, id: &str) -> Result<(Option<String>, Option<String>)> {
    let whose = owner(conn, id)?;
    conn.execute("DELETE FROM rate_changes WHERE id = ?1", [id]).map_err(db_err)?;
    Ok(whose)
}

/// Whose a change is: (plan, fdr).
pub fn owner(conn: &Connection, id: &str) -> Result<(Option<String>, Option<String>)> {
    conn.query_row("SELECT plan_id, fdr_id FROM rate_changes WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| "That rate change no longer exists.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(from: &str, rate: Option<i64>, payment: Option<i64>) -> RateChange {
        RateChange { id: from.into(), from_date: from.into(), rate_bp: rate, payment_minor: payment, note: String::new() }
    }

    #[test]
    fn the_rate_in_effect_and_interest_across_a_change() {
        let r = Rates::new(1200, vec![change("2026-03-01", Some(600), None), change("2026-05-01", None, Some(9000))]);
        assert_eq!(r.on("2026-02-28"), 1200);
        assert_eq!(r.on("2026-03-01"), 600);
        assert_eq!(r.on("2026-06-01"), 600);
        assert_eq!(r.payment_on("2026-04-30"), None);
        assert_eq!(r.payment_on("2026-05-01"), Some(9000));
        // 365 000 at 12% for 10 days, then 6% for 10 days: 1200 + 600.
        assert_eq!(r.daily(365_000, "2026-02-19", "2026-03-11"), 1800);
        // No change in between: the plain day count.
        let plain = Rates::new(1205, vec![]);
        assert_eq!(plain.daily(50_000_000, "2026-11-08", "2026-12-08"), (50_000_000f64 * 0.1205 * 30.0 / 365.0).round() as i64);
    }
}
