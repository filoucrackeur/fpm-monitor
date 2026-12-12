use std::io;

#[cfg(target_os = "linux")]
use std::fs;

#[derive(Debug, Clone, Default)]
pub struct Worker {
    pub pid: i32,
    pub state: char,
    pub rss_kb: i64,
    /// Process start time in clock ticks since boot: with the PID, it
    /// identifies a worker even when the PID is reused.
    pub start: u64,
}

#[derive(Debug, Clone, Default)]
pub struct PoolScan {
    pub name: String,
    /// PHP version of the master owning these workers, when identifiable.
    pub version: Option<String>,
    /// PID of the master these workers belong to.
    pub master: Option<i32>,
    /// User the workers run as, when the platform tells.
    pub uid: Option<u32>,
    pub workers: Vec<Worker>,
}

/// Details about a PHP-FPM master process (one per running service).
#[derive(Debug, Clone, Default)]
pub struct MasterInfo {
    pub pid: i32,
    /// Configuration path found in the process title (`master process (...)`).
    pub config: Option<String>,
    pub version: Option<String>,
    /// Executable path, when readable.
    pub exe: Option<String>,
    /// systemd unit owning the master (from its cgroup), when it is
    /// supervised by systemd in this PID namespace.
    pub unit: Option<String>,
    /// The unit belongs to a `systemd --user` manager.
    pub user_unit: bool,
    /// Command name of the parent process (`systemd`, `tini`, `supervisord`…).
    pub parent: Option<String>,
    /// PID as seen inside its own PID namespace, when the master runs in a
    /// nested namespace (a container observed from the host).
    pub nspid: Option<i32>,
    /// Owner of the master process.
    pub uid: Option<u32>,
}

pub struct ScanResult {
    pub pools: Vec<PoolScan>,
    pub masters: Vec<i32>,
    pub master_info: Vec<MasterInfo>,
}

/// Reads the config path from a PHP-FPM process title.
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    test
))]
fn config_from_command(cmd: &str) -> Option<String> {
    let start = cmd.find('(')?;
    let end = start + 1 + cmd[start + 1..].find(')')?;
    Some(cmd[start + 1..end].to_string())
}

/// Detects the PHP version from the master process title or its executable.
#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    test
))]
fn version_for(cmd: &str, exe: Option<&str>) -> Option<String> {
    config_from_command(cmd)
        .as_deref()
        .and_then(|p| crate::config::version_from_path(std::path::Path::new(p)))
        .or_else(|| exe.and_then(|e| crate::config::version_from_path(std::path::Path::new(e))))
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
    let mut found: Vec<(i32, String, Stat)> = Vec::new();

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
            let stat = fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| parse_stat(&s))
                .unwrap_or_default();
            found.push((pid, cmd, stat));
        }
    }

    let mut master_info: Vec<MasterInfo> = Vec::new();
    for (pid, cmd, stat) in &found {
        if !cmd.contains("master process") {
            continue;
        }
        master_info.push(master_details(*pid, cmd, stat));
    }

    let mut pools: Vec<PoolScan> = Vec::new();
    for (pid, cmd, stat) in &found {
        if cmd.contains("master process") {
            continue;
        }
        let Some(name) = pool_name(cmd) else {
            continue;
        };
        let owner = master_info.iter().find(|m| m.pid == stat.ppid);
        let master = owner.map(|m| m.pid);
        let version = owner.and_then(|m| m.version.clone());
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let worker = Worker {
            pid: *pid,
            state: stat.state,
            rss_kb: parse_rss_kb(&status),
            start: stat.start,
        };
        match pools
            .iter_mut()
            .find(|p| p.name == name && p.master == master && p.version == version)
        {
            Some(p) => p.workers.push(worker),
            None => pools.push(PoolScan {
                name,
                version,
                master,
                uid: parse_status_uid(&status),
                workers: vec![worker],
            }),
        }
    }

    for pool in &mut pools {
        pool.workers.sort_by_key(|w| w.pid);
    }
    pools.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.version.cmp(&b.version))
            .then_with(|| a.master.cmp(&b.master))
    });
    master_info.sort_by_key(|m| m.pid);
    let masters = master_info.iter().map(|m| m.pid).collect();
    Ok(ScanResult {
        pools,
        masters,
        master_info,
    })
}

