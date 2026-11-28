use std::io;

#[cfg(target_os = "linux")]
use std::fs;

#[derive(Debug, Clone)]
pub struct Worker {
    pub pid: i32,
    pub state: char,
    pub rss_kb: i64,
}

#[derive(Debug, Clone)]
pub struct PoolScan {
    pub name: String,
    /// PHP version of the master owning these workers, when identifiable.
    pub version: Option<String>,
    pub workers: Vec<Worker>,
}

/// Details about a PHP-FPM master process (one per installed version).
#[derive(Debug, Clone)]
pub struct MasterInfo {
    pub pid: i32,
    /// Configuration path found in the process title (`master process (...)`).
    pub config: Option<String>,
    pub version: Option<String>,
}

pub struct ScanResult {
    pub pools: Vec<PoolScan>,
    pub masters: Vec<i32>,
    pub master_info: Vec<MasterInfo>,
}

/// Reads the config path from a PHP-FPM process title.
fn config_from_command(cmd: &str) -> Option<String> {
    let start = cmd.find('(')?;
    let end = start + 1 + cmd[start + 1..].find(')')?;
    Some(cmd[start + 1..end].to_string())
}

/// Detects the PHP version from the master process title or its executable.
fn version_for(cmd: &str, exe: Option<&str>) -> Option<String> {
    config_from_command(cmd)
        .as_deref()
        .and_then(|p| crate::config::version_from_path(std::path::Path::new(p)))
        .or_else(|| {
            exe.and_then(|e| crate::config::version_from_path(std::path::Path::new(e)))
        })
}

/// Physical memory reported by the operating system, in KB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemInfo {
    pub total_kb: u64,
    pub available_kb: u64,
}

/// Available memory from `/proc/meminfo` (Linux).
#[cfg(any(target_os = "linux", test))]
fn parse_meminfo(text: &str) -> Option<MemInfo> {
    let mut total = None;
    let mut available = None;
    let mut free = None;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(kb) = rest.split_whitespace().next().and_then(|v| v.parse().ok()) else {
            continue;
        };
        match key {
            "MemTotal" => total = Some(kb),
            "MemAvailable" => available = Some(kb),
            "MemFree" => free = Some(kb),
            _ => {}
        }
    }
    Some(MemInfo {
        total_kb: total?,
        available_kb: available.or(free)?,
    })
}

#[cfg(target_os = "linux")]
pub fn machine_memory() -> Option<MemInfo> {
    parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
}

/// Available memory on macOS: free + purgeable + speculative pages.
#[cfg(target_os = "macos")]
pub fn machine_memory() -> Option<MemInfo> {
    use std::process::Command;

    fn sysctl_u64(name: &str) -> Option<u64> {
        let out = Command::new("sysctl").args(["-n", name]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }

    let total_bytes = sysctl_u64("hw.memsize")?;
    let page_size = sysctl_u64("hw.pagesize").unwrap_or(4096);
    let free = sysctl_u64("vm.page_free_count").unwrap_or(0);
    let purgeable = sysctl_u64("vm.page_purgeable_count").unwrap_or(0);
    let speculative = sysctl_u64("vm.page_speculative_count").unwrap_or(0);
    Some(MemInfo {
        total_kb: total_bytes / 1024,
        available_kb: (free + purgeable + speculative) * page_size / 1024,
    })
}

/// No OS memory figure available: the PHP limit remains usable as a reference.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn machine_memory() -> Option<MemInfo> {
    None
}

#[cfg(test)]
mod mem_tests {
    use super::*;

    #[test]
    fn parses_meminfo() {
        let info = parse_meminfo(
            "MemTotal:       16384000 kB\nMemFree:          500000 kB\nMemAvailable:    4000000 kB\n",
        )
        .unwrap();
        assert_eq!(info.total_kb, 16_384_000);
        assert_eq!(info.available_kb, 4_000_000);
    }

    #[test]
    fn falls_back_to_free_memory() {
        let info = parse_meminfo("MemTotal: 1000 kB\nMemFree: 200 kB\n").unwrap();
        assert_eq!(info.available_kb, 200);
    }
}

