//! The door for Mofiz (the user's own assistant on this PC): a small HTTP listener on 127.0.0.1
//! only, where Mofiz adds the transactions it read in bank, bKash and Nagad messages, and takes
//! back its own. Saves go through the wallet's own code (`db::save_tx`, `db::delete_txs`), so
//! categories, rates and the phone-sync log stay right.
//!
//! Every request carries `Authorization: Bearer <token>`; the token is made at the first start
//! and kept in `mofiz-door.token` in the data folder (mode 0600). Requests from a browser page
//! (an `Origin` header) are refused. The door only writes and lists names: it reveals no balance
//! and no transaction, so adding and undoing work while Zazabor is locked.

use super::{db, money};
use crate::notes::now;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tauri::Emitter;

const PORT: u16 = 47215;
const MAX_BODY: usize = 16 * 1024;
const MAX_HEAD: usize = 8 * 1024;
const MAX_CONNECTIONS: usize = 8;
const TOKEN_FILE: &str = "mofiz-door.token";

static OPEN: AtomicUsize = AtomicUsize::new(0);

// ---- the token

/// The token in `dir`, made (32 random bytes, hex) when there is none.
fn token_in(dir: &Path) -> Result<String, String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    let path = dir.join(TOKEN_FILE);
    if let Ok(text) = std::fs::read_to_string(&path) {
        let text = text.trim();
        if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            return Ok(text.to_string());
        }
    }
    let mut bytes = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).map_err(|_| "no random bytes")?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    file.write_all(token.as_bytes()).map_err(|e| e.to_string())?;
    Ok(token)
}

/// Whether the `Authorization` header holds `token`, compared in constant time.
fn authorized(header: Option<&str>, token: &str) -> bool {
    let given = header.and_then(|h| h.strip_prefix("Bearer ")).unwrap_or("").trim();
    let (a, b) = (given.as_bytes(), token.as_bytes());
    // Every byte is looked at whatever the first difference; the length isn't secret.
    let same = a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0;
    same && !token.is_empty()
}

// ---- what the door does to the ledger

/// How a request failed: `Unprocessable` is the caller's to fix (422), `NotFound` is 404.
#[derive(Debug, PartialEq)]
enum Fail {
    Unprocessable(String),
    NotFound,
}

fn bad<T>(text: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Unprocessable(text.into()))
}

fn internal(e: String) -> Fail {
    Fail::Unprocessable(e)
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct NewTx {
    account: String,
    date: String,
    amount: String,
    currency: Option<String>,
    category: Option<String>,
    #[serde(default)]
    payee: String,
    #[serde(default)]
    note: String,
    #[serde(rename = "ref")]
    reference: String,
}

/// A signed decimal ("-1,250.50") as minor units of `currency`; only digits, commas, a dot and
/// a leading sign are taken, so "1.2k" and "৳ 250" are refused rather than guessed.
fn parse_signed(text: &str, currency: &str) -> Result<i64, Fail> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-').or_else(|| text.strip_prefix('−')) {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.') || !digits.chars().any(|c| c.is_ascii_digit()) {
        return bad("The amount must be a decimal string like \"-1,250.50\".");
    }
    let minor = money::parse_amount(digits, currency).ok_or_else(|| Fail::Unprocessable("The amount must be a decimal string like \"-1,250.50\".".into()))?;
    if minor == 0 {
        return bad("The amount can't be zero.");
    }
    Ok(if negative { -minor } else { minor })
}

fn ensure_refs(conn: &Connection) -> Result<(), Fail> {
    let fail = |e| internal(db::db_err(e));
    conn.execute_batch("CREATE TABLE IF NOT EXISTS mofiz_refs (ref TEXT PRIMARY KEY, tx_id TEXT NOT NULL, created INTEGER NOT NULL);").map_err(fail)?;
    // `tx_id` holds a transfer's id for kind 'transfer'; the first version had no kind.
    let has_kind: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('mofiz_refs') WHERE name = 'kind'", [], |r| r.get(0)).map_err(fail)?;
    if has_kind == 0 {
        conn.execute_batch("ALTER TABLE mofiz_refs ADD COLUMN kind TEXT NOT NULL DEFAULT 'tx';").map_err(fail)?;
    }
    Ok(())
}

