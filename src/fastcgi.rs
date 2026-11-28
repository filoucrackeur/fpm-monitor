//! Minimal FastCGI client used to ask a PHP-FPM pool itself for `phpinfo()`.
//!
//! The dashboard needs the PHP configuration of the pool being inspected, not
//! the one of a standalone `php-cgi` process. We connect to the pool's `listen`
//! socket, send a responder request for a temporary `<?php phpinfo(); ?>`
//! script and return the HTML written by that pool's worker.
//!
//! Standard library only: no FastCGI crate, no outbound HTTP request.

use std::fs;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::net::UnixStream;

use crate::phpinfo;

const VERSION: u8 = 1;
const BEGIN_REQUEST: u8 = 1;
const ABORT_REQUEST: u8 = 2;
const END_REQUEST: u8 = 3;
const PARAMS: u8 = 4;
const STDIN: u8 = 5;
const STDOUT: u8 = 6;
const STDERR: u8 = 7;
const ROLE_RESPONDER: u16 = 1;
const REQUEST_ID: u16 = 1;
const TIMEOUT: Duration = Duration::from_secs(5);
const SCRIPT: &str = "<?php phpinfo();\n";

enum Stream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Tcp(s) => s.read(buf),
            #[cfg(unix)]
            Stream::Unix(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Tcp(s) => s.write(buf),
            #[cfg(unix)]
            Stream::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Tcp(s) => s.flush(),
            #[cfg(unix)]
            Stream::Unix(s) => s.flush(),
        }
    }
}

fn connect(listen: &str) -> Result<Stream, String> {
    let target = listen.trim();
    if target.starts_with('@') {
        return Err(format!(
            "abstract Unix socket {target} is not supported by this build"
        ));
    }
    if target.starts_with('/') {
        #[cfg(unix)]
        {
            let stream = UnixStream::connect(target)
                .map_err(|e| format!("cannot connect to {target}: {e}"))?;
            stream
                .set_read_timeout(Some(TIMEOUT))
                .map_err(|e| e.to_string())?;
            stream
                .set_write_timeout(Some(TIMEOUT))
                .map_err(|e| e.to_string())?;
            return Ok(Stream::Unix(stream));
        }
        #[cfg(not(unix))]
        {
            return Err(format!(
                "Unix sockets are not available on this platform: {target}"
            ));
        }
    }

    let address = if let Some(rest) = target.strip_prefix("unix:") {
        return connect(rest);
    } else if let Some(rest) = target.strip_prefix("tcp:") {
        rest.to_string()
    } else if target.parse::<u16>().is_ok() {
        format!("127.0.0.1:{target}")
    } else {
        target.to_string()
    };
    let stream =
        TcpStream::connect(&address).map_err(|e| format!("cannot connect to {address}: {e}"))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    Ok(Stream::Tcp(stream))
}

fn record(kind: u8, body: &[u8]) -> Vec<u8> {
    let padding = (8 - (body.len() % 8)) % 8;
    let mut out = Vec::with_capacity(8 + body.len() + padding);
    out.extend_from_slice(&[
        VERSION,
        kind,
        (REQUEST_ID >> 8) as u8,
        REQUEST_ID as u8,
        (body.len() >> 8) as u8,
        body.len() as u8,
        padding as u8,
        0,
    ]);
    out.extend_from_slice(body);
    out.resize(out.len() + padding, 0);
    out
}

fn name_value(name: &str, value: &str) -> Vec<u8> {
    fn length(len: usize, out: &mut Vec<u8>) {
        if len < 128 {
            out.push(len as u8);
        } else {
            out.extend_from_slice(&[
                0x80 | ((len >> 24) & 0x7f) as u8,
                ((len >> 16) & 0xff) as u8,
                ((len >> 8) & 0xff) as u8,
                (len & 0xff) as u8,
            ]);
        }
    }

    let mut out = Vec::with_capacity(2 + name.len() + value.len());
    // FastCGI name-value pairs encode both lengths first, then the name and
    // the value: nameLen, valueLen, name, value.
    length(name.len(), &mut out);
    length(value.len(), &mut out);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(value.as_bytes());
    out
}

fn params(script: &str, dir: &str) -> Vec<u8> {
    let pairs = [
        ("GATEWAY_INTERFACE", "CGI/1.1"),
        ("SERVER_PROTOCOL", "HTTP/1.1"),
        ("REQUEST_METHOD", "GET"),
        ("SCRIPT_FILENAME", script),
        ("SCRIPT_NAME", "/fpm-monitor-phpinfo.php"),
        ("DOCUMENT_ROOT", dir),
        ("QUERY_STRING", ""),
        ("REQUEST_URI", "/fpm-monitor-phpinfo.php"),
        ("REMOTE_ADDR", "127.0.0.1"),
        ("SERVER_NAME", "localhost"),
        ("SERVER_PORT", "80"),
        ("SERVER_SOFTWARE", "fpm-monitor"),
        ("CONTENT_LENGTH", "0"),
        ("CONTENT_TYPE", "application/x-www-form-urlencoded"),
    ];
    let mut out = Vec::new();
    for (name, value) in pairs {
        out.extend_from_slice(&name_value(name, value));
    }
    out
}