/// Scans /proc for PHP-FPM processes.
/// The master is excluded from the worker count but recorded.
#[cfg(target_os = "linux")]
pub fn scan() -> io::Result<ScanResult> {
    let mut found: Vec<(i32, String, Option<i32>)> = Vec::new();

    for e in fs::read_dir("/proc")? {
        let e = e?;
        let fname = e.file_name();
        let Ok(pid) = fname.to_string_lossy().parse::<i32>() else {
            continue;
        };
        let Some(cmd) = read_first_arg(pid) else {
            continue;
        };
        if cmd.contains("php-fpm:") {
            found.push((pid, cmd, get_ppid(pid)));
        }
    }

    let mut master_info: Vec<MasterInfo> = Vec::new();
    for (pid, cmd, _) in &found {
        if !cmd.contains("master process") {
            continue;
        }
        let exe = fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        master_info.push(MasterInfo {
            pid: *pid,
            config: config_from_command(cmd),
            version: version_for(cmd, exe.as_deref()),
        });
    }

    let mut pools: Vec<PoolScan> = Vec::new();
    for (pid, cmd, ppid) in &found {
        if cmd.contains("master process") {
            continue;
        }
        let Some(name) = pool_name(cmd) else {
            continue;
        };
        let version = ppid
            .and_then(|parent| master_info.iter().find(|m| m.pid == parent))
            .and_then(|m| m.version.clone());
        let worker = Worker {
            pid: *pid,
            state: get_state(*pid),
            rss_kb: get_rss_kb(*pid),
        };
        match pools.iter_mut().find(|p| p.name == name && p.version == version) {
            Some(p) => p.workers.push(worker),
            None => pools.push(PoolScan {
                name,
                version,
                workers: vec![worker],
            }),
        }
    }

    pools.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.version.cmp(&b.version)));
    master_info.sort_by_key(|m| m.pid);
    let masters = master_info.iter().map(|m| m.pid).collect();
    Ok(ScanResult {
        pools,
        masters,
        master_info,
    })
}

/// Depth of a pool's TCP accept queue (backlog),
/// read directly from /proc/net/tcp and /proc/net/tcp6: for a socket in
/// LISTEN state, rx_queue contains the number of pending connections.
/// Returns None for a Unix socket (unreadable) or a port that cannot be found.
#[cfg(target_os = "linux")]
pub fn accept_backlog(listen: &str) -> Option<u32> {
    if listen.starts_with('/') {
        return None;
    }
    let (host, port) = split_listen(listen);
    let port_hex = format!("{port:04X}");
    let want_ip = if host.is_empty() || host == "0.0.0.0" || host.contains('[') {
        None
    } else {
        Some(ip_to_hex_le(&host))
    };
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(s) = fs::read_to_string(path) else {
            continue;
        };
        for line in s.lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 5 || f[3] != "0A" {
                continue;
            }
            let Some((ip, prt)) = f[1].split_once(':') else {
                continue;
            };
            if prt != port_hex {
                continue;
            }
            if let Some(want) = &want_ip {
                if ip != want.as_str() {
                    continue;
                }
            }
            let rx = f[4]
                .rsplit_once(':')
                .and_then(|(_, r)| u32::from_str_radix(r, 16).ok())
                .unwrap_or(0);
            return Some(rx);
        }
    }
    None
}

/// Splits "ip:port" or "port" into (host, port).
/// Without a host, php-fpm listens on 0.0.0.0 (INADDR_ANY): return "".
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn split_listen(listen: &str) -> (String, u16) {
    let l = listen.trim();
    match l.rsplit_once(':') {
        Some((host, port)) => {
            let host = if host.is_empty() { "" } else { host };
            let port = port.parse().unwrap_or(9000);
            (host.to_string(), port)
        }
        None => ("".to_string(), l.parse().unwrap_or(9000)),
    }
}

/// IPv4 address to the little-endian hexadecimal notation of /proc/net/tcp.
/// "127.0.0.1" → "0100007F".
#[cfg(target_os = "linux")]
fn ip_to_hex_le(host: &str) -> String {
    let mut out = String::new();
    for part in host.split('.') {
        let n: u8 = part.parse().unwrap_or(0);
        out.insert_str(0, &format!("{n:02X}"));
    }
    out
}