/// Everything needed to tell which service runs a master: its executable,
/// its owner, its PID namespace, its parent and its systemd unit.
#[cfg(target_os = "linux")]
fn master_details(pid: i32, cmd: &str, stat: &Stat) -> MasterInfo {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok().map(|p| {
        let path = p.to_string_lossy().into_owned();
        path.strip_suffix(" (deleted)").unwrap_or(&path).to_string()
    });
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let nspid = parse_nspid(&status);
    let parent = fs::read_to_string(format!("/proc/{}/comm", stat.ppid))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // A unit is only trusted when systemd itself is the parent, in our own PID
    // namespace: a container started by `docker.service` must never be
    // mistaken for that unit.
    let supervised = nspid.is_none() && parent.as_deref() == Some("systemd");
    let unit = if supervised {
        fs::read_to_string(format!("/proc/{pid}/cgroup"))
            .ok()
            .and_then(|text| parse_cgroup_unit(&text))
    } else {
        None
    };
    MasterInfo {
        pid,
        config: config_from_command(cmd),
        version: version_for(cmd, exe.as_deref()),
        exe,
        user_unit: unit.as_ref().is_some_and(|(_, user)| *user),
        unit: unit.map(|(name, _)| name),
        parent,
        nspid,
        uid: parse_status_uid(&status),
    }
}

/// True while `pid` is still a PHP-FPM master: checked right before a signal
/// is sent, so a recycled PID is never signalled.
#[cfg(target_os = "linux")]
pub fn is_master(pid: i32) -> bool {
    read_first_arg(pid).is_some_and(|cmd| cmd.contains("php-fpm: master process"))
}

/// systemd unit of a process, from the content of `/proc/[pid]/cgroup`.
///
/// Returns the unit name and whether it belongs to a user manager. A process
/// inside a `.scope` (login session, container) is not a service.
#[cfg(any(target_os = "linux", test))]
fn parse_cgroup_unit(text: &str) -> Option<(String, bool)> {
    let path = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ':');
            let _id = parts.next()?;
            let controllers = parts.next()?;
            let path = parts.next()?;
            // cgroup v2 (`0::/…`) or the v1 hierarchy named after systemd.
            (controllers.is_empty() || controllers == "name=systemd").then_some(path)
        })
        .next()?;
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate().rev() {
        if part.ends_with(".scope") {
            return None;
        }
        if part.ends_with(".service") {
            if part.starts_with("user@") {
                return None;
            }
            let user = parts[..i]
                .iter()
                .any(|p| p.starts_with("user@") && p.ends_with(".service"));
            return Some((part.to_string(), user));
        }
    }
    None
}

/// Innermost PID of a process living in a nested PID namespace, from the
/// `NSpid:` line of `/proc/[pid]/status`. `None` in our own namespace.
#[cfg(any(target_os = "linux", test))]
fn parse_nspid(status: &str) -> Option<i32> {
    let line = status.lines().find(|l| l.starts_with("NSpid:"))?;
    let pids: Vec<i32> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse().ok())
        .collect();
    if pids.len() > 1 {
        pids.last().copied()
    } else {
        None
    }
}

