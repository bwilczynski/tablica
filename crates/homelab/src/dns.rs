//! A minimal DNS client: one `A` query over UDP, sent straight to a given server.
//! Just enough for the Pi-hole check; no caching, no TCP, no EDNS.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};

const TYPE_A: u16 = 1;
const TYPE_CNAME: u16 = 5;
const CLASS_IN: u16 = 1;
const NXDOMAIN: u8 = 3;
/// Header flags of the query: a standard query, recursion desired.
const QUERY_FLAGS: u16 = 0x0100;
const MAX_NAME: usize = 255;
const MAX_LABEL: usize = 63;
const MAX_JUMPS: usize = 64;
/// Enough for an `A` answer; larger replies set TC and are rejected.
const RECV_BUF: usize = 1232;

/// `name` in wire format: length-prefixed labels and a zero byte.
pub fn encode_name(name: &str) -> Result<Vec<u8>, String> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.is_empty() {
        return Err("empty name".into());
    }
    if !name.is_ascii() {
        return Err("not ASCII".into());
    }
    let mut out = Vec::with_capacity(name.len() + 2);
    for label in name.split('.') {
        if label.is_empty() {
            return Err("empty label".into());
        }
        if label.len() > MAX_LABEL {
            return Err(format!("label over {MAX_LABEL} bytes"));
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    if out.len() > MAX_NAME {
        return Err(format!("name over {MAX_NAME} bytes"));
    }
    Ok(out)
}

/// An `A` / `IN` query for `qname` (wire format).
pub fn query(id: u16, qname: &[u8]) -> Vec<u8> {
    let mut q = Vec::with_capacity(12 + qname.len() + 4);
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&QUERY_FLAGS.to_be_bytes());
    q.extend_from_slice(&1u16.to_be_bytes());
    q.extend_from_slice(&[0; 6]);
    q.extend_from_slice(qname);
    q.extend_from_slice(&TYPE_A.to_be_bytes());
    q.extend_from_slice(&CLASS_IN.to_be_bytes());
    q
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// NOERROR: the addresses of the queried name or its CNAME chain.
    Addrs(Vec<Ipv4Addr>),
    Rcode(u8),
}

fn u16_at(p: &[u8], pos: usize) -> Result<u16, String> {
    p.get(pos..pos + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| "truncated".to_string())
}

/// The name at `pos`, lower-cased in wire format, and where the record goes on
/// (right after the first pointer, if any).
fn read_name(p: &[u8], mut pos: usize) -> Result<(Vec<u8>, usize), String> {
    let mut name = Vec::new();
    let mut resume = None;
    let mut jumps = 0;
    loop {
        let len = *p.get(pos).ok_or("truncated name")? as usize;
        match len & 0xC0 {
            0x00 if len == 0 => {
                name.push(0);
                return Ok((name, resume.unwrap_or(pos + 1)));
            }
            0x00 => {
                let label = p.get(pos + 1..pos + 1 + len).ok_or("truncated name")?;
                name.push(len as u8);
                name.extend(label.iter().map(u8::to_ascii_lowercase));
                if name.len() >= MAX_NAME {
                    return Err("name too long".into());
                }
                pos += 1 + len;
            }
            0xC0 => {
                let target = (u16_at(p, pos)? & 0x3FFF) as usize;
                resume.get_or_insert(pos + 2);
                jumps += 1;
                if jumps > MAX_JUMPS {
                    return Err("compression loop".into());
                }
                // Pointers refer back to an earlier name, never forward.
                if target >= pos {
                    return Err("pointer not backwards".into());
                }
                pos = target;
            }
            _ => return Err("bad label type".into()),
        }
    }
}