/// Reads the first argument of /proc/[pid]/cmdline.
/// PHP-FPM puts everything in argv[0]: "php-fpm: pool www".
#[cfg(target_os = "linux")]
fn read_first_arg(pid: i32) -> Option<String> {
    let bytes = fs::read(format!("/proc/{}/cmdline", pid)).ok()?;
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    if end == 0 {
        return None;
    }
    let arg = String::from_utf8_lossy(&bytes[..end]).into_owned();
    if arg.is_empty() {
        None
    } else {
        Some(arg)
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub fn pool_name(cmd: &str) -> Option<String> {
    let idx = cmd.find("pool ")?;
    let name = cmd[idx + 5..].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Process state from /proc/[pid]/stat (3rd field after the name).
#[cfg(target_os = "linux")]
fn get_state(pid: i32) -> char {
    let Ok(s) = fs::read_to_string(format!("/proc/{}/stat", pid)) else {
        return '?';
    };
    parse_state(&s)
}

/// Extracts the state from a `/proc/[pid]/stat` line.
///
/// The process name may contain spaces and parentheses: find
/// the last `)` (end of the `comm` field) before reading the `state` field.
#[cfg(any(target_os = "linux", test))]
fn parse_state(stat: &str) -> char {
    let Some(idx) = stat.rfind(')') else {
        return '?';
    };
    stat.get(idx + 1..)
        .and_then(|rest| rest.trim_start().chars().next())
        .unwrap_or('?')
}

/// Parent PID from /proc/[pid]/stat (4th field after the command name).
#[cfg(target_os = "linux")]
fn get_ppid(pid: i32) -> Option<i32> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_ppid(&s)
}

#[cfg(any(target_os = "linux", test))]
fn parse_ppid(stat: &str) -> Option<i32> {
    let idx = stat.rfind(')')?;
    stat[idx + 1..]
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
}

/// VmRSS from /proc/[pid]/status, in KB. -1 if unavailable.
#[cfg(target_os = "linux")]
fn get_rss_kb(pid: i32) -> i64 {
    let Ok(s) = fs::read_to_string(format!("/proc/{}/status", pid)) else {
        return -1;
    };
    parse_rss_kb(&s)
}

/// Extracts `VmRSS` from a `/proc/[pid]/status` file, in KB.
#[cfg(any(target_os = "linux", test))]
fn parse_rss_kb(status: &str) -> i64 {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let num: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            return num.parse().unwrap_or(-1);
        }
    }
    -1
}

/// BSD/macOS backend: no /proc, data comes from `ps` and `netstat`.
/// PHP-FPM also sets its process title there, used as-is.
#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
mod bsd {
    use super::*;
    use std::process::Command;