fn temp_script() -> Result<(PathBuf, PathBuf), String> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Use the shared /tmp rather than the per-user temporary directory:
    // PHP-FPM workers usually run as another user and must traverse it.
    #[cfg(unix)]
    let base = std::path::PathBuf::from("/tmp");
    #[cfg(not(unix))]
    let base = std::env::temp_dir();
    let dir = base.join(format!(
        "fpm-monitor-phpinfo-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        // PHP-FPM workers usually run as another user: make the directory and
        // the script readable and traversable for them.
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
    }
    let file = dir.join("phpinfo.php");
    fs::write(&file, SCRIPT).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o644));
    }
    Ok((dir, file))
}

fn exchange(stream: &mut Stream, script: &str, dir: &str) -> Result<Vec<u8>, String> {
    let begin = [
        (ROLE_RESPONDER >> 8) as u8,
        ROLE_RESPONDER as u8,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    stream
        .write_all(&record(BEGIN_REQUEST, &begin))
        .and_then(|_| stream.write_all(&record(PARAMS, &params(script, dir))))
        .and_then(|_| stream.write_all(&record(PARAMS, &[])))
        .and_then(|_| stream.write_all(&record(STDIN, &[])))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("cannot send FastCGI request: {e}"))?;

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    loop {
        let mut header = [0u8; 8];
        stream
            .read_exact(&mut header)
            .map_err(|e| format!("cannot read FastCGI response: {e}"))?;
        if header[0] != VERSION {
            return Err("unexpected FastCGI protocol version".to_string());
        }
        let kind = header[1];
        let len = ((header[4] as usize) << 8) | (header[5] as usize);
        let padding = header[6] as usize;
        let mut body = vec![0u8; len];
        stream
            .read_exact(&mut body)
            .map_err(|e| format!("cannot read FastCGI record: {e}"))?;
        if padding > 0 {
            let mut pad = vec![0u8; padding];
            stream
                .read_exact(&mut pad)
                .map_err(|e| format!("cannot read FastCGI padding: {e}"))?;
        }
        match kind {
            STDOUT if body.is_empty() => break,
            STDOUT => stdout.extend_from_slice(&body),
            STDERR => stderr.extend_from_slice(&body),
            END_REQUEST => break,
            ABORT_REQUEST => return Err("pool aborted the FastCGI request".to_string()),
            _ => {}
        }
    }

    if stdout.is_empty() {
        let detail = String::from_utf8_lossy(&stderr).trim().to_string();
        return Err(if detail.is_empty() {
            "the pool returned no PHP output".to_string()
        } else {
            detail
        });
    }
    Ok(stdout)
}

/// Asks the pool listening on `listen` to render `phpinfo()` and returns the
/// HTML document (without the CGI headers).
pub fn phpinfo(listen: &str) -> Result<String, String> {
    let (dir, file) = temp_script()?;
    let result = (|| {
        let mut stream = connect(listen)?;
        let raw = exchange(&mut stream, &file.to_string_lossy(), &dir.to_string_lossy())?;
        let text = String::from_utf8_lossy(&raw);
        phpinfo::html_body(&text)
            .ok_or_else(|| "the pool did not return an HTML document".to_string())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn record_has_an_eight_byte_aligned_header() {
        let bytes = record(PARAMS, &[1, 2, 3]);
        assert_eq!(&bytes[..8], &[VERSION, PARAMS, 0, 1, 0, 3, 5, 0]);
        assert_eq!(bytes.len(), 16);
    }

    #[test]
    fn name_value_encodes_short_pairs_in_spec_order() {
        assert_eq!(name_value("K", "V"), b"\x01\x01KV");
    }

    #[test]
    fn name_value_encodes_long_values() {
        let value = "x".repeat(200);
        let bytes = name_value("K", &value);
        assert_eq!(bytes[0], 1);
        assert_eq!(bytes[1], 0x80);
        assert_eq!(&bytes[1..5], &[0x80, 0, 0, 200]);
        assert_eq!(bytes[5], b'K');
        assert_eq!(bytes.len(), 1 + 4 + 1 + 200);
    }

    #[test]
    fn phpinfo_reads_the_pool_response_over_fastcgi() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            loop {
                let mut header = [0u8; 8];
                stream.read_exact(&mut header).unwrap();
                let len = ((header[4] as usize) << 8) | (header[5] as usize);
                let mut body = vec![0u8; len];
                stream.read_exact(&mut body).unwrap();
                let mut padding = vec![0u8; header[6] as usize];
                stream.read_exact(&mut padding).unwrap();
                if header[1] == PARAMS {
                    request.extend_from_slice(&body);
                }
                if header[1] == STDIN && body.is_empty() {
                    break;
                }
            }
            assert!(
                String::from_utf8_lossy(&request).contains("phpinfo.php"),
                "SCRIPT_FILENAME was not sent"
            );
            let html = b"Content-type: text/html; charset=UTF-8\r\n\r\n<!DOCTYPE html><html><body>from pool</body></html>";
            stream.write_all(&record(STDOUT, html)).unwrap();
            stream.write_all(&record(STDOUT, &[])).unwrap();
            stream
                .write_all(&record(END_REQUEST, &[0, 0, 0, 0, 3, 0, 0, 0]))
                .unwrap();
        });
        let html = super::phpinfo(&addr.to_string()).unwrap();
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("from pool"));
        assert!(!html.contains("Content-type"));
        server.join().unwrap();
    }

    #[test]
    fn temp_script_is_readable_and_cleaned_up() {
        let (dir, file) = temp_script().unwrap();
        assert!(file.exists());
        assert_eq!(fs::read_to_string(&file).unwrap(), SCRIPT);
        let path = dir.clone();
        let _ = fs::remove_dir_all(&path);
        assert!(!path.exists());
    }
}