fn account_names(conn: &Connection) -> Result<Vec<(String, String, String, String)>, Fail> {
    Ok(db::accounts(conn).map_err(internal)?.into_iter().filter(|a| !a.archived).map(|a| (a.id, a.name, a.kind, a.currency)).collect())
}

fn lists(conn: &Connection) -> Result<Value, Fail> {
    let accounts: Vec<Value> = account_names(conn)?.into_iter().map(|(_, name, kind, currency)| json!({"name": name, "kind": kind, "currency": currency})).collect();
    let categories: Vec<Value> = db::categories(conn).map_err(internal)?.into_iter().filter(|c| !c.archived).map(|c| json!({"name": c.name, "kind": c.kind})).collect();
    Ok(json!({"accounts": accounts, "categories": categories}))
}

/// Adds one transaction, once per `ref`.
fn add(conn: &mut Connection, req: NewTx, stamp: i64) -> Result<Value, Fail> {
    ensure_refs(conn)?;
    let reference = req.reference.trim().to_string();
    if reference.is_empty() || reference.chars().count() > 200 || reference.chars().any(char::is_control) {
        return bad("ref is required: one unique text per message, up to 200 characters.");
    }
    let known: Option<String> = conn.query_row("SELECT tx_id FROM mofiz_refs WHERE ref = ?1", [&reference], |r| r.get(0)).optional().map_err(|e| internal(db::db_err(e)))?;
    if let Some(id) = known {
        return Ok(json!({"duplicate": true, "id": id}));
    }
    let accounts = account_names(conn)?;
    let wanted = req.account.trim().to_lowercase();
    let Some((account_id, account_name, _, account_currency)) = accounts.iter().find(|a| a.1.to_lowercase() == wanted).cloned() else {
        let names: Vec<&str> = accounts.iter().map(|a| a.1.as_str()).collect();
        return bad(format!("No account named \"{}\". Accounts: {}.", req.account.trim(), names.join(", ")));
    };
    if let Some(currency) = req.currency.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        if !currency.eq_ignore_ascii_case(&account_currency) {
            return bad(format!("{account_name} is in {account_currency}, not {currency}."));
        }
    } else if account_currency != "BDT" {
        return bad(format!("{account_name} is in {account_currency}; send currency \"{account_currency}\"."));
    }
    let signed = parse_signed(&req.amount, &account_currency)?;
    let categories = db::categories(conn).map_err(internal)?;
    let category = match req.category.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(name) => match categories.iter().find(|c| !c.archived && c.name.to_lowercase() == name.to_lowercase()) {
            Some(c) => Some(c.clone()),
            None => {
                let names: Vec<&str> = categories.iter().filter(|c| !c.archived).map(|c| c.name.as_str()).collect();
                return bad(format!("No category named \"{name}\". Categories: {}.", names.join(", ")));
            }
        },
        None => {
            let default = if signed < 0 { "Other" } else { "Other income" };
            categories.iter().find(|c| !c.archived && c.name == default).cloned()
        }
    };
    let input = db::TxInput {
        id: None,
        kind: if signed < 0 { "expense" } else { "income" }.into(),
        account_id,
        amount: format!("{}.{:02}", signed.abs() / 100, signed.abs() % 100),
        date: req.date.trim().to_string(),
        category_id: category.as_ref().map(|c| c.id.clone()),
        payee: req.payee,
        note: req.note,
    };
    // The ledger's row and its ref go in together.
    let tx = conn.transaction().map_err(|e| internal(db::db_err(e)))?;
    let saved = db::save_tx(&tx, input, stamp).map_err(internal)?;
    tx.execute("INSERT INTO mofiz_refs (ref, tx_id, created) VALUES (?1, ?2, ?3)", params![reference, saved.id, stamp]).map_err(|e| internal(db::db_err(e)))?;
    tx.commit().map_err(|e| internal(db::db_err(e)))?;
    Ok(json!({"id": saved.id, "account": account_name, "category": category.map(|c| c.name), "duplicate": false}))
}

