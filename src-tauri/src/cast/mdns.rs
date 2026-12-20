//! Bonjour (mDNS) adverts: `_googlecast._tcp` so VLC's "Play on…" lists Zazabor, and
//! `_zazabor-mirror._tcp` so the Zazabor Link phone app finds the PC. Runs alongside Avahi.
//!
//! The Cast advert is answered here by hand, not by mdns-sd. VLC's mDNS library (libmicrodns)
//! reads a reply's records in reverse, and VLC only takes a device's TXT (`fn` its name, `ca` "can
//! show video") after its SRV: so the TXT has to come before the SRV in the reply, as a Chromecast
//! sends it. mdns-sd puts the SRV first, and VLC then listed Zazabor by its id, as audio only, and
//! cast sound with no picture.

use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::Settings;

pub const MIRROR_TYPE: &str = "_zazabor-mirror._tcp.local.";

static DAEMON: Mutex<Option<ServiceDaemon>> = Mutex::new(None);

pub fn start(generation: u64, settings: &Settings, cast_port: Option<u16>, mirror_port: Option<u16>) -> Result<(), String> {
    stop();
    let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
    // Docker, VPN and VM bridges never lead to a phone; announcing there only adds noise.
    let virtual_ifs: Vec<IfKind> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| super::is_virtual(&i.name))
        .map(|i| IfKind::Name(i.name))
        .collect();
    if !virtual_ifs.is_empty() {
        let _ = daemon.disable_interface(virtual_ifs);
    }
    let id: String = settings.id.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase();
    let short = &id[..id.len().min(8)];
    let host = format!("zazabor-{short}.local.");
    let mut errors = Vec::new();
    if let Some(port) = cast_port {
        let advert = CastAdvert::new(&id, &settings.name, &host, port);
        if let Err(e) = cast_start(generation, advert) {
            errors.push(format!("Cast: {e}"));
        }
    }
    if let Some(port) = mirror_port {
        let txt: HashMap<String, String> = [("name", settings.name.as_str()), ("id", id.as_str()), ("v", "1")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        match ServiceInfo::new(MIRROR_TYPE, &instance_name(&settings.name, short), &host, "", port, Some(txt)) {
            Ok(info) => {
                if let Err(e) = daemon.register(info.enable_addr_auto()) {
                    errors.push(format!("mirroring: {e}"));
                }
            }
            Err(e) => errors.push(format!("mirroring: {e}")),
        }
    }
    *DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(daemon);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// An mDNS instance name: the user's name, without dots, at most 63 bytes.
fn instance_name(name: &str, short: &str) -> String {
    let clean: String = name.chars().map(|c| if c == '.' { ' ' } else { c }).collect();
    let mut out = clean.trim().to_string();
    if out.is_empty() {
        out = format!("Zazabor {short}");
    }
    while out.len() > 63 {
        out.pop();
    }
    out
}

/// Withdraws the adverts (sends goodbyes).
pub fn stop() {
    if let Some(daemon) = DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = daemon.shutdown();
    }
    if let Some(advert) = CAST.lock().unwrap_or_else(|e| e.into_inner()).take() {
        for ip in super::local_addresses() {
            if let Ok(socket) = send_socket(ip) {
                let _ = socket.send_to(&advert.response(ip, 0, 0), SocketAddrV4::new(GROUP, PORT));
            }
        }
    }
}

// ---- the Cast advert -----------------------------------------------------------------------

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;
const SERVICE: [&str; 3] = ["_googlecast", "_tcp", "local"];
const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;
const A: u16 = 1;
const ANY: u16 = 255;

static CAST: Mutex<Option<CastAdvert>> = Mutex::new(None);

#[derive(Clone)]
struct CastAdvert {
    /// One label: `Zazabor-<id>`.
    instance: String,
    /// `zazabor-<short id>.local`, without the final dot.
    host: String,
    port: u16,
    txt: Vec<String>,
}

