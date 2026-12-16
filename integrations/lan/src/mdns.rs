//! Just enough multicast DNS to browse for services: send PTR queries, collect the
//! PTR/SRV/TXT/A answers for a moment, and resolve them into addresses.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use anyhow::Result;
use tokio::net::UdpSocket;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;

const T_A: u16 = 1;
const T_PTR: u16 = 12;
const T_TXT: u16 = 16;
const T_SRV: u16 = 33;

/// One resolved service instance.
#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    /// Service type, e.g. `_wled._tcp.local`.
    pub service: String,
    /// Instance label, e.g. `shelly1-a4cf12f45a3b`.
    pub instance: String,
    pub addr: SocketAddr,
    pub txt: HashMap<String, String>,
}

/// Build a query asking for PTR records of each service type.
pub fn query(services: &[&str]) -> Vec<u8> {
    let mut p = vec![0, 0, 0, 0, 0, services.len() as u8, 0, 0, 0, 0, 0, 0];
    for s in services {
        for label in s.trim_end_matches('.').split('.') {
            p.push(label.len() as u8);
            p.extend_from_slice(label.as_bytes());
        }
        p.push(0);
        p.extend_from_slice(&T_PTR.to_be_bytes());
        p.extend_from_slice(&1u16.to_be_bytes()); // IN
    }
    p
}

#[derive(Debug)]
enum Rdata {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(HashMap<String, String>),
    A(Ipv4Addr),
}

#[derive(Debug)]
struct Record {
    name: String,
    data: Rdata,
}

fn read_name(p: &[u8], mut i: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *p.get(i)? as usize;
        match len {
            0 => {
                return Some((labels.join("."), end.unwrap_or(i + 1)));
            }
            l if l & 0xC0 == 0xC0 => {
                let ptr = ((l & 0x3F) << 8) | *p.get(i + 1)? as usize;
                end.get_or_insert(i + 2);
                i = ptr;
            }
            l => {
                labels.push(String::from_utf8_lossy(p.get(i + 1..i + 1 + l)?).into_owned());
                i += 1 + l;
            }
        }
    }
    None
}

fn u16_at(p: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(i)?, *p.get(i + 1)?]))
}

/// Parse all resource records of a response. Malformed packets yield what was readable.
fn parse(p: &[u8]) -> Vec<Record> {
    let mut out = Vec::new();
    let Some(flags) = u16_at(p, 2) else { return out };
    if flags & 0x8000 == 0 {
        return out; // a query, not a response
    }
    let (Some(qd), Some(an), Some(ns), Some(ar)) = (u16_at(p, 4), u16_at(p, 6), u16_at(p, 8), u16_at(p, 10)) else { return out };
    let mut i = 12;
    for _ in 0..qd {
        let Some((_, j)) = read_name(p, i) else { return out };
        i = j + 4;
    }
    for _ in 0..(an as usize + ns as usize + ar as usize) {
        let Some((name, j)) = read_name(p, i) else { return out };
        let (Some(rtype), Some(len)) = (u16_at(p, j), u16_at(p, j + 8)) else { return out };
        let start = j + 10;
        let end = start + len as usize;
        let Some(rd) = p.get(start..end) else { return out };
        let data = match rtype {
            T_PTR => read_name(p, start).map(|(n, _)| Rdata::Ptr(n)),
            T_SRV => match (u16_at(p, start + 4), read_name(p, start + 6)) {
                (Some(port), Some((target, _))) => Some(Rdata::Srv { port, target }),
                _ => None,
            },
            T_TXT => {
                let mut txt = HashMap::new();
                let mut k = 0;
                while k < rd.len() {
                    let l = rd[k] as usize;
                    if let Some(s) = rd.get(k + 1..k + 1 + l).filter(|s| !s.is_empty()) {
                        let s = String::from_utf8_lossy(s);
                        let (key, val) = s.split_once('=').unwrap_or((&s, ""));
                        txt.insert(key.to_ascii_lowercase(), val.to_string());
                    }
                    k += 1 + l;
                }
                Some(Rdata::Txt(txt))
            }
            T_A if rd.len() == 4 => Some(Rdata::A(Ipv4Addr::new(rd[0], rd[1], rd[2], rd[3]))),
            _ => None,
        };
        if let Some(data) = data {
            out.push(Record { name: name.to_ascii_lowercase(), data });
        }
        i = end;
    }
    out
}

/// Accumulates answers from many packets and resolves them into services.
#[derive(Default)]
pub struct Collector {
    ptr: Vec<(String, String)>,
    srv: HashMap<String, (u16, String)>,
    txt: HashMap<String, HashMap<String, String>>,
    a: HashMap<String, Ipv4Addr>,
    /// instance -> source address of the packet that carried its SRV, used when no A record came along
    src: HashMap<String, IpAddr>,
}

impl Collector {
    pub fn add(&mut self, packet: &[u8], from: IpAddr) {
        for r in parse(packet) {
            match r.data {
                Rdata::Ptr(target) => {
                    let target = target.to_ascii_lowercase();
                    if !self.ptr.contains(&(r.name.clone(), target.clone())) {
                        self.ptr.push((r.name, target));
                    }
                }
                Rdata::Srv { port, target } => {
                    self.src.insert(r.name.clone(), from);
                    self.srv.insert(r.name, (port, target.to_ascii_lowercase()));
                }
                Rdata::Txt(t) => {
                    self.txt.insert(r.name, t);
                }
                Rdata::A(ip) => {
                    self.a.insert(r.name, ip);
                }
            }
        }
    }