/// Deletes a transaction the door added; anything else is "not found".
fn remove(conn: &mut Connection, id: &str) -> Result<Value, Fail> {
    ensure_refs(conn)?;
    let own: Option<i64> = conn.query_row("SELECT 1 FROM mofiz_refs WHERE tx_id = ?1 AND kind = 'tx'", [id], |r| r.get(0)).optional().map_err(|e| internal(db::db_err(e)))?;
    if own.is_none() {
        return Err(Fail::NotFound);
    }
    match db::delete_txs(conn, &[id.to_string()]).map_err(internal)? {
        0 => Err(Fail::NotFound),
        _ => Ok(json!({"deleted": true, "id": id})),
    }
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct NewTransfer {
    from: String,
    to: String,
    amount: String,
    received: Option<String>,
    fee: Option<String>,
    date: String,
    #[serde(default)]
    note: String,
    #[serde(rename = "ref")]
    reference: String,
}

/// A positive decimal as typed, without its sign, for the ledger's own parser.
fn positive(text: &str, what: &str, currency: &str) -> Result<String, Fail> {
    let minor = parse_signed(text, currency).map_err(|_| Fail::Unprocessable(format!("{what} must be a positive decimal string like \"3,000.00\".")))?;
    if minor < 0 {
        return bad(format!("{what} must be positive."));
    }
    Ok(text.trim().trim_start_matches('+').to_string())
}

fn find_account<'a>(accounts: &'a [(String, String, String, String)], name: &str) -> Result<&'a (String, String, String, String), Fail> {
    let wanted = name.trim().to_lowercase();
    accounts.iter().find(|a| a.1.to_lowercase() == wanted).ok_or_else(|| {
        let names: Vec<&str> = accounts.iter().map(|a| a.1.as_str()).collect();
        Fail::Unprocessable(format!("No account named \"{}\". Accounts: {}.", name.trim(), names.join(", ")))
    })
}

/// Adds one transfer between two accounts (a fee goes to Fees), once per `ref`.
fn add_transfer(conn: &mut Connection, req: NewTransfer, stamp: i64) -> Result<Value, Fail> {
    ensure_refs(conn)?;
    let reference = req.reference.trim().to_string();
    if reference.is_empty() || reference.chars().count() > 200 || reference.chars().any(char::is_control) {
        return bad("ref is required: one unique text per message, up to 200 characters.");
    }
    let known: Option<String> = conn.query_row("SELECT tx_id FROM mofiz_refs WHERE ref = ?1", [&reference], |r| r.get(0)).optional().map_err(|e| internal(db::db_err(e)))?;
    if let Some(id) = known {
        return Ok(json!({"duplicate": true, "id": id}));
    }
    let accounts = account_names(conn)?;
    let from = find_account(&accounts, &req.from)?.clone();
    let to = find_account(&accounts, &req.to)?.clone();
    if from.0 == to.0 {
        return bad("from and to are the same account.");
    }
    let amount = positive(&req.amount, "amount", &from.3)?;
    let received = match req.received.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => Some(positive(r, "received", &to.3)?),
        None if from.3 != to.3 => return bad(format!("{} is in {} and {} in {}: send received, the amount that arrives in {}.", from.1, from.3, to.1, to.3, to.3)),
        None => None,
    };
    let fee = match req.fee.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) => Some(positive(f, "fee", &from.3)?),
        None => None,
    };
    let input = db::TransferInput { transfer_id: None, from: from.0, to: to.0, amount, received, fee, date: req.date.trim().to_string(), note: req.note };
    // save_transfer keeps its own transaction, so the ref goes in after; if it can't, the transfer is taken back.
    let saved = db::save_transfer(conn, input, stamp).map_err(internal)?;
    if let Err(e) = conn.execute("INSERT INTO mofiz_refs (ref, tx_id, created, kind) VALUES (?1, ?2, ?3, 'transfer')", params![reference, saved.transfer_id, stamp]) {
        let row: Option<String> = conn.query_row("SELECT id FROM transactions WHERE transfer_id = ?1 LIMIT 1", [&saved.transfer_id], |r| r.get(0)).optional().unwrap_or(None);
        if let Some(row) = row {
            let _ = db::delete_txs(conn, &[row]);
        }
        return Err(internal(db::db_err(e)));
    }
    Ok(json!({"id": saved.transfer_id, "from": from.1, "to": to.1, "duplicate": false}))
}