/// Real UID from the `Uid:` line of `/proc/[pid]/status`.
#[cfg(any(target_os = "linux", test))]
fn parse_status_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find(|l| l.starts_with("Uid:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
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
    target_os = "dragonfly",
    test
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
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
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
    target_os = "dragonfly",
    test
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

/// Fields of `/proc/[pid]/stat` used by the monitor.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub state: char,
    pub ppid: i32,
    /// utime + stime, in clock ticks.
    pub ticks: u64,
    /// Start time, in clock ticks since boot.
    pub start: u64,
}

#[cfg(any(target_os = "linux", test))]
impl Default for Stat {
    fn default() -> Self {
        Stat {
            state: '?',
            ppid: 0,
            ticks: 0,
            start: 0,
        }
    }
}

/// Parses a `/proc/[pid]/stat` line. Fields are counted after the last `)`,
/// because the command name may itself contain spaces and parentheses.
#[cfg(any(target_os = "linux", test))]
pub fn parse_stat(stat: &str) -> Option<Stat> {
    let idx = stat.rfind(')')?;
    let fields: Vec<&str> = stat.get(idx + 1..)?.split_whitespace().collect();
    let num = |i: usize| fields.get(i).and_then(|v| v.parse::<u64>().ok());
    Some(Stat {
        state: parse_state(stat),
        ppid: fields.get(1)?.parse().ok()?,
        // utime and stime are fields 14 and 15, starttime is field 22.
        ticks: num(11).unwrap_or(0) + num(12).unwrap_or(0),
        start: num(19).unwrap_or(0),
    })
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

    /// Scans processes via `ps`: pid, parent, state, RSS, owner and command
    /// line. The master ("php-fpm: master process (...)") is excluded from the
    /// workers. The owner is taken from the live process rather than the
    /// configuration: PHP-FPM ignores the pool `user` directive when it does
    /// not run as root, so the two can legitimately differ.
    pub fn scan() -> io::Result<ScanResult> {
        let out = Command::new("ps")
            .args(["-axo", "pid=,ppid=,state=,rss=,uid=,command="])
            .output()?;
        if !out.status.success() {
            return Err(io::Error::other("ps exited with an error status"));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let found: Vec<(i32, i32, char, i64, u32, String)> = text
            .lines()
            .filter_map(parse_ps_line)
            .filter(|(_, _, _, _, _, cmd)| cmd.contains("php-fpm:"))
            .collect();

        let mut master_info: Vec<MasterInfo> = found
            .iter()
            .filter(|(_, _, _, _, _, cmd)| cmd.contains("master process"))
            .map(|(pid, _, _, _, uid, cmd)| MasterInfo {
                pid: *pid,
                uid: Some(*uid),
                config: config_from_command(cmd),
                version: version_for(cmd, None),
                ..Default::default()
            })
            .collect();

        let mut pools: Vec<PoolScan> = Vec::new();
        for (pid, ppid, state, rss_kb, uid, cmd) in &found {
            if cmd.contains("master process") {
                continue;
            }
            let Some(name) = pool_name(cmd) else {
                continue;
            };
            let owner = master_info.iter().find(|m| m.pid == *ppid);
            let master = owner.map(|m| m.pid);
            let version = owner.and_then(|m| m.version.clone());
            let worker = Worker {
                pid: *pid,
                state: *state,
                rss_kb: *rss_kb,
                ..Default::default()
            };
            match pools
                .iter_mut()
                .find(|p| p.name == name && p.master == master && p.version == version)
            {
                Some(p) => p.workers.push(worker),
                None => pools.push(PoolScan {
                    name,
                    version,
                    master,
                    uid: Some(*uid),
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

    /// True while `pid` is still a PHP-FPM master (checked before signalling).
    pub fn is_master(pid: i32) -> bool {
        Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains("php-fpm: master process"))
            .unwrap_or(false)
    }

    /// Parses a `ps -o pid=,ppid=,state=,rss=,uid=,command=` line, e.g. "1234 1
    /// S  8192 501 php-fpm: pool www". The state may be multi-character ("Ss"):
    /// keep the first one (R = running, S = sleeping, as in /proc/[pid]/stat).
    fn parse_ps_line(line: &str) -> Option<(i32, i32, char, i64, u32, String)> {
        let mut f = line.split_whitespace();
        let pid = f.next()?.parse().ok()?;
        let ppid = f.next()?.parse().ok()?;
        let state = f.next()?.chars().next()?;
        let rss = f.next()?.parse().ok()?;
        let uid = f.next()?.parse().ok()?;
        let cmd: Vec<&str> = f.collect();
        if cmd.is_empty() {
            return None;
        }
        Some((pid, ppid, state, rss, uid, cmd.join(" ")))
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
            let (pid, ppid, state, rss, uid, cmd) =
                parse_ps_line("1234 4242 S  8192 501 php-fpm: pool www").unwrap();
            assert_eq!(pid, 1234);
            assert_eq!(ppid, 4242);
            assert_eq!(state, 'S');
            assert_eq!(rss, 8192);
            assert_eq!(uid, 501);
            assert_eq!(cmd, "php-fpm: pool www");
        }

        #[test]
        fn parse_ps_state_multichar() {
            let (_, _, state, _, _, _) = parse_ps_line("1234 1 Ss  8192 0 /sbin/launchd").unwrap();
            assert_eq!(state, 'S');
        }

        #[test]
        fn parse_ps_garbage() {
            assert!(parse_ps_line("").is_none());
            assert!(parse_ps_line("abc def ghi jkl").is_none());
            assert!(parse_ps_line("1234 S  8192 501").is_none());
            assert!(parse_ps_line("1234 1 S  8192 notauid cmd").is_none());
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
pub use bsd::{accept_backlog, is_master, scan};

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

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
pub fn is_master(_pid: i32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_title_yields_config_and_version() {
        let cmd = "php-fpm: master process (/etc/php/8.2/fpm/php-fpm.conf)";
        assert_eq!(
            config_from_command(cmd).as_deref(),
            Some("/etc/php/8.2/fpm/php-fpm.conf")
        );
        assert_eq!(version_for(cmd, None).as_deref(), Some("8.2"));
        assert_eq!(
            version_for(
                "php-fpm: master process (/etc/php/8.6/fpm/php-fpm.conf)",
                None
            )
            .as_deref(),
            Some("8.6")
        );
        assert_eq!(
            version_for(
                "php-fpm: master process (/usr/local/etc/php-fpm.conf)",
                None
            ),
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

    #[test]
    fn split_listen_addr() {
        assert_eq!(split_listen("9001"), ("".to_string(), 9001));
        assert_eq!(split_listen("0.0.0.0:9001"), ("0.0.0.0".to_string(), 9001));
        assert_eq!(
            split_listen("127.0.0.1:9001"),
            ("127.0.0.1".to_string(), 9001)
        );
    }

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
    fn stat_fields_survive_odd_command_names() {
        let line = "1234 (php-fpm: pool a) b) S 42 1234 1234 0 -1 4194624 100 0 0 0 7 5 0 0 20 0 1 0 987654 1000 200";
        let stat = parse_stat(line).unwrap();
        assert_eq!(stat.state, 'S');
        assert_eq!(stat.ppid, 42);
        assert_eq!(stat.ticks, 12);
        assert_eq!(stat.start, 987654);
        assert_eq!(parse_stat("garbage"), None);
        assert_eq!(Stat::default().state, '?');
    }

    #[test]
    fn cgroup_unit_detection() {
        assert_eq!(
            parse_cgroup_unit("0::/system.slice/php8.2-fpm.service\n"),
            Some(("php8.2-fpm.service".to_string(), false))
        );
        // cgroup v1: only the systemd hierarchy counts.
        assert_eq!(
            parse_cgroup_unit(
                "12:memory:/docker/abc\n1:name=systemd:/system.slice/php-fpm.service\n"
            ),
            Some(("php-fpm.service".to_string(), false))
        );
        assert_eq!(
            parse_cgroup_unit(
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/php-fpm.service\n"
            ),
            Some(("php-fpm.service".to_string(), true))
        );
        // Containers and login sessions are scopes, not services.
        assert_eq!(
            parse_cgroup_unit("0::/system.slice/docker-f364c94b.scope\n"),
            None
        );
        assert_eq!(
            parse_cgroup_unit("0::/user.slice/user-1000.slice/session-3.scope\n"),
            None
        );
        assert_eq!(
            parse_cgroup_unit("0::/user.slice/user-1000.slice/user@1000.service\n"),
            None
        );
        assert_eq!(parse_cgroup_unit("0::/\n"), None);
        assert_eq!(parse_cgroup_unit(""), None);
    }

    #[test]
    fn nested_pid_namespace_and_uid() {
        let status = "Name:\tphp-fpm\nUid:\t33\t33\t33\t33\nNSpid:\t225810\t6\n";
        assert_eq!(parse_nspid(status), Some(6));
        assert_eq!(parse_status_uid(status), Some(33));
        assert_eq!(parse_nspid("NSpid:\t4242\n"), None);
        assert_eq!(parse_nspid("Name:\tphp-fpm\n"), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn live_proc_readers() {
        let me = std::process::id() as i32;
        // The test binary is neither a master nor supervised as one.
        assert!(!is_master(me));
        assert!(!is_master(i32::MAX));
        let stat = fs::read_to_string(format!("/proc/{me}/stat"))
            .ok()
            .and_then(|s| parse_stat(&s))
            .unwrap();
        let info = master_details(
            me,
            "php-fpm: master process (/etc/php/8.3/fpm/php-fpm.conf)",
            &stat,
        );
        assert_eq!(info.pid, me);
        assert_eq!(info.version.as_deref(), Some("8.3"));
        assert!(info.exe.is_some());
        assert!(info.uid.is_some());
        assert!(info.parent.is_some());
        assert_eq!(info.nspid, None);
        // Scanning never fails on Linux, whatever is running.
        let scan = scan().unwrap();
        assert_eq!(scan.masters.len(), scan.master_info.len());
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