impl CastAdvert {
    fn new(id: &str, name: &str, host: &str, port: u16) -> CastAdvert {
        let mut name = name.to_string();
        while name.len() > 250 {
            name.pop();
        }
        let txt = [
            ("id", id),
            ("cd", id),
            ("rm", ""),
            ("ve", "05"),
            ("md", "Zazabor"),
            ("ic", "/setup/icon.png"),
            ("fn", name.as_str()),
            // Video (0x01) and audio (0x04) out: without the 0x01 VLC sends sound only.
            ("ca", "4101"),
            ("st", "0"),
            ("bs", "FA8F00000000"),
            ("nf", "1"),
            ("rs", ""),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
        CastAdvert { instance: format!("Zazabor-{id}"), host: host.trim_end_matches('.').to_string(), port, txt }
    }

    fn instance_name(&self) -> String {
        format!("{}.{}", self.instance, SERVICE.join("."))
    }

    /// Whether a question is about this advert.
    fn answers(&self, name: &str, qtype: u16) -> bool {
        let service = SERVICE.join(".");
        (name.eq_ignore_ascii_case(&service) && matches!(qtype, PTR | ANY))
            || (name.eq_ignore_ascii_case(&self.instance_name()) && matches!(qtype, TXT | SRV | ANY))
            || (name.eq_ignore_ascii_case(&self.host) && matches!(qtype, A | ANY))
    }

    /// The reply, in the order a Chromecast sends it: PTR, then TXT, SRV and A (`ttl` 0 says goodbye).
    fn response(&self, ip: Ipv4Addr, id: u16, ttl: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        for v in [id, 0x8400, 0, 1, 0, 3] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        let instance: Vec<&str> = std::iter::once(self.instance.as_str()).chain(SERVICE).collect();
        let host: Vec<&str> = self.host.split('.').collect();
        // The PTR is shared (no cache-flush bit); the rest belong to this PC alone.
        record(&mut out, &SERVICE, PTR, 0x0001, ttl.min(120), |d| put_name(d, &instance));
        record(&mut out, &instance, TXT, 0x8001, ttl, |d| {
            for entry in &self.txt {
                d.push(entry.len() as u8);
                d.extend_from_slice(entry.as_bytes());
            }
        });
        record(&mut out, &instance, SRV, 0x8001, ttl.min(120), |d| {
            d.extend_from_slice(&[0, 0, 0, 0]);
            d.extend_from_slice(&self.port.to_be_bytes());
            put_name(d, &host);
        });
        record(&mut out, &host, A, 0x8001, ttl.min(120), |d| d.extend_from_slice(&ip.octets()));
        out
    }
}

fn put_name(out: &mut Vec<u8>, labels: &[&str]) {
    for label in labels {
        let bytes = &label.as_bytes()[..label.len().min(63)];
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0);
}

fn record(out: &mut Vec<u8>, name: &[&str], rtype: u16, class: u16, ttl: u32, data: impl FnOnce(&mut Vec<u8>)) {
    put_name(out, name);
    out.extend_from_slice(&rtype.to_be_bytes());
    out.extend_from_slice(&class.to_be_bytes());
    out.extend_from_slice(&ttl.to_be_bytes());
    let mut rdata = Vec::new();
    data(&mut rdata);
    out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    out.extend_from_slice(&rdata);
}

/// A name at `at` (following compression pointers), and the offset just past it.
fn read_name(buf: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *buf.get(at)? as usize;
        if len == 0 {
            return Some((labels.join("."), end.unwrap_or(at + 1)));
        }
        if len & 0xC0 == 0xC0 {
            end.get_or_insert(at + 2);
            at = ((len & 0x3F) << 8) | *buf.get(at + 1)? as usize;
            continue;
        }
        labels.push(String::from_utf8_lossy(buf.get(at + 1..at + 1 + len)?).into_owned());
        at += 1 + len;
    }
    None
}

/// A query's id and questions (name, type); None for a reply or a broken packet.
fn questions(buf: &[u8]) -> Option<(u16, Vec<(String, u16)>)> {
    let word = |at: usize| Some(u16::from_be_bytes([*buf.get(at)?, *buf.get(at + 1)?]));
    if word(2)? & 0x8000 != 0 {
        return None;
    }
    let mut at = 12;
    let mut out = Vec::new();
    for _ in 0..word(4)?.min(32) {
        let (name, next) = read_name(buf, at)?;
        out.push((name, word(next)?));
        at = next + 4;
    }
    Some((word(0)?, out))
}

fn send_socket(ip: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.set_multicast_if_v4(&ip)?;
    socket.set_multicast_ttl_v4(255)?;
    socket.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    Ok(socket.into())
}