/// Deletes a transfer the door added, with its fee; anything else is "not found".
fn remove_transfer(conn: &mut Connection, id: &str) -> Result<Value, Fail> {
    ensure_refs(conn)?;
    let own: Option<i64> = conn.query_row("SELECT 1 FROM mofiz_refs WHERE tx_id = ?1 AND kind = 'transfer'", [id], |r| r.get(0)).optional().map_err(|e| internal(db::db_err(e)))?;
    let row: Option<String> = conn.query_row("SELECT id FROM transactions WHERE transfer_id = ?1 LIMIT 1", [id], |r| r.get(0)).optional().map_err(|e| internal(db::db_err(e)))?;
    match (own, row) {
        (Some(_), Some(row)) => {
            // A transfer goes as a whole: every row with its transfer_id, the fee too.
            db::delete_txs(conn, &[row]).map_err(internal)?;
            Ok(json!({"deleted": true, "id": id}))
        }
        _ => Err(Fail::NotFound),
    }
}

// ---- the HTTP side

/// Runs `f` on the ledger. The app lock isn't asked: the door only adds, undoes its own and
/// lists names, none of which shows anything private.
fn ledger<T>(f: impl FnOnce(&mut Connection) -> Result<T, Fail>) -> Result<T, Fail> {
    let mut store = super::store();
    let error = store.error.clone();
    let conn = store.conn.as_mut().ok_or_else(|| internal(error.unwrap_or_else(|| "Wallet couldn't open its database.".into())))?;
    f(conn)
}

fn changed() {
    if let Some(app) = super::APP.get() {
        let _ = app.emit("wallet-changed", ());
    }
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

enum Bad {
    TooLarge,
    Malformed,
}

fn read_request(r: &mut impl BufRead) -> Result<Request, Bad> {
    let mut lines = Vec::new();
    let mut total = 0;
    loop {
        let mut line = Vec::new();
        let n = r.take(4096).read_until(b'\n', &mut line).map_err(|_| Bad::Malformed)?;
        total += n;
        if n == 0 || total > MAX_HEAD {
            return Err(Bad::Malformed);
        }
        let text = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
        if text.is_empty() {
            break;
        }
        lines.push(text);
    }
    let mut first = lines.first().ok_or(Bad::Malformed)?.split_whitespace();
    let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let headers: Vec<(String, String)> = lines[1..].iter().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
    let length = match headers.iter().find(|(k, _)| k == "content-length") {
        Some((_, v)) => v.parse::<usize>().map_err(|_| Bad::Malformed)?,
        None => 0,
    };
    if length > MAX_BODY || headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(Bad::TooLarge);
    }
    let mut body = vec![0u8; length];
    r.read_exact(&mut body).map_err(|_| Bad::Malformed)?;
    Ok(Request { method, path, headers, body })
}

