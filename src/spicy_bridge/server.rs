use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

const PAGE: &str = include_str!("page.html");
const MAX_HEAD: usize = 16 * 1024;

pub fn page(key: &str) -> String {
    let literal = serde_json::to_string(key)
        .unwrap_or_else(|_| "\"\"".into())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    PAGE.replace("__RHYLO_KEY__", &literal)
}

pub fn bind() -> Option<TcpListener> {
    super::PORTS.into_iter().find_map(|port| {
        TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).ok()
    })
}

pub fn serve(listener: TcpListener, html: String) {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let html: Arc<str> = html.into();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let html = Arc::clone(&html);
            std::thread::spawn(move || handle(stream, &html, port));
        }
    });
}

fn handle(mut stream: TcpStream, html: &str, port: u16) {
    let loopback = matches!(
        stream.peer_addr().map(|a| a.ip()),
        Ok(IpAddr::V4(ip)) if ip == Ipv4Addr::LOCALHOST
    );
    if !loopback {
        return;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some(head) = read_head(&mut stream) else {
        return;
    };
    let response = respond(&head, html, port);
    let _ = stream.write_all(&response);
    let _ = stream.flush();
}

fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            buf.truncate(end);
            return String::from_utf8(buf).ok();
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
    }
}

fn respond(head: &str, html: &str, port: u16) -> Vec<u8> {
    let mut lines = head.split("\r\n");
    let mut request = lines.next().unwrap_or_default().split(' ');
    let method = request.next().unwrap_or_default();
    let target = request.next().unwrap_or_default();
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let expected = format!("127.0.0.1:{port}");
    let host_ok = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("host"))
        .is_some_and(|(_, value)| value.trim() == expected);
    let head_only = method == "HEAD";
    if host_ok && path == "/" && (method == "GET" || head_only) {
        build(
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
            head_only,
        )
    } else {
        build(
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not found",
            head_only,
        )
    }
}

fn build(status: &str, kind: &str, body: &[u8], head_only: bool) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    if !head_only {
        out.extend_from_slice(body);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_cannot_break_out_of_the_script() {
        let html = page("sl_pk_</script><script>alert(1)</script>");
        assert!(!html.contains("</script><script>alert"));
        assert!(html.contains("\"sl_pk_\\u003c/script>\\u003cscript>alert(1)\\u003c/script>\""));
    }

    #[test]
    fn serves_only_the_root() {
        let ok = respond("GET / HTTP/1.1\r\nHost: 127.0.0.1:47815", "<p>", 47815);
        assert!(ok.starts_with(b"HTTP/1.1 200 OK"));
        let query = respond("GET /?x=1 HTTP/1.1\r\nHost: 127.0.0.1:47815", "<p>", 47815);
        assert!(query.starts_with(b"HTTP/1.1 200 OK"));
        let other = respond("GET /favicon.ico HTTP/1.1\r\nHost: 127.0.0.1:47815", "<p>", 47815);
        assert!(other.starts_with(b"HTTP/1.1 404"));
        let host = respond("GET / HTTP/1.1\r\nHost: evil.example:47815", "<p>", 47815);
        assert!(host.starts_with(b"HTTP/1.1 404"));
        let post = respond("POST / HTTP/1.1\r\nHost: 127.0.0.1:47815", "<p>", 47815);
        assert!(post.starts_with(b"HTTP/1.1 404"));
    }
}
