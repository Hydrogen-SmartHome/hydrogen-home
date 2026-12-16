//! A minimal HTTP/1.1 JSON client for devices on the local network (plain HTTP, no TLS).

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const TIMEOUT: Duration = Duration::from_secs(4);
const MAX_BODY: usize = 512 * 1024;

pub async fn get(addr: SocketAddr, path: &str) -> Result<Value> {
    request("GET", addr, path, None).await
}

pub async fn post(addr: SocketAddr, path: &str, body: &Value) -> Result<Value> {
    request("POST", addr, path, Some(body)).await
}

pub async fn put(addr: SocketAddr, path: &str, body: &Value) -> Result<Value> {
    request("PUT", addr, path, Some(body)).await
}

pub async fn request(method: &str, addr: SocketAddr, path: &str, body: Option<&Value>) -> Result<Value> {
    tokio::time::timeout(TIMEOUT, exchange(method, addr, path, body)).await.map_err(|_| anyhow!("{addr} timed out"))?
}

async fn exchange(method: &str, addr: SocketAddr, path: &str, body: Option<&Value>) -> Result<Value> {
    let mut s = TcpStream::connect(addr).await.with_context(|| format!("connecting to {addr}"))?;
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nAccept: application/json\r\n");
    if !body.is_empty() || method != "GET" {
        req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    req.push_str(&body);
    s.write_all(req.as_bytes()).await?;
    let mut raw = Vec::new();
    (&mut s).take(MAX_BODY as u64 + 8192).read_to_end(&mut raw).await?;
    parse_response(&raw)
}

pub fn parse_response(raw: &[u8]) -> Result<Value> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| anyhow!("truncated HTTP response"))?;
    let head = std::str::from_utf8(&raw[..split]).context("non-UTF-8 HTTP headers")?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or_else(|| anyhow!("bad status line"))?;
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    let mut body = raw[split + 4..].to_vec();
    if chunked {
        body = dechunk(&body)?;
    }
    match status {
        200..=299 => {}
        401 | 403 => bail!("the device is password protected"),
        _ => bail!("HTTP {status}: {}", String::from_utf8_lossy(&body[..body.len().min(200)])),
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&body).context("device sent invalid JSON")
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = b.windows(2).position(|w| w == b"\r\n").ok_or_else(|| anyhow!("bad chunk"))?;
        let size_str = std::str::from_utf8(&b[..eol])?.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16).context("bad chunk size")?;
        b = &b[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        out.extend_from_slice(b.get(..size).ok_or_else(|| anyhow!("truncated chunk"))?);
        b = b.get(size + 2..).unwrap_or(&[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plain_and_chunked() {
        let r = parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"on\":true}").unwrap();
        assert_eq!(r, json!({"on": true}));
        let r = parse_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"a\":\r\n2\r\n1}\r\n0\r\n\r\n").unwrap();
        assert_eq!(r, json!({"a": 1}));
        assert!(parse_response(b"HTTP/1.1 401 Unauthorized\r\n\r\n").unwrap_err().to_string().contains("password"));
        assert_eq!(parse_response(b"HTTP/1.0 200 OK\r\n\r\n").unwrap(), Value::Null);
    }
}
