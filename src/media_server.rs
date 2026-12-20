//! Tiny local HTTP media server (127.0.0.1, random port).
//!
//! The WebView loads images, thumbnails and videos from here:
//! * `/m/<name>` → original media file (`media/`)
//! * `/d/<name>` → display-size JPEG copy (`display/`)
//! * `/t/<name>` → thumbnail (`thumbs/`)
//!
//! Supports single-range `Range: bytes=…` requests so videos can seek.
//! Only files directly inside the three media directories are served.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;

use crate::storage;

/// Start the server on a random loopback port; returns the base URL.
pub fn start() -> Option<String> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let base = storage::data_dir();
    let _ = std::thread::Builder::new()
        .name("rnotes-media".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let base = base.clone();
                let _ = std::thread::Builder::new()
                    .name("rnotes-media-conn".to_string())
                    .spawn(move || {
                        let _ = handle_connection(stream, &base);
                    });
            }
        });
    Some(format!("http://127.0.0.1:{port}"))
}

fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

fn content_type(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn respond(stream: &mut TcpStream, status: &str, headers: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\nCache-Control: max-age=3600\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_connection(mut stream: TcpStream, _base: &PathBuf) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    // Read headers.
    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("range:") {
            range_header = Some(rest.trim().to_string());
        }
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        respond(&mut stream, "405 Method Not Allowed", "", b"");
        return Ok(());
    }
    let Some(rest) = path.strip_prefix('/') else {
        respond(&mut stream, "404 Not Found", "", b"not found");
        return Ok(());
    };
    let (prefix, name) = match rest.split_once('/') {
        Some(x) => x,
        None => {
            respond(&mut stream, "404 Not Found", "", b"not found");
            return Ok(());
        }
    };
    if !is_safe_name(name) {
        respond(&mut stream, "400 Bad Request", "", b"bad name");
        return Ok(());
    }
    let dir = match prefix {
        "m" => storage::media_dir(),
        "d" => storage::display_dir(),
        "t" => storage::thumbs_dir(),
        _ => {
            respond(&mut stream, "404 Not Found", "", b"not found");
            return Ok(());
        }
    };
    let full = dir.join(name);
    let Ok(meta) = std::fs::metadata(&full) else {
        respond(&mut stream, "404 Not Found", "", b"not found");
        return Ok(());
    };
    if !meta.is_file() {
        respond(&mut stream, "404 Not Found", "", b"not found");
        return Ok(());
    }
    let total = meta.len();
    let ctype = content_type(name);

    // Parse Range: bytes=start-end
    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    let mut partial = false;
    if total > 0 {
        if let Some(r) = range_header.as_deref() {
            if let Some(spec) = r.strip_prefix("bytes=") {
                let first = spec.split(',').next().unwrap_or("").trim();
                let mut it = first.splitn(2, '-');
                let a = it.next().unwrap_or("").trim();
                let b = it.next().unwrap_or("").trim();
                let parsed = if a.is_empty() {
                    // suffix range: last N bytes
                    b.parse::<u64>()
                        .ok()
                        .map(|n| (total.saturating_sub(n), total.saturating_sub(1)))
                } else {
                    let s = a.parse::<u64>().ok();
                    let e = if b.is_empty() {
                        Some(total.saturating_sub(1))
                    } else {
                        b.parse::<u64>().ok()
                    };
                    match (s, e) {
                        (Some(s), Some(e)) => Some((s, e.min(total.saturating_sub(1)))),
                        _ => None,
                    }
                };
                if let Some((s, e)) = parsed {
                    if s <= e && s < total {
                        start = s;
                        end = e;
                        partial = true;
                    }
                }
            }
        }
    }

    let len = if total == 0 { 0 } else { end - start + 1 };
    if total == 0 {
        respond(
            &mut stream,
            "200 OK",
            &format!("Content-Type: {ctype}\r\nAccept-Ranges: bytes\r\n"),
            b"",
        );
        return Ok(());
    }
    if method == "HEAD" {
        let headers = format!("Content-Type: {ctype}\r\nAccept-Ranges: bytes\r\n");
        let head = format!(
            "HTTP/1.1 200 OK\r\n{headers}Content-Length: {total}\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(head.as_bytes());
        return Ok(());
    }
    let mut file = File::open(&full)?;
    file.seek(SeekFrom::Start(start))?;
    let status = if partial {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let mut headers =
        format!("Content-Type: {ctype}\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\n",);
    if partial {
        headers.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Connection: close\r\nCache-Control: max-age=3600\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    let mut remaining = len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    let _ = stream.flush();
    Ok(())
}