/// Answers questions about the Cast advert until the receiver stops, announcing it at the start.
fn cast_start(generation: u64, advert: CastAdvert) -> Result<(), String> {
    let socket = send_socket(Ipv4Addr::UNSPECIFIED).map_err(|e| format!("port 5353: {e}"))?;
    let mut joined = false;
    for ip in super::local_addresses() {
        joined |= socket.join_multicast_v4(&GROUP, &ip).is_ok();
    }
    if !joined {
        socket.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED).map_err(|e| e.to_string())?;
    }
    socket.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e| e.to_string())?;
    *CAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(advert.clone());
    std::thread::Builder::new()
        .name("cast-mdns".into())
        .spawn(move || {
            let announce = |socket: &UdpSocket| {
                for ip in super::local_addresses() {
                    let _ = SockRef::from(socket).set_multicast_if_v4(&ip);
                    let _ = socket.send_to(&advert.response(ip, 0, 4500), SocketAddrV4::new(GROUP, PORT));
                }
            };
            let started = Instant::now();
            let mut announced = 0;
            let mut buf = [0u8; 9000];
            while super::alive(generation) {
                // Three announcements a second apart, as RFC 6762 asks.
                if announced < 3 && started.elapsed() >= Duration::from_secs(announced) {
                    announce(&socket);
                    announced += 1;
                }
                let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut buf) else { continue };
                let Some((id, asked)) = questions(&buf[..n]) else { continue };
                if !asked.iter().any(|(name, qtype)| advert.answers(name, *qtype)) {
                    continue;
                }
                let ip = match super::address_towards(IpAddr::V4(*from.ip())) {
                    Some(IpAddr::V4(ip)) => ip,
                    _ => continue,
                };
                if from.port() == PORT {
                    let _ = SockRef::from(&socket).set_multicast_if_v4(&ip);
                    let _ = socket.send_to(&advert.response(ip, 0, 4500), SocketAddrV4::new(GROUP, PORT));
                } else {
                    // A one-shot query from another port gets its answer back directly.
                    let _ = socket.send_to(&advert.response(ip, id, 10), from);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a reply's records as libmicrodns does: newest first.
    fn records_as_vlc_reads_them(reply: &[u8]) -> Vec<(u16, String, Vec<u8>)> {
        let count = u16::from_be_bytes([reply[6], reply[7]]) + u16::from_be_bytes([reply[10], reply[11]]);
        let mut at = 12;
        let mut out = Vec::new();
        for _ in 0..count {
            let (name, next) = read_name(reply, at).unwrap();
            let rtype = u16::from_be_bytes([reply[next], reply[next + 1]]);
            let len = u16::from_be_bytes([reply[next + 8], reply[next + 9]]) as usize;
            out.push((rtype, name, reply[next + 10..next + 10 + len].to_vec()));
            at = next + 10 + len;
        }
        out.reverse();
        out
    }

    #[test]
    fn vlc_reads_the_name_and_video_support() {
        let advert = CastAdvert::new("5f29603a49f9421a", "Zazabor on desk", "zazabor-5f29603a.local.", 8009);
        let reply = advert.response(Ipv4Addr::new(192, 168, 0, 105), 0, 4500);
        let records = records_as_vlc_reads_them(&reply);
        // VLC (modules/services_discovery/microdns.c) takes a TXT only once it has seen the SRV.
        let srv = records.iter().position(|r| r.0 == SRV).unwrap();
        let txt = records.iter().position(|r| r.0 == TXT).unwrap();
        assert!(srv < txt, "VLC would miss the TXT and cast sound only");
        let txt = String::from_utf8_lossy(&records[txt].2).into_owned();
        assert!(txt.contains("fn=Zazabor on desk") && txt.contains("ca=4101") && txt.contains("md=Zazabor"), "{txt}");
        let srv = &records[srv].2;
        assert_eq!(u16::from_be_bytes([srv[4], srv[5]]), 8009);
        assert_eq!(records.iter().find(|r| r.0 == A).unwrap().2, vec![192, 168, 0, 105]);
        assert_eq!(records.iter().find(|r| r.0 == PTR).unwrap().1, "_googlecast._tcp.local");
    }

    #[test]
    fn answers_questions_about_itself() {
        let advert = CastAdvert::new("ab12", "Zazabor", "zazabor-ab12.local.", 8009);
        // A PTR question for _googlecast._tcp.local, then one compressed onto it.
        let mut query = vec![0, 7, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        put_name(&mut query, &SERVICE);
        query.extend_from_slice(&[0, 12, 0, 1]);
        query.extend_from_slice(&[12]);
        query.extend_from_slice(b"Zazabor-ab12");
        query.extend_from_slice(&[0xC0, 12, 0, 33, 0x80, 1]);
        let (id, asked) = questions(&query).unwrap();
        assert_eq!(id, 7);
        assert_eq!(asked, vec![("_googlecast._tcp.local".to_string(), PTR), ("Zazabor-ab12._googlecast._tcp.local".to_string(), SRV)]);
        assert!(asked.iter().all(|(n, t)| advert.answers(n, *t)));
        assert!(!advert.answers("_airplay._tcp.local", PTR));
        // Replies are not questions.
        assert!(questions(&advert.response(Ipv4Addr::LOCALHOST, 0, 120)).is_none());
    }

    #[test]
    fn instance_names_are_valid() {
        assert_eq!(instance_name("Zazabor on desk.local", "ab"), "Zazabor on desk local");
        assert_eq!(instance_name("  ", "ab"), "Zazabor ab");
        assert!(instance_name(&"é".repeat(60), "ab").len() <= 63);
    }
}