    /// Scans processes via `ps`: pid, parent, state, RSS and command line.
    /// The master ("php-fpm: master process (...)") is excluded from the workers.
    pub fn scan() -> io::Result<ScanResult> {
        let out = Command::new("ps")
            .args(["-axo", "pid=,ppid=,state=,rss=,command="])
            .output()?;
        if !out.status.success() {
            return Err(io::Error::other("ps exited with an error status"));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let found: Vec<(i32, i32, char, i64, String)> = text
            .lines()
            .filter_map(parse_ps_line)
            .filter(|(_, _, _, _, cmd)| cmd.contains("php-fpm:"))
            .collect();

        let mut master_info: Vec<MasterInfo> = found
            .iter()
            .filter(|(_, _, _, _, cmd)| cmd.contains("master process"))
            .map(|(pid, _, _, _, cmd)| MasterInfo {
                pid: *pid,
                config: config_from_command(cmd),
                version: version_for(cmd, None),
            })
            .collect();

        let mut pools: Vec<PoolScan> = Vec::new();
        for (pid, ppid, state, rss_kb, cmd) in &found {
            if cmd.contains("master process") {
                continue;
            }
            let Some(name) = pool_name(cmd) else {
                continue;
            };
            let version = master_info
                .iter()
                .find(|m| m.pid == *ppid)
                .and_then(|m| m.version.clone());
            let worker = Worker {
                pid: *pid,
                state: *state,
                rss_kb: *rss_kb,
            };
            match pools.iter_mut().find(|p| p.name == name && p.version == version) {
                Some(p) => p.workers.push(worker),
                None => pools.push(PoolScan {
                    name,
                    version,
                    workers: vec![worker],
                }),
            }
        }

        pools.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.version.cmp(&b.version)));
        master_info.sort_by_key(|m| m.pid);
        let masters = master_info.iter().map(|m| m.pid).collect();
        Ok(ScanResult {
            pools,
            masters,
            master_info,
        })
    }

    /// Parses a `ps -o pid=,ppid=,state=,rss=,command=` line, e.g. "1234 1 S  8192
    /// php-fpm: pool www". The state may be multi-character ("Ss"): keep
    /// the first one (R = running, S = sleeping, as in /proc/[pid]/stat).
    fn parse_ps_line(line: &str) -> Option<(i32, i32, char, i64, String)> {
        let mut f = line.split_whitespace();
        let pid = f.next()?.parse().ok()?;
        let ppid = f.next()?.parse().ok()?;
        let state = f.next()?.chars().next()?;
        let rss = f.next()?.parse().ok()?;
        let cmd: Vec<&str> = f.collect();
        if cmd.is_empty() {
            return None;
        }
        Some((pid, ppid, state, rss, cmd.join(" ")))
    }

    /// TCP accept queue (backlog) of a pool, read from
    /// `netstat -an`: for a LISTEN socket, the Recv-Q column is the number
    /// of connections awaiting acceptance (like rx_queue in
    /// /proc/net/tcp). Returns None for a Unix socket or an unknown port.
    pub fn accept_backlog(listen: &str) -> Option<u32> {
        if listen.starts_with('/') {
            return None;
        }
        let (host, port) = split_listen(listen);
        let want_host = if host.is_empty() || host == "0.0.0.0" || host == "*" || host.contains('[')
        {
            None
        } else {
            Some(host)
        };
        let out = Command::new("netstat")
            .args(["-an", "-p", "tcp"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let Some((lport, recvq, h)) = parse_netstat_line(line) else {
                continue;
            };
            if lport != port {
                continue;
            }
            if let Some(want) = &want_host {
                if &h != want {
                    continue;
                }
            }
            return Some(recvq);
        }
        None
    }

    /// Parses a LISTEN line from `netstat -an -p tcp`, e.g.
    /// "tcp4 0 0 127.0.0.1.9000 *.* LISTEN" → (port, recv-q, host).
    fn parse_netstat_line(line: &str) -> Option<(u16, u32, String)> {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 6 || !f[0].starts_with("tcp") {
            return None;
        }
        if f[5] != "LISTEN" {
            return None;
        }
        let (h, p) = f[3].rsplit_once('.')?;
        let lport = p.parse::<u16>().ok()?;
        let recvq = f[1].parse::<u32>().ok()?;
        Some((lport, recvq, h.to_string()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parse_ps_worker_line() {
            let (pid, ppid, state, rss, cmd) =
                parse_ps_line("1234 4242 S  8192 php-fpm: pool www").unwrap();
            assert_eq!(pid, 1234);
            assert_eq!(ppid, 4242);
            assert_eq!(state, 'S');
            assert_eq!(rss, 8192);
            assert_eq!(cmd, "php-fpm: pool www");
        }

        #[test]
        fn parse_ps_state_multichar() {
            let (_, _, state, _, _) = parse_ps_line("1234 1 Ss  8192 /sbin/launchd").unwrap();
            assert_eq!(state, 'S');
        }

        #[test]
        fn parse_ps_garbage() {
            assert!(parse_ps_line("").is_none());
            assert!(parse_ps_line("abc def ghi jkl").is_none());
            assert!(parse_ps_line("1234 S  8192").is_none());
        }

        #[test]
        fn parse_netstat_listen_line() {
            let (port, recvq, host) = parse_netstat_line(
                "tcp4       0      0  127.0.0.1.9000         *.*                    LISTEN",
            )
            .unwrap();
            assert_eq!(port, 9000);
            assert_eq!(recvq, 0);
            assert_eq!(host, "127.0.0.1");
        }

        #[test]
        fn parse_netstat_wildcard_and_v6() {
            let (port, recvq, host) = parse_netstat_line(
                "tcp46      0      0  *.8082                 *.*                    LISTEN",
            )
            .unwrap();
            assert_eq!(port, 8082);
            assert_eq!(recvq, 0);
            assert_eq!(host, "*");
            let (port, recvq, host) = parse_netstat_line(
                "tcp6       3      0  ::1.9000               *.*                    LISTEN",
            )
            .unwrap();
            assert_eq!(port, 9000);
            assert_eq!(recvq, 3);
            assert_eq!(host, "::1");
        }

        #[test]
        fn parse_netstat_non_listen() {
            assert!(parse_netstat_line(
                "tcp4       0      0  192.168.1.82.60168     13.226.183.20.443      ESTABLISHED"
            )
            .is_none());
        }
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub use bsd::{accept_backlog, scan};

/// Fallback backend for platforms without `/proc` or a compatible `ps`
/// (notably Windows, where PHP-FPM is not supported anyway).
#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
pub fn scan() -> io::Result<ScanResult> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "PHP-FPM process scanning is only supported on Linux, macOS and BSD",
    ))
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
pub fn accept_backlog(_listen: &str) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    #[test]
    fn master_title_yields_config_and_version() {
        let cmd = "php-fpm: master process (/etc/php/8.2/fpm/php-fpm.conf)";
        assert_eq!(
            config_from_command(cmd).as_deref(),
            Some("/etc/php/8.2/fpm/php-fpm.conf")
        );
        assert_eq!(version_for(cmd, None).as_deref(), Some("8.2"));
        assert_eq!(
            version_for("php-fpm: master process (/usr/local/etc/php-fpm.conf)", None),
            None
        );
        assert_eq!(
            version_for(
                "php-fpm: master process (/usr/local/etc/php-fpm.conf)",
                Some("/usr/sbin/php-fpm8.3")
            )
            .as_deref(),
            Some("8.3")
        );
    }

    #[test]
    fn extract_pool_name() {
        assert_eq!(pool_name("php-fpm: pool www").as_deref(), Some("www"));
        assert_eq!(pool_name("php-fpm: pool www ").as_deref(), Some("www"));
        assert_eq!(
            pool_name("php-fpm: master process (/etc/php-fpm.conf)"),
            None
        );
        assert_eq!(pool_name("nginx"), None);
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    #[test]
    fn split_listen_addr() {
        assert_eq!(split_listen("9001"), ("".to_string(), 9001));
        assert_eq!(split_listen("0.0.0.0:9001"), ("0.0.0.0".to_string(), 9001));
        assert_eq!(
            split_listen("127.0.0.1:9001"),
            ("127.0.0.1".to_string(), 9001)
        );
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    #[test]
    fn split_listen_edge_cases() {
        assert_eq!(
            split_listen(" 127.0.0.1:9001 "),
            ("127.0.0.1".to_string(), 9001)
        );
        assert_eq!(split_listen("9001"), ("".to_string(), 9001));
        assert_eq!(split_listen(":9001"), ("".to_string(), 9001));
        assert_eq!(split_listen("[::1]:9001"), ("[::1]".to_string(), 9001));
        assert_eq!(split_listen("not-a-port"), ("".to_string(), 9000));
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    #[test]
    fn pool_name_accepts_spaces() {
        assert_eq!(
            pool_name("php-fpm: pool my pool").as_deref(),
            Some("my pool")
        );
        assert_eq!(pool_name("php-fpm: pool   "), None);
        assert_eq!(pool_name("php-fpm: pool"), None);
    }

    #[test]
    fn state_from_proc_stat() {
        assert_eq!(parse_state("1234 (php-fpm) S 1 2 3"), 'S');
        assert_eq!(parse_state("1234 (php-fpm) R 1 2 3"), 'R');
        assert_eq!(parse_state("1234 (a b) c) Z 1 2 3"), 'Z');
        assert_eq!(parse_state("garbage"), '?');
        assert_eq!(parse_state(""), '?');
    }

    #[test]
    fn rss_from_proc_status() {
        let status = "Name:\tphp-fpm\nVmPeak:\t 1234 kB\nVmRSS:\t 8192 kB\n";
        assert_eq!(parse_rss_kb(status), 8192);
        assert_eq!(parse_rss_kb("VmRSS:\t 12 kB\n"), 12);
        assert_eq!(parse_rss_kb("Name:\tphp-fpm\n"), -1);
        assert_eq!(parse_rss_kb("VmRSS:\t abc kB\n"), -1);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn ipv4_to_le_hex() {
        assert_eq!(ip_to_hex_le("127.0.0.1"), "0100007F");
        assert_eq!(ip_to_hex_le("0.0.0.0"), "00000000");
        assert_eq!(ip_to_hex_le("192.168.1.10"), "0A01A8C0");
    }

    #[test]
    fn accept_backlog_unix_returns_none() {
        assert_eq!(accept_backlog("/run/php-fpm/www.sock"), None);
    }

    #[test]
    fn accept_backlog_unknown_port() {
        assert_eq!(accept_backlog("59999"), None);
    }
}