/// Reads a reply to the query `id` for `qname`. `Ok(None)`: not a reply to it.
pub fn parse(id: u16, qname: &[u8], p: &[u8]) -> Result<Option<Reply>, String> {
    if p.len() < 12 {
        return Err("short header".into());
    }
    let flags = u16_at(p, 2)?;
    let is_reply = flags & 0x8000 != 0;
    let opcode = (flags >> 11) & 0xF;
    if u16_at(p, 0)? != id || !is_reply || opcode != 0 || u16_at(p, 4)? != 1 {
        return Ok(None);
    }
    let (name, mut pos) = read_name(p, 12)?;
    let (qtype, qclass) = (u16_at(p, pos)?, u16_at(p, pos + 2)?);
    pos += 4;
    if !name.eq_ignore_ascii_case(qname) || qtype != TYPE_A || qclass != CLASS_IN {
        return Ok(None);
    }
    if flags & 0x0200 != 0 {
        return Err("truncated (TC)".into());
    }
    let rcode = (flags & 0xF) as u8;
    if rcode != 0 {
        return Ok(Some(Reply::Rcode(rcode)));
    }
    // Collect first, then follow the chain: servers don't always put a CNAME
    // before the records of its target.
    let mut a_records = Vec::new();
    let mut cnames = Vec::new();
    for _ in 0..u16_at(p, 6)? {
        let (owner, at) = read_name(p, pos)?;
        let (rtype, class) = (u16_at(p, at)?, u16_at(p, at + 2)?);
        let rdlen = u16_at(p, at + 8)? as usize;
        let start = at + 10;
        let end = start + rdlen;
        let rdata = p.get(start..end).ok_or("truncated record")?;
        match (rtype, class) {
            (TYPE_A, CLASS_IN) if rdlen == 4 => {
                a_records.push((owner, Ipv4Addr::new(rdata[0], rdata[1], rdata[2], rdata[3])))
            }
            (TYPE_CNAME, CLASS_IN) => {
                let (target, after) = read_name(p, start)?;
                if after != end {
                    return Err("CNAME length mismatch".into());
                }
                cnames.push((owner, target));
            }
            _ => {}
        }
        pos = end;
    }
    let mut chain = vec![name];
    while let Some((_, target)) = cnames.iter().find(|(o, _)| chain.last() == Some(o)) {
        if chain.contains(target) {
            break;
        }
        chain.push(target.clone());
    }
    let addrs = a_records
        .into_iter()
        .filter(|(owner, _)| chain.contains(owner))
        .map(|(_, ip)| ip)
        .collect();
    Ok(Some(Reply::Addrs(addrs)))
}

#[derive(Clone, Copy, Debug)]
pub struct Retry {
    pub tries: u32,
    /// Per try.
    pub timeout: Duration,
}

#[derive(Debug, PartialEq)]
pub enum LookupError {
    Timeout,
    Rcode(u8),
    Malformed(String),
    BadName(String),
    Io(String),
}

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str("no answer"),
            Self::Rcode(r) => {
                let name = match r {
                    1 => " (FORMERR)",
                    2 => " (SERVFAIL)",
                    4 => " (NOTIMP)",
                    5 => " (REFUSED)",
                    _ => "",
                };
                write!(f, "rcode {r}{name}")
            }
            Self::Malformed(e) => write!(f, "bad reply: {e}"),
            Self::BadName(e) => write!(f, "bad name: {e}"),
            Self::Io(e) => write!(f, "socket: {e}"),
        }
    }
}