    pub fn services(&self, wanted: &[&str]) -> Vec<Service> {
        let mut out = Vec::new();
        for (service, instance) in &self.ptr {
            if !wanted.iter().any(|w| w.eq_ignore_ascii_case(service)) {
                continue;
            }
            let Some((port, target)) = self.srv.get(instance) else { continue };
            let ip = match self.a.get(target) {
                Some(ip) => IpAddr::V4(*ip),
                None => match self.src.get(instance) {
                    Some(ip) => *ip,
                    None => continue,
                },
            };
            let label = instance.strip_suffix(&format!(".{service}")).unwrap_or(instance).to_string();
            out.push(Service {
                service: service.clone(),
                instance: label,
                addr: SocketAddr::new(ip, *port),
                txt: self.txt.get(instance).cloned().unwrap_or_default(),
            });
        }
        out
    }
}

/// A socket on the mDNS port, shared with any other responder on this machine, so
/// devices that only answer by multicast are heard too.
fn shared_socket() -> Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    s.set_multicast_ttl_v4(255)?;
    s.set_nonblocking(true)?;
    Ok(s.into())
}

/// Browse for the given service types for `window`, querying twice.
pub async fn browse(services: &[&str], window: Duration) -> Result<Vec<Service>> {
    let sock = match shared_socket() {
        Ok(s) => UdpSocket::from_std(s)?,
        Err(e) => {
            // Fall back to a one-shot query from a random port; responders answer it by unicast.
            tracing::debug!(error = %e, "cannot share the mDNS port; using unicast replies only");
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?
        }
    };
    let q = query(services);
    let dest = SocketAddr::from((GROUP, PORT));
    let mut c = Collector::default();
    let mut buf = vec![0u8; 9000];
    let deadline = tokio::time::Instant::now() + window;
    let mut resend = Some(tokio::time::Instant::now() + window / 3);
    if let Err(e) = sock.send_to(&q, dest).await {
        if e.raw_os_error() == Some(65) {
            // EHOSTUNREACH for local traffic on macOS means Local Network access was denied.
            anyhow::bail!("{e}; on macOS, allow Hydrogen under System Settings > Privacy & Security > Local Network");
        }
        return Err(e.into());
    }
    loop {
        let wake = resend.map_or(deadline, |r| r.min(deadline));
        match tokio::time::timeout_at(wake, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => c.add(&buf[..n], from.ip()),
            Ok(Err(e)) => tracing::debug!(error = %e, "mDNS receive failed"),
            Err(_) if resend.is_some_and(|r| tokio::time::Instant::now() >= r) => {
                resend = None;
                let _ = sock.send_to(&q, dest).await;
            }
            Err(_) if tokio::time::Instant::now() >= deadline => break,
            Err(_) => {}
        }
    }
    Ok(c.services(services))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(p: &mut Vec<u8>, n: &str) {
        for l in n.split('.') {
            p.push(l.len() as u8);
            p.extend_from_slice(l.as_bytes());
        }
        p.push(0);
    }

    fn rr(p: &mut Vec<u8>, n: &[u8], t: u16, data: &[u8]) {
        p.extend_from_slice(n);
        p.extend_from_slice(&t.to_be_bytes());
        p.extend_from_slice(&[0x80, 1, 0, 0, 0, 120]);
        p.extend_from_slice(&(data.len() as u16).to_be_bytes());
        p.extend_from_slice(data);
    }

    #[test]
    fn query_layout() {
        let q = query(&["_wled._tcp.local"]);
        assert_eq!(&q[4..6], &[0, 1]);
        assert_eq!(&q[12..18], b"\x05_wled");
        assert_eq!(&q[q.len() - 4..], &[0, 12, 0, 1]);
    }

    #[test]
    fn resolves_a_response_with_compression() {
        let mut p = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
        // PTR _wled._tcp.local -> desk._wled._tcp.local
        let svc_off = p.len();
        let mut svc = Vec::new();
        name(&mut svc, "_wled._tcp.local");
        let inst_off = svc_off + svc.len() + 10;
        let mut inst = vec![4];
        inst.extend_from_slice(b"Desk");
        inst.extend_from_slice(&[0xC0, svc_off as u8]);
        rr(&mut p, &svc, T_PTR, &inst);
        // SRV desk -> wled-desk.local:80
        let mut srv = vec![0, 0, 0, 0, 0, 80];
        let mut host = Vec::new();
        name(&mut host, "wled-desk.local");
        srv.extend_from_slice(&host);
        rr(&mut p, &[0xC0, inst_off as u8], T_SRV, &srv);
        // TXT
        rr(&mut p, &[0xC0, inst_off as u8], T_TXT, b"\x10mac=aabbccddeeff");
        // A
        rr(&mut p, &host, T_A, &[192, 168, 1, 40]);

        let mut c = Collector::default();
        c.add(&p, "192.168.1.99".parse().unwrap());
        let s = c.services(&["_wled._tcp.local"]);
        assert_eq!(s.len(), 1, "{:?}", parse(&p));
        assert_eq!(s[0].instance, "desk");
        assert_eq!(s[0].addr, "192.168.1.40:80".parse().unwrap());
        assert_eq!(s[0].txt["mac"], "aabbccddeeff");
    }

    #[test]
    fn garbage_does_not_panic() {
        for p in [&[][..], &[0, 0, 0x84, 0, 0, 0, 0, 5, 0, 0, 0, 0][..], &[0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0xC0, 12][..]] {
            let mut c = Collector::default();
            c.add(p, "10.0.0.1".parse().unwrap());
            assert!(c.services(&["_x._tcp.local"]).is_empty());
        }
    }
}