/// Answers a request: status line and JSON body.
fn answer(req: &Request, token: &str) -> (&'static str, Value) {
    if req.header("origin").is_some() {
        return ("403 Forbidden", json!({"error": "Browser pages are not allowed."}));
    }
    if !authorized(req.header("authorization"), token) {
        return ("401 Unauthorized", json!({"error": "Send the door token as Authorization: Bearer <token>."}));
    }
    let path = req.path.split('?').next().unwrap_or("");
    let outcome = match (req.method.as_str(), path) {
        ("GET", "/mofiz/wallet/accounts") => ledger(|c| lists(c)),
        ("POST", "/mofiz/wallet/tx") => match serde_json::from_slice::<NewTx>(&req.body) {
            Ok(new) => ledger(|c| add(c, new, now())).inspect(|v| {
                if v["duplicate"] == false {
                    changed();
                }
            }),
            Err(e) => Err(Fail::Unprocessable(format!("Bad JSON body: {e}"))),
        },
        ("DELETE", p) if p.starts_with("/mofiz/wallet/tx/") => {
            let id = p["/mofiz/wallet/tx/".len()..].to_string();
            ledger(|c| remove(c, &id)).inspect(|_| changed())
        }
        ("POST", "/mofiz/wallet/transfer") => match serde_json::from_slice::<NewTransfer>(&req.body) {
            Ok(new) => ledger(|c| add_transfer(c, new, now())).inspect(|v| {
                if v["duplicate"] == false {
                    changed();
                }
            }),
            Err(e) => Err(Fail::Unprocessable(format!("Bad JSON body: {e}"))),
        },
        ("DELETE", p) if p.starts_with("/mofiz/wallet/transfer/") => {
            let id = p["/mofiz/wallet/transfer/".len()..].to_string();
            ledger(|c| remove_transfer(c, &id)).inspect(|_| changed())
        }
        (_, "/mofiz/wallet/accounts" | "/mofiz/wallet/tx" | "/mofiz/wallet/transfer") => return ("405 Method Not Allowed", json!({"error": "Wrong method."})),
        _ => Err(Fail::NotFound),
    };
    match outcome {
        Ok(v) => ("200 OK", v),
        Err(Fail::NotFound) => ("404 Not Found", json!({"error": "Not found."})),
        Err(Fail::Unprocessable(e)) => ("422 Unprocessable Entity", json!({"error": e})),
    }
}