/// The `A` addresses of `name`, asked of `server` only. NXDOMAIN is an empty
/// list; anything else that is not an answer is retried up to `retry.tries`.
pub async fn lookup_a(
    server: SocketAddr,
    name: &str,
    retry: Retry,
) -> Result<Vec<Ipv4Addr>, LookupError> {
    let qname = encode_name(name).map_err(LookupError::BadName)?;
    let mut last = LookupError::Timeout;
    for _ in 0..retry.tries.max(1) {
        match try_once(server, &qname, retry.timeout).await {
            Ok(Reply::Addrs(a)) => return Ok(a),
            Ok(Reply::Rcode(NXDOMAIN)) => return Ok(Vec::new()),
            Ok(Reply::Rcode(r)) => last = LookupError::Rcode(r),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// One query; `timeout` covers all of it, from opening the socket on.
async fn try_once(
    server: SocketAddr,
    qname: &[u8],
    timeout: Duration,
) -> Result<Reply, LookupError> {
    bounded(timeout, exchange(server, qname)).await
}

/// Runs a whole try, socket setup included, under one deadline.
async fn bounded(
    timeout: Duration,
    attempt: impl std::future::Future<Output = Result<Reply, LookupError>>,
) -> Result<Reply, LookupError> {
    timeout_at(Instant::now() + timeout, attempt)
        .await
        .unwrap_or(Err(LookupError::Timeout))
}

async fn exchange(server: SocketAddr, qname: &[u8]) -> Result<Reply, LookupError> {
    let io = |e: std::io::Error| LookupError::Io(e.to_string());
    let bind: SocketAddr = if server.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let sock = UdpSocket::bind(bind).await.map_err(io)?;
    // Connected: the OS drops datagrams from any other address.
    sock.connect(server).await.map_err(io)?;
    let id: u16 = rand::random();
    sock.send(&query(id, qname)).await.map_err(io)?;
    let mut buf = [0u8; RECV_BUF];
    loop {
        let n = sock.recv(&mut buf).await.map_err(io)?;
        match parse(id, qname, &buf[..n]) {
            Ok(Some(reply)) => return Ok(reply),
            Ok(None) => continue,
            Err(e) => return Err(LookupError::Malformed(e)),
        }
    }
}

/// A scripted DNS server on `127.0.0.1`, for tests.
#[cfg(test)]
pub(crate) mod fake {
    use std::collections::HashMap;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::{Arc, Mutex};

    use tokio::net::UdpSocket;

    use super::{CLASS_IN, TYPE_A, TYPE_CNAME, encode_name, read_name};

    /// The name used for unrelated records and wrong questions.
    pub const UNRELATED: &str = "unrelated.example";

    #[derive(Clone, Debug)]
    pub enum Action {
        Addrs(Vec<Ipv4Addr>),
        /// CNAME to the target, its A records, then an unrelated owner's A.
        CnameThen(String, Vec<Ipv4Addr>),
        Rcode(u8),
        /// NOERROR with an empty answer section.
        NoData,
        Silent,
        /// A same-ID reply for another question, then the real `Addrs`.
        WrongQuestionThen(Vec<Ipv4Addr>),
        /// A reply with another ID, then the real `Addrs`.
        WrongIdThen(Vec<Ipv4Addr>),
        /// Wrong-ID replies every 20 ms for a second, never the real one.
        WrongIdFlood,
    }

    /// One resource record: owner (wire format, may be a pointer), type, data.
    pub struct Rr {
        pub owner: Vec<u8>,
        pub rtype: u16,
        pub rdata: Vec<u8>,
    }

    /// Pointer to the question's name, at offset 12.
    pub const QNAME_PTR: [u8; 2] = [0xC0, 0x0C];

    pub fn a(owner: &[u8], ip: Ipv4Addr) -> Rr {
        Rr {
            owner: owner.to_vec(),
            rtype: TYPE_A,
            rdata: ip.octets().to_vec(),
        }
    }

    /// A reply packet with `answers`.
    pub fn packet(id: u16, qname: &[u8], rcode: u8, answers: &[Rr]) -> Vec<u8> {
        let mut p = Vec::new();
        p.extend_from_slice(&id.to_be_bytes());
        p.extend_from_slice(&(0x8180u16 | rcode as u16).to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes());
        p.extend_from_slice(&(answers.len() as u16).to_be_bytes());
        p.extend_from_slice(&[0; 4]);
        p.extend_from_slice(qname);
        p.extend_from_slice(&TYPE_A.to_be_bytes());
        p.extend_from_slice(&CLASS_IN.to_be_bytes());
        for rr in answers {
            p.extend_from_slice(&rr.owner);
            p.extend_from_slice(&rr.rtype.to_be_bytes());
            p.extend_from_slice(&CLASS_IN.to_be_bytes());
            p.extend_from_slice(&60u32.to_be_bytes());
            p.extend_from_slice(&(rr.rdata.len() as u16).to_be_bytes());
            p.extend_from_slice(&rr.rdata);
        }
        p
    }

    fn addrs(id: u16, qname: &[u8], ips: &[Ipv4Addr]) -> Vec<u8> {
        let rrs: Vec<Rr> = ips.iter().map(|ip| a(&QNAME_PTR, *ip)).collect();
        packet(id, qname, 0, &rrs)
    }

    /// CNAME qname → target, the target's A records through a pointer to the
    /// CNAME's data, and an unrelated A.
    pub fn cname_then(id: u16, qname: &[u8], target: &str, ips: &[Ipv4Addr]) -> Vec<u8> {
        let target = encode_name(target).unwrap();
        // Header, question, then the CNAME's owner pointer, type, class, TTL, rdlength.
        let target_at = 12 + qname.len() + 4 + 2 + 2 + 2 + 4 + 2;
        let ptr = [0xC0 | (target_at >> 8) as u8, target_at as u8];
        let mut rrs = vec![Rr {
            owner: QNAME_PTR.to_vec(),
            rtype: TYPE_CNAME,
            rdata: target,
        }];
        rrs.extend(ips.iter().map(|ip| a(&ptr, *ip)));
        rrs.push(a(
            &encode_name(UNRELATED).unwrap(),
            Ipv4Addr::new(198, 51, 100, 99),
        ));
        packet(id, qname, 0, &rrs)
    }

    fn text_name(wire: &[u8]) -> String {
        let mut parts = Vec::new();
        let mut i = 0;
        while wire[i] != 0 {
            let len = wire[i] as usize;
            parts.push(String::from_utf8_lossy(&wire[i + 1..i + 1 + len]).into_owned());
            i += 1 + len;
        }
        parts.join(".")
    }

    pub type Counts = Arc<Mutex<HashMap<String, usize>>>;

    /// Answers each query by its name from `script` (one action per try, the
    /// last repeating; unscripted names are silent) and counts queries per name.
    pub async fn serve(script: HashMap<&str, Vec<Action>>) -> (SocketAddr, Counts) {
        let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let addr = sock.local_addr().unwrap();
        let counts: Counts = Arc::default();
        let script: HashMap<String, Vec<Action>> = script
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let seen = counts.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            loop {
                let Ok((n, from)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                let q = &buf[..n];
                let id = u16::from_be_bytes([q[0], q[1]]);
                let (qname, _) = read_name(q, 12).unwrap();
                let name = text_name(&qname);
                let n_seen = {
                    let mut c = seen.lock().unwrap();
                    let e = c.entry(name.clone()).or_insert(0);
                    *e += 1;
                    *e
                };
                let Some(actions) = script.get(&name) else {
                    continue;
                };
                let action = &actions[(n_seen - 1).min(actions.len() - 1)];
                let replies = match action {
                    Action::Addrs(ips) => vec![addrs(id, &qname, ips)],
                    Action::CnameThen(t, ips) => vec![cname_then(id, &qname, t, ips)],
                    Action::Rcode(r) => vec![packet(id, &qname, *r, &[])],
                    Action::NoData => vec![packet(id, &qname, 0, &[])],
                    Action::Silent => vec![],
                    Action::WrongQuestionThen(ips) => {
                        let other = encode_name(UNRELATED).unwrap();
                        vec![
                            addrs(id, &other, &[Ipv4Addr::new(198, 51, 100, 99)]),
                            addrs(id, &qname, ips),
                        ]
                    }
                    Action::WrongIdFlood => {
                        let (sock, wrong) = (sock.clone(), addrs(id ^ 0xFFFF, &qname, &[]));
                        tokio::spawn(async move {
                            for _ in 0..50 {
                                let _ = sock.send_to(&wrong, from).await;
                                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                            }
                        });
                        vec![]
                    }
                    Action::WrongIdThen(ips) => vec![
                        addrs(id ^ 0xFFFF, &qname, &[Ipv4Addr::new(198, 51, 100, 99)]),
                        addrs(id, &qname, ips),
                    ],
                };
                for r in replies {
                    let _ = sock.send_to(&r, from).await;
                }
            }
        });
        (addr, counts)
    }

    pub fn count(counts: &Counts, name: &str) -> usize {
        counts.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::fake::{self, Action, QNAME_PTR, Rr, a, packet};
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 10);
    const IP2: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 11);

    fn qname() -> Vec<u8> {
        encode_name("example.com").unwrap()
    }

    fn fast(tries: u32, ms: u64) -> Retry {
        Retry {
            tries,
            timeout: Duration::from_millis(ms),
        }
    }

    #[test]
    fn encode_name_rejects_bad_names() {
        let long_label = format!("{}.example", "a".repeat(64));
        let long_name = vec!["a".repeat(63); 4].join(".") + ".example";
        for bad in ["", ".", "a..b", &long_label, &long_name, "zażółć.example"] {
            assert!(encode_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(encode_name("example.com.").unwrap(), qname());
    }

    #[test]
    fn query_matches_wire_format() {
        let q = query(0x1234, &qname());
        let mut want = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        want.extend_from_slice(b"\x07example\x03com\x00");
        want.extend_from_slice(&[0, 1, 0, 1]);
        assert_eq!(q, want);
    }

    #[test]
    fn parses_a_records() {
        let p = packet(7, &qname(), 0, &[a(&QNAME_PTR, IP), a(&QNAME_PTR, IP2)]);
        assert_eq!(
            parse(7, &qname(), &p).unwrap(),
            Some(Reply::Addrs(vec![IP, IP2]))
        );
    }

    #[test]
    fn follows_cname_chain_with_compression() {
        let p = fake::cname_then(7, &qname(), "edge.example", &[IP]);
        assert_eq!(
            parse(7, &qname(), &p).unwrap(),
            Some(Reply::Addrs(vec![IP]))
        );
    }

    #[test]
    fn follows_reversed_two_hop_chain() {
        let (one, two) = (
            encode_name("one.example").unwrap(),
            encode_name("two.example").unwrap(),
        );
        let cname = |owner: &[u8], target: &[u8]| Rr {
            owner: owner.to_vec(),
            rtype: TYPE_CNAME,
            rdata: target.to_vec(),
        };
        let p = packet(
            7,
            &qname(),
            0,
            &[a(&two, IP), cname(&one, &two), cname(&QNAME_PTR, &one)],
        );
        assert_eq!(
            parse(7, &qname(), &p).unwrap(),
            Some(Reply::Addrs(vec![IP]))
        );
    }

    #[test]
    fn cname_length_must_match_its_name() {
        let target = encode_name("edge.example").unwrap();
        for rdata in [
            target[..target.len() - 1].to_vec(),
            [target.clone(), vec![0]].concat(),
        ] {
            let p = packet(
                7,
                &qname(),
                0,
                &[
                    Rr {
                        owner: QNAME_PTR.to_vec(),
                        rtype: TYPE_CNAME,
                        rdata,
                    },
                    a(&target, IP),
                ],
            );
            assert!(parse(7, &qname(), &p).is_err());
        }
    }

    #[test]
    fn ignores_unrelated_owner() {
        let other = encode_name(fake::UNRELATED).unwrap();
        let p = packet(7, &qname(), 0, &[a(&other, IP)]);
        assert_eq!(parse(7, &qname(), &p).unwrap(), Some(Reply::Addrs(vec![])));
    }

    #[test]
    fn parses_nxdomain_and_servfail() {
        for r in [3, 2] {
            let p = packet(7, &qname(), r, &[]);
            assert_eq!(parse(7, &qname(), &p).unwrap(), Some(Reply::Rcode(r)));
        }
    }

    #[test]
    fn question_match_is_case_insensitive() {
        let upper = encode_name("EXAMPLE.Com").unwrap();
        let p = packet(7, &upper, 0, &[a(&QNAME_PTR, IP)]);
        assert_eq!(
            parse(7, &qname(), &p).unwrap(),
            Some(Reply::Addrs(vec![IP]))
        );
    }

    #[test]
    fn ignores_mismatched_id() {
        let p = packet(8, &qname(), 0, &[a(&QNAME_PTR, IP)]);
        assert_eq!(parse(7, &qname(), &p).unwrap(), None);
    }

    #[test]
    fn ignores_wrong_question() {
        let other = encode_name(fake::UNRELATED).unwrap();
        let p = packet(7, &other, 0, &[a(&QNAME_PTR, IP)]);
        assert_eq!(parse(7, &qname(), &p).unwrap(), None);
        // Same name, another type.
        let mut p = packet(7, &qname(), 0, &[]);
        let qtype_at = 12 + qname().len();
        p[qtype_at + 1] = 28;
        assert_eq!(parse(7, &qname(), &p).unwrap(), None);
    }

    #[test]
    fn ignores_query_echo() {
        assert_eq!(parse(7, &qname(), &query(7, &qname())).unwrap(), None);
    }

    #[test]
    fn truncated_packet_is_an_error() {
        let full = packet(7, &qname(), 0, &[a(&QNAME_PTR, IP)]);
        assert!(parse(7, &qname(), &full[..11]).is_err());
        assert!(parse(7, &qname(), &full[..12]).is_err());
        assert!(parse(7, &qname(), &full[..full.len() - 2]).is_err());
        let mut tc = full.clone();
        tc[2] |= 0x02;
        assert!(parse(7, &qname(), &tc).is_err());
    }

    #[test]
    fn pointer_loop_is_an_error() {
        let owner_at = (12 + qname().len() + 4) as u8;
        let p = packet(7, &qname(), 0, &[a(&[0xC0, owner_at], IP)]);
        assert!(parse(7, &qname(), &p).is_err());
    }

    #[test]
    fn pointer_past_end_is_an_error() {
        let p = packet(7, &qname(), 0, &[a(&[0xFF, 0xFF], IP)]);
        assert!(parse(7, &qname(), &p).is_err());
        let p = packet(
            7,
            &qname(),
            0,
            &[Rr {
                owner: QNAME_PTR.to_vec(),
                rtype: TYPE_CNAME,
                rdata: vec![0xC0, 0xFF],
            }],
        );
        assert!(parse(7, &qname(), &p).is_err());
    }

    #[test]
    fn forward_pointer_is_an_error() {
        // The first answer's owner points forward, at the second answer's
        // owner: a valid name, but not an earlier one.
        let owner_at = 12 + qname().len() + 4;
        let second_owner_at = (owner_at + 2 + 10 + 4) as u8;
        let p = packet(
            7,
            &qname(),
            0,
            &[a(&[0xC0, second_owner_at], IP), a(&qname(), IP2)],
        );
        assert!(parse(7, &qname(), &p).is_err());
    }

    #[test]
    fn lookup_error_texts() {
        assert_eq!(LookupError::Timeout.to_string(), "no answer");
        assert_eq!(LookupError::Rcode(2).to_string(), "rcode 2 (SERVFAIL)");
        assert_eq!(LookupError::Rcode(9).to_string(), "rcode 9");
    }

    async fn serve(name: &str, actions: Vec<Action>) -> (SocketAddr, fake::Counts) {
        fake::serve(HashMap::from([(name, actions)])).await
    }

    #[tokio::test]
    async fn lookup_retries_then_succeeds() {
        let (addr, counts) =
            serve("example.com", vec![Action::Silent, Action::Addrs(vec![IP])]).await;
        assert_eq!(
            lookup_a(addr, "example.com", fast(3, 200)).await,
            Ok(vec![IP])
        );
        assert_eq!(fake::count(&counts, "example.com"), 2);
    }

    #[tokio::test]
    async fn lookup_times_out() {
        let (addr, counts) = serve("example.com", vec![Action::Silent]).await;
        assert_eq!(
            lookup_a(addr, "example.com", fast(2, 100)).await,
            Err(LookupError::Timeout)
        );
        assert_eq!(fake::count(&counts, "example.com"), 2);
    }

    #[tokio::test]
    async fn lookup_follows_cname() {
        let (addr, _) = serve(
            "example.com",
            vec![Action::CnameThen("edge.example".into(), vec![IP])],
        )
        .await;
        assert_eq!(
            lookup_a(addr, "example.com", fast(1, 500)).await,
            Ok(vec![IP])
        );
    }

    #[tokio::test]
    async fn lookup_skips_wrong_id_and_wrong_question() {
        for action in [
            Action::WrongIdThen(vec![IP]),
            Action::WrongQuestionThen(vec![IP]),
        ] {
            let (addr, counts) = serve("example.com", vec![action]).await;
            assert_eq!(
                lookup_a(addr, "example.com", fast(1, 500)).await,
                Ok(vec![IP])
            );
            assert_eq!(fake::count(&counts, "example.com"), 1);
        }
    }

    #[tokio::test]
    async fn a_try_stuck_before_receiving_times_out() {
        // Stands in for a bind, connect or send that never completes.
        let stuck = std::future::pending::<Result<Reply, LookupError>>();
        assert_eq!(
            bounded(Duration::from_millis(50), stuck).await,
            Err(LookupError::Timeout)
        );
    }

    #[tokio::test]
    async fn wrong_id_flood_does_not_extend_a_try() {
        let (addr, counts) = serve("example.com", vec![Action::WrongIdFlood]).await;
        let started = std::time::Instant::now();
        assert_eq!(
            lookup_a(addr, "example.com", fast(2, 100)).await,
            Err(LookupError::Timeout)
        );
        assert!(started.elapsed() < Duration::from_millis(400));
        assert_eq!(fake::count(&counts, "example.com"), 2);
    }

    #[tokio::test]
    async fn nxdomain_is_empty_not_retried() {
        let (addr, counts) = serve("example.com", vec![Action::Rcode(3)]).await;
        assert_eq!(
            lookup_a(addr, "example.com", fast(3, 200)).await,
            Ok(vec![])
        );
        assert_eq!(fake::count(&counts, "example.com"), 1);
    }

    #[tokio::test]
    async fn servfail_is_retried() {
        let (addr, counts) = serve("example.com", vec![Action::Rcode(2)]).await;
        assert_eq!(
            lookup_a(addr, "example.com", fast(3, 200)).await,
            Err(LookupError::Rcode(2))
        );
        assert_eq!(fake::count(&counts, "example.com"), 3);
    }
}
