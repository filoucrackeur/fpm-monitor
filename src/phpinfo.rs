//! HTML output of `phpinfo()`, rendered by the PHP-FPM pool itself.
//!
//! A standalone `php-cgi -i` would report the global PHP configuration, which
//! can differ from a pool's `php_admin_value` / `php_value` directives. The
//! dashboard therefore sends a small FastCGI request to each pool's `listen`
//! socket and displays the document returned by that pool's worker.

use crate::fastcgi;

#[derive(Clone, Default)]
pub struct Info {
    /// HTML document as returned by PHP (without the CGI headers).
    pub html: String,
    pub error: Option<String>,
}

fn mock_html(pool: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><title>phpinfo()</title></head>\
         <body><h1>phpinfo()</h1><p>mock data for pool {pool}</p></body></html>"
    )
}

/// Collects the `phpinfo()` HTML of one pool. In demo mode, a dummy document
/// is enough.
pub fn collect_pool(name: &str, listen: Option<&str>, mock: bool) -> Info {
    if mock {
        return Info {
            html: mock_html(name),
            error: None,
        };
    }
    let Some(listen) = listen.filter(|value| !value.trim().is_empty()) else {
        return Info {
            html: String::new(),
            error: Some(format!(
                "pool {name} has no `listen` directive; its phpinfo() cannot be requested"
            )),
        };
    };
    match fastcgi::phpinfo(listen) {
        Ok(html) => Info { html, error: None },
        Err(error) => Info {
            html: String::new(),
            error: Some(format!("pool {name} ({listen}): {error}")),
        },
    }
}

/// Removes the CGI headers (`Content-type`, `X-Powered-By`, …).
pub(crate) fn html_body(raw: &str) -> Option<String> {
    let body = if let Some(pos) = raw.find("\r\n\r\n") {
        &raw[pos + 4..]
    } else if let Some(pos) = raw.find("\n\n") {
        &raw[pos + 2..]
    } else {
        raw
    };
    let body = body.trim_start();
    if body.to_ascii_lowercase().contains("<html")
        || body.to_ascii_lowercase().contains("<!doctype")
    {
        Some(body.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_is_labelled_with_the_pool() {
        let info = collect_pool("www", Some("/run/php/www.sock"), true);
        assert!(info.html.contains("phpinfo()"));
        assert!(info.html.contains("pool www"));
        assert!(info.error.is_none());
    }

    #[test]
    fn pool_without_listen_has_a_clear_error() {
        let info = collect_pool("www", None, false);
        assert!(info.html.is_empty());
        assert!(info.error.unwrap_or_default().contains("no `listen`"));
    }

    #[test]
    fn html_body_strips_cgi_headers() {
        let raw = "X-Powered-By: PHP/8.6.0\r\nContent-type: text/html; charset=UTF-8\r\n\r\n<!DOCTYPE html><html><body>ok</body></html>";
        assert_eq!(
            html_body(raw).as_deref(),
            Some("<!DOCTYPE html><html><body>ok</body></html>")
        );
        let raw = "Content-type: text/html\n\n<html><body>ok</body></html>";
        assert_eq!(
            html_body(raw).as_deref(),
            Some("<html><body>ok</body></html>")
        );
    }

    #[test]
    fn html_body_rejects_plain_text() {
        assert_eq!(html_body("phpinfo()\nPHP Version => 8.6.0\n"), None);
    }
}