fn respond(out: &mut TcpStream, status: &str, body: &Value) {
    let body = body.to_string();
    let _ = write!(out, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

fn serve(stream: TcpStream, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Ok(mut out) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    match read_request(&mut reader) {
        Ok(req) => {
            let (status, body) = answer(&req, token);
            respond(&mut out, status, &body);
        }
        Err(Bad::TooLarge) => respond(&mut out, "413 Payload Too Large", &json!({"error": "Body over 16 KB."})),
        Err(Bad::Malformed) => respond(&mut out, "400 Bad Request", &json!({"error": "Bad request."})),
    }
}

/// Starts the door; `data` is the app's data folder. Failing is loud in the log and costs
/// nothing else.
pub fn start(data: &Path) {
    let token = match token_in(data) {
        Ok(t) => t,
        Err(e) => return eprintln!("Mofiz door: NOT STARTED, no token: {e}"),
    };
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => return eprintln!("Mofiz door: NOT STARTED, 127.0.0.1:{PORT} is unavailable: {e}"),
    };
    let _ = std::thread::Builder::new().name("mofiz-door".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            if OPEN.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                OPEN.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let token = token.clone();
            let spawned = std::thread::Builder::new().name("mofiz-door-conn".into()).spawn(move || {
                serve(stream, &token);
                OPEN.fetch_sub(1, Ordering::SeqCst);
            });
            if spawned.is_err() {
                OPEN.fetch_sub(1, Ordering::SeqCst);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wallet::db::tests::{add_account, fresh};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn tx(account: &str, amount: &str, reference: &str) -> NewTx {
        NewTx { account: account.into(), date: "2026-12-20".into(), amount: amount.into(), currency: None, category: None, payee: "Shop".into(), note: "sms".into(), reference: reference.into() }
    }

    fn ledger_with_bkash() -> Connection {
        let conn = fresh();
        super::super::sync::install(&conn).unwrap();
        add_account(&conn, "bKash", "mobile_wallet", "BDT", None);
        conn
    }

    fn call(method: &str, path: &str, auth: Option<&str>, origin: bool, body: &str) -> (&'static str, Value) {
        let mut headers = vec![];
        if let Some(a) = auth {
            headers.push(("authorization".to_string(), a.to_string()));
        }
        if origin {
            headers.push(("origin".to_string(), "https://evil.example".to_string()));
        }
        answer(&Request { method: method.into(), path: path.into(), headers, body: body.as_bytes().to_vec() }, TOKEN)
    }

    #[test]
    fn the_token_must_match_and_browsers_are_refused() {
        assert!(authorized(Some(&format!("Bearer {TOKEN}")), TOKEN));
        assert!(!authorized(Some("Bearer nope"), TOKEN));
        assert!(!authorized(Some(TOKEN), TOKEN));
        assert!(!authorized(None, TOKEN));
        assert!(!authorized(Some("Bearer "), ""));
        assert_eq!(call("GET", "/mofiz/wallet/accounts", None, false, "").0, "401 Unauthorized");
        assert_eq!(call("GET", "/mofiz/wallet/accounts", Some("Bearer wrong"), false, "").0, "401 Unauthorized");
        let good = format!("Bearer {TOKEN}");
        assert_eq!(call("GET", "/mofiz/wallet/accounts", Some(&good), true, "").0, "403 Forbidden");
        assert_eq!(call("GET", "/mofiz/nothing", Some(&good), false, "").0, "404 Not Found");
    }

    #[test]
    fn the_token_file_is_private_and_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("zaz-door-{}", std::process::id())).join("data");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        let a = token_in(&dir).unwrap();
        assert_eq!(a.len(), 64);
        assert_eq!(token_in(&dir).unwrap(), a);
        assert_eq!(std::fs::metadata(dir.join(TOKEN_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn amounts_read_as_signed_minor_units() {
        assert_eq!(parse_signed("-1,250.50", "BDT"), Ok(-125050));
        assert_eq!(parse_signed("500", "BDT"), Ok(50000));
        assert_eq!(parse_signed("+12.5", "BDT"), Ok(1250));
        assert!(parse_signed("1.2k", "BDT").is_err());
        assert!(parse_signed("৳ 250", "BDT").is_err());
        assert!(parse_signed("-0.00", "BDT").is_err());
        assert!(parse_signed("", "BDT").is_err());
        assert!(parse_signed("-", "BDT").is_err());
    }

    #[test]
    fn the_same_ref_saves_once() {
        let mut conn = ledger_with_bkash();
        let first = add(&mut conn, tx("bkash", "-500.00", "sms:ab12"), 5).unwrap();
        assert_eq!(first["duplicate"], false);
        assert_eq!(first["account"], "bKash");
        assert_eq!(first["category"], "Other");
        let again = add(&mut conn, tx("bKash", "-500.00", "sms:ab12"), 6).unwrap();
        assert_eq!(again["duplicate"], true);
        assert_eq!(again["id"], first["id"]);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM transactions WHERE payee = 'Shop'", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
        let income = add(&mut conn, tx("bKash", "1,250.50", "sms:cd34"), 7).unwrap();
        assert_eq!(income["category"], "Other income");
        let saved = db::tx(&conn, income["id"].as_str().unwrap()).unwrap();
        assert_eq!((saved.amount_minor, saved.base_minor), (125050, 125050));
        // The phone-sync log saw the row.
        let logged: i64 = conn.query_row("SELECT COUNT(*) FROM sync_log WHERE tbl = 'transactions' AND pk = ?1", [income["id"].as_str().unwrap()], |r| r.get(0)).unwrap();
        assert_eq!(logged, 1);
        assert_eq!(add(&mut conn, tx("bKash", "-5", " "), 8), Err(Fail::Unprocessable("ref is required: one unique text per message, up to 200 characters.".into())));
    }

    #[test]
    fn accounts_are_found_by_name_and_unknown_ones_list_the_names() {
        let mut conn = ledger_with_bkash();
        assert!(add(&mut conn, tx("BKASH", "-10", "r1"), 5).is_ok());
        let Err(Fail::Unprocessable(text)) = add(&mut conn, tx("Nagad", "-10", "r2"), 5) else { panic!("should be refused") };
        assert!(text.contains("Cash") && text.contains("bKash"), "{text}");
        let Err(Fail::Unprocessable(text)) = add(&mut conn, NewTx { category: Some("Nope".into()), ..tx("Cash", "-10", "r3") }, 5) else { panic!("should be refused") };
        assert!(text.contains("Food"), "{text}");
        let listed = lists(&conn).unwrap();
        assert!(listed["accounts"].as_array().unwrap().iter().any(|a| a["name"] == "bKash" && a["currency"] == "BDT"));
        assert!(listed["categories"].as_array().unwrap().iter().any(|c| c["name"] == "Salary" && c["kind"] == "income"));
        assert!(listed.to_string().find("balance").is_none());
    }

    #[test]
    fn only_the_doors_own_transactions_can_be_deleted() {
        let mut conn = ledger_with_bkash();
        let mine = add(&mut conn, tx("bKash", "-75", "sms:1"), 5).unwrap()["id"].as_str().unwrap().to_string();
        let cash = db::accounts(&conn).unwrap().into_iter().find(|a| a.name == "Cash").unwrap().id;
        let theirs = db::save_tx(&conn, db::TxInput { id: None, kind: "expense".into(), account_id: cash, amount: "20".into(), date: "2026-12-20".into(), category_id: None, payee: "".into(), note: "".into() }, 5).unwrap().id;
        assert_eq!(remove(&mut conn, &theirs), Err(Fail::NotFound));
        assert!(db::tx(&conn, &theirs).is_ok());
        assert!(remove(&mut conn, &mine).is_ok());
        assert!(db::tx(&conn, &mine).is_err());
        assert_eq!(remove(&mut conn, &mine), Err(Fail::NotFound));
        // The message isn't added again after an undo.
        assert_eq!(add(&mut conn, tx("bKash", "-75", "sms:1"), 9).unwrap()["duplicate"], true);
    }

    #[test]
    fn a_transfer_is_two_linked_rows_with_its_fee_and_logged() {
        let mut conn = ledger_with_bkash();
        let new = |from: &str, to: &str, reference: &str| NewTransfer { from: from.into(), to: to.into(), amount: "3,000.00".into(), received: None, fee: Some("18.50".into()), date: "2026-12-20".into(), note: "cash out".into(), reference: reference.into() };
        let done = add_transfer(&mut conn, new("bkash", "Cash", "sms:t1"), 5).unwrap();
        assert_eq!((done["duplicate"].clone(), done["from"].clone(), done["to"].clone()), (json!(false), json!("bKash"), json!("Cash")));
        let id = done["id"].as_str().unwrap().to_string();
        let rows: Vec<(i64, Option<String>)> = conn.prepare("SELECT amount_minor, category_id FROM transactions WHERE transfer_id = ?1 ORDER BY amount_minor").unwrap().query_map([&id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), vec![-300000, -1850, 300000]);
        assert_eq!(rows.iter().filter(|r| r.1.is_some()).count(), 1);
        let fees = db::tests::cat(&conn, "Fees");
        assert!(rows.iter().any(|r| r.1.as_deref() == Some(fees.as_str())));
        let logged: i64 = conn.query_row("SELECT COUNT(*) FROM sync_log WHERE tbl = 'transactions' AND pk IN (SELECT id FROM transactions WHERE transfer_id = ?1)", [&id], |r| r.get(0)).unwrap();
        assert_eq!(logged, 3);
        // The same message again, and a transfer with the same account twice or an unknown one.
        let again = add_transfer(&mut conn, new("bKash", "Cash", "sms:t1"), 6).unwrap();
        assert_eq!((again["duplicate"].clone(), again["id"].clone()), (json!(true), json!(id)));
        let Err(Fail::Unprocessable(same)) = add_transfer(&mut conn, new("Cash", "cash", "t2"), 6) else { panic!("same account") };
        assert!(same.contains("same account"), "{same}");
        let Err(Fail::Unprocessable(unknown)) = add_transfer(&mut conn, new("Nagad", "Cash", "t3"), 6) else { panic!("unknown") };
        assert!(unknown.contains("bKash"), "{unknown}");
        let count: i64 = conn.query_row("SELECT COUNT(DISTINCT transfer_id) FROM transactions", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn another_currency_needs_received_and_a_bad_amount_is_refused() {
        let mut conn = ledger_with_bkash();
        add_account(&conn, "Dollar", "bank", "USD", Some("120"));
        let new = |received: Option<&str>, amount: &str| NewTransfer { from: "Cash".into(), to: "Dollar".into(), amount: amount.into(), received: received.map(Into::into), fee: None, date: "2026-12-20".into(), note: "".into(), reference: format!("r{amount}{received:?}") };
        let Err(Fail::Unprocessable(text)) = add_transfer(&mut conn, new(None, "1200"), 5) else { panic!("needs received") };
        assert!(text.contains("received") && text.contains("USD"), "{text}");
        assert!(add_transfer(&mut conn, new(Some("10"), "1200"), 5).is_ok());
        assert!(add_transfer(&mut conn, new(Some("10"), "-5"), 5).is_err());
        assert!(add_transfer(&mut conn, new(Some("10"), "abc"), 5).is_err());
    }

    #[test]
    fn only_the_doors_own_transfers_are_deleted_with_their_fee() {
        let mut conn = ledger_with_bkash();
        let new = |reference: &str| NewTransfer { from: "bKash".into(), to: "Cash".into(), amount: "500".into(), received: None, fee: Some("10".into()), date: "2026-12-20".into(), note: "".into(), reference: reference.into() };
        let mine = add_transfer(&mut conn, new("sms:x"), 5).unwrap()["id"].as_str().unwrap().to_string();
        let ids: Vec<String> = accounts_ids(&conn);
        let theirs = db::save_transfer(&mut conn, db::TransferInput { transfer_id: None, from: ids[0].clone(), to: ids[1].clone(), amount: "40".into(), received: None, fee: None, date: "2026-12-20".into(), note: "".into() }, 5).unwrap().transfer_id;
        assert_eq!(remove_transfer(&mut conn, &theirs), Err(Fail::NotFound));
        assert_eq!(remove_transfer(&mut conn, "nothing"), Err(Fail::NotFound));
        // A single transaction's id isn't a transfer's.
        let single = add(&mut conn, tx("bKash", "-5", "sms:s"), 5).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(remove_transfer(&mut conn, &single), Err(Fail::NotFound));
        assert_eq!(remove(&mut conn, &mine), Err(Fail::NotFound));
        assert!(remove_transfer(&mut conn, &mine).is_ok());
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM transactions WHERE transfer_id = ?1", [&mine], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        let other: i64 = conn.query_row("SELECT COUNT(*) FROM transactions WHERE transfer_id = ?1", [&theirs], |r| r.get(0)).unwrap();
        assert_eq!(other, 2);
        assert_eq!(remove_transfer(&mut conn, &mine), Err(Fail::NotFound));
    }

    fn accounts_ids(conn: &Connection) -> Vec<String> {
        let all = db::accounts(conn).unwrap();
        ["Cash", "bKash"].iter().map(|n| all.iter().find(|a| a.name == *n).unwrap().id.clone()).collect()
    }
}
