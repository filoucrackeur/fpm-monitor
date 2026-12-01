//! Worker states and what a given worker is doing right now (its debugging
//! page). Everything comes from `/proc`; some sources (system call, kernel
//! stack, open files) are only readable by a user allowed to ptrace the worker.

#[cfg(any(target_os = "linux", test))]
use std::collections::HashMap;

/// Kernel clock ticks per second (`USER_HZ`), 100 on every Linux architecture.
#[cfg(target_os = "linux")]
const TICKS_PER_SEC: u64 = 100;

/// Process states shown in red: uninterruptible wait (`D`, usually disk or
/// NFS I/O), zombie (`Z`) and stopped (`T`, or `t` when stopped by a tracer).
pub fn abnormal(state: char) -> bool {
    matches!(state, 'D' | 'Z' | 'T' | 't')
}

/// True while `pid` is still the process that was observed (same start time):
/// a recycled PID must never be inspected in place of the worker.
#[cfg(target_os = "linux")]
pub fn same_process(pid: i32, start: u64) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| crate::proc::parse_stat(&s))
        .is_some_and(|stat| stat.start == start)
}

#[cfg(not(target_os = "linux"))]
pub fn same_process(_pid: i32, _start: u64) -> bool {
    true
}

/// Leaves out what only the operator may see: open files, connections, the
/// working directory, the kernel stack and the I/O counters of a process read
/// with the monitor's privileges.
pub fn redact(detail: &mut Detail) {
    detail.limited = true;
    detail.cwd = None;
    detail.waiting_on = None;
    detail.kernel_stack.clear();
    detail.files.clear();
    detail.io.clear();
}

/// What one worker is doing, collected on demand for the worker page.
#[derive(Debug, Default, Clone)]
pub struct Detail {
    /// Some sources could not be read with the monitor's privileges.
    pub limited: bool,
    pub command: Option<String>,
    pub uptime_secs: Option<u64>,
    pub cpu_secs: Option<f64>,
    pub threads: Option<u64>,
    pub vm_hwm_kb: Option<u64>,
    pub vm_swap_kb: Option<u64>,
    pub voluntary_switches: Option<u64>,
    pub involuntary_switches: Option<u64>,
    pub cwd: Option<String>,
    /// Current system call, by name when known.
    pub syscall: Option<String>,
    /// What the system call is blocked on (file, socket and its peer).
    pub waiting_on: Option<String>,
    pub kernel_stack: Vec<String>,
    /// Open file descriptors: number and target.
    pub files: Vec<(String, String)>,
    pub io: Vec<(String, String)>,
}

#[cfg(not(target_os = "linux"))]
pub fn detail(_pid: i32) -> Detail {
    Detail {
        limited: true,
        ..Default::default()
    }
}

#[cfg(target_os = "linux")]
pub fn detail(pid: i32) -> Detail {
    use std::fs;

    let mut d = Detail::default();
    let read = |name: &str| fs::read_to_string(format!("/proc/{pid}/{name}")).ok();

    d.command = fs::read(format!("/proc/{pid}/cmdline")).ok().map(|bytes| {
        String::from_utf8_lossy(&bytes)
            .split('\0')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    });
    if let Some(stat) = read("stat").and_then(|s| crate::proc::parse_stat(&s)) {
        d.cpu_secs = Some(stat.ticks as f64 / TICKS_PER_SEC as f64);
        let boot_secs = fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
        if let Some(up) = boot_secs {
            d.uptime_secs = Some((up - stat.start as f64 / TICKS_PER_SEC as f64).max(0.0) as u64);
        }
    }
    if let Some(status) = read("status") {
        let field = |key: &str| status_field(&status, key);
        d.threads = field("Threads");
        d.vm_hwm_kb = field("VmHWM");
        d.vm_swap_kb = field("VmSwap");
        d.voluntary_switches = field("voluntary_ctxt_switches");
        d.involuntary_switches = field("nonvoluntary_ctxt_switches");
    }
    d.cwd = fs::read_link(format!("/proc/{pid}/cwd"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    let sockets = socket_table(pid);
    let mut targets: HashMap<u64, String> = HashMap::new();
    match fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(entries) => {
            let mut fds: Vec<u64> = entries
                .flatten()
                .filter_map(|e| e.file_name().to_string_lossy().parse().ok())
                .collect();
            fds.sort_unstable();
            for fd in fds {
                let Ok(link) = fs::read_link(format!("/proc/{pid}/fd/{fd}")) else {
                    continue;
                };
                let target = describe_target(&link.to_string_lossy(), &sockets);
                targets.insert(fd, target.clone());
                if d.files.len() < 128 {
                    d.files.push((fd.to_string(), target));
                }
            }
        }
        Err(_) => d.limited = true,
    }

    match read("syscall") {
        Some(text) => {
            let mut fields = text.split_whitespace();
            match fields.next() {
                Some("running") | Some("-1") => d.syscall = Some("running (user space)".into()),
                Some(number) => {
                    let n: i64 = number.parse().unwrap_or(-1);
                    let name = syscall_name(n);
                    d.syscall = Some(match name {
                        Some(name) => format!("{name} (#{n})"),
                        None => format!("#{n}"),
                    });
                    // For calls taking a descriptor first, show what it is.
                    let fd = fields
                        .next()
                        .and_then(|arg| u64::from_str_radix(arg.trim_start_matches("0x"), 16).ok());
                    if let (Some(name), Some(fd)) = (name, fd) {
                        if FD_SYSCALLS.contains(&name) {
                            d.waiting_on = Some(match targets.get(&fd) {
                                Some(target) => format!("fd {fd} → {target}"),
                                None => format!("fd {fd}"),
                            });
                        }
                    }
                }
                None => {}
            }
        }
        None => d.limited = true,
    }
    if let Some(stack) = read("stack") {
        d.kernel_stack = stack
            .lines()
            .take(24)
            .map(|line| {
                // "[<0>] do_sys_poll+0x4d2/0x5e0" → "do_sys_poll+0x4d2/0x5e0"
                line.split_once("] ")
                    .map(|(_, rest)| rest)
                    .unwrap_or(line)
                    .to_string()
            })
            .collect();
    }
    if let Some(io) = read("io") {
        d.io = io
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
    }
    d
}

/// System calls whose first argument is a file descriptor.
#[cfg(any(target_os = "linux", test))]
const FD_SYSCALLS: &[&str] = &[
    "read",
    "write",
    "pread64",
    "pwrite64",
    "readv",
    "writev",
    "recvfrom",
    "recvmsg",
    "sendto",
    "sendmsg",
    "connect",
    "accept",
    "accept4",
    "flock",
    "fcntl",
    "fsync",
    "fdatasync",
];

#[cfg(any(target_os = "linux", test))]
fn syscall_name(n: i64) -> Option<&'static str> {
    #[cfg(target_arch = "x86_64")]
    const TABLE: &[(i64, &str)] = &[
        (0, "read"),
        (1, "write"),
        (2, "open"),
        (3, "close"),
        (7, "poll"),
        (17, "pread64"),
        (18, "pwrite64"),
        (19, "readv"),
        (20, "writev"),
        (23, "select"),
        (35, "nanosleep"),
        (42, "connect"),
        (43, "accept"),
        (44, "sendto"),
        (45, "recvfrom"),
        (46, "sendmsg"),
        (47, "recvmsg"),
        (61, "wait4"),
        (72, "fcntl"),
        (73, "flock"),
        (74, "fsync"),
        (75, "fdatasync"),
        (202, "futex"),
        (230, "clock_nanosleep"),
        (232, "epoll_wait"),
        (257, "openat"),
        (270, "pselect6"),
        (271, "ppoll"),
        (281, "epoll_pwait"),
        (288, "accept4"),
    ];
    #[cfg(any(
        target_arch = "aarch64",
        target_arch = "riscv64",
        target_arch = "loongarch64"
    ))]
    const TABLE: &[(i64, &str)] = &[
        (22, "epoll_pwait"),
        (25, "fcntl"),
        (32, "flock"),
        (56, "openat"),
        (57, "close"),
        (63, "read"),
        (64, "write"),
        (65, "readv"),
        (66, "writev"),
        (67, "pread64"),
        (68, "pwrite64"),
        (72, "pselect6"),
        (73, "ppoll"),
        (82, "fsync"),
        (83, "fdatasync"),
        (98, "futex"),
        (101, "nanosleep"),
        (115, "clock_nanosleep"),
        (202, "accept"),
        (203, "connect"),
        (206, "sendto"),
        (207, "recvfrom"),
        (211, "sendmsg"),
        (212, "recvmsg"),
        (242, "accept4"),
        (260, "wait4"),
    ];
    #[cfg(not(any(
        target_arch = "x86_64",
        target_arch = "aarch64",
        target_arch = "riscv64",
        target_arch = "loongarch64"
    )))]
    const TABLE: &[(i64, &str)] = &[];
    TABLE
        .iter()
        .find(|(number, _)| *number == n)
        .map(|(_, name)| *name)
}

#[cfg(any(target_os = "linux", test))]
fn status_field(status: &str, key: &str) -> Option<u64> {
    status.lines().find_map(|line| {
        let (name, rest) = line.split_once(':')?;
        if name != key {
            return None;
        }
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// Socket inode → description, from the network namespace of the worker.
#[cfg(target_os = "linux")]
fn socket_table(pid: i32) -> HashMap<u64, String> {
    let mut table = HashMap::new();
    for name in ["tcp", "tcp6"] {
        if let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/net/{name}")) {
            for line in text.lines().skip(1) {
                if let Some((inode, text)) = parse_tcp_line(line) {
                    table.insert(inode, text);
                }
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/net/unix")) {
        for line in text.lines().skip(1) {
            if let Some((inode, text)) = parse_unix_line(line) {
                table.insert(inode, text);
            }
        }
    }
    table
}

/// One line of `/proc/net/tcp{,6}` → (inode, "TCP local → remote").
#[cfg(any(target_os = "linux", test))]
fn parse_tcp_line(line: &str) -> Option<(u64, String)> {
    let f: Vec<&str> = line.split_whitespace().collect();
    let inode: u64 = f.get(9)?.parse().ok()?;
    if inode == 0 {
        return None;
    }
    let local = decode_addr(f.get(1)?)?;
    let text = if *f.get(3)? == "0A" {
        format!("TCP listening on {local}")
    } else {
        format!("TCP {local} → {}", decode_addr(f.get(2)?)?)
    };
    Some((inode, text))
}

/// One line of `/proc/net/unix` → (inode, "Unix socket path").
#[cfg(any(target_os = "linux", test))]
fn parse_unix_line(line: &str) -> Option<(u64, String)> {
    let f: Vec<&str> = line.split_whitespace().collect();
    let inode: u64 = f.get(6)?.parse().ok()?;
    let path = f.get(7)?;
    Some((inode, format!("Unix socket {path}")))
}

/// Decodes the `ADDRESS:PORT` hexadecimal notation of `/proc/net/tcp{,6}`.
#[cfg(any(target_os = "linux", test))]
pub fn decode_addr(value: &str) -> Option<String> {
    let (addr, port) = value.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    if !addr.is_ascii() {
        return None;
    }
    let word = |i: usize| u32::from_str_radix(addr.get(i * 8..i * 8 + 8)?, 16).ok();
    match addr.len() {
        8 => {
            let ip = std::net::Ipv4Addr::from(word(0)?.swap_bytes());
            Some(format!("{ip}:{port}"))
        }
        32 => {
            // Four 32-bit words, each in host byte order.
            let mut bytes = [0u8; 16];
            for i in 0..4 {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&word(i)?.swap_bytes().to_be_bytes());
            }
            let ip = std::net::Ipv6Addr::from(bytes);
            Some(match ip.to_ipv4_mapped() {
                Some(v4) => format!("{v4}:{port}"),
                None => format!("[{ip}]:{port}"),
            })
        }
        _ => None,
    }
}

/// `socket:[1234]` → the matching connection, anything else unchanged.
#[cfg(any(target_os = "linux", test))]
fn describe_target(link: &str, sockets: &HashMap<u64, String>) -> String {
    let inode = link
        .strip_prefix("socket:[")
        .and_then(|rest| rest.strip_suffix(']'))
        .and_then(|n| n.parse::<u64>().ok());
    match inode.and_then(|n| sockets.get(&n)) {
        Some(text) => text.clone(),
        None => link.to_string(),
    }
}

/// True when `line` contains `marker` followed by something else than a
/// digit, so `pid 12` does not match `pid 123`.
fn mentions(line: &str, marker: &str) -> bool {
    line.match_indices(marker)
        .any(|(at, _)| !line[at + marker.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// Last slow-log entry written for `pid`: the header line and its PHP
/// backtrace, up to the next blank line.
pub fn slow_trace(lines: &[String], pid: i32) -> Vec<String> {
    let marker = format!("pid {pid}");
    let Some(start) = lines.iter().rposition(|line| mentions(line, &marker)) else {
        return Vec::new();
    };
    lines[start..]
        .iter()
        .take_while(|line| !line.trim().is_empty())
        .take(64)
        .cloned()
        .collect()
}

/// Error-log lines that mention this worker (`child 1234 …`).
pub fn log_mentions(lines: &[String], pid: i32) -> Vec<String> {
    let markers = [format!("child {pid}"), format!("pid {pid}")];
    lines
        .iter()
        .filter(|line| markers.iter().any(|m| mentions(line, m)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_d_z_and_t_are_abnormal() {
        for state in ['D', 'Z', 'T', 't'] {
            assert!(abnormal(state), "{state}");
        }
        for state in ['R', 'S', 'I', '?'] {
            assert!(!abnormal(state), "{state}");
        }
    }

    #[test]
    fn proc_net_addresses() {
        assert_eq!(
            decode_addr("0100007F:0CEA").as_deref(),
            Some("127.0.0.1:3306")
        );
        assert_eq!(
            decode_addr("0000000000000000FFFF00000100007F:1F90").as_deref(),
            Some("127.0.0.1:8080")
        );
        assert_eq!(
            decode_addr("00000000000000000000000001000000:0050").as_deref(),
            Some("[::1]:80")
        );
        assert_eq!(decode_addr("garbage"), None);
        assert_eq!(decode_addr("zz:10"), None);
    }

    #[test]
    fn socket_lines_and_targets() {
        let line = "   1: 020012AC:C350 030012AC:0CEA 01 00000000:00000000 00:00000000 00000000    33        0 4242 1 0000000000000000 20 4 30 10 -1";
        let (inode, text) = parse_tcp_line(line).unwrap();
        assert_eq!(inode, 4242);
        assert_eq!(text, "TCP 172.18.0.2:50000 → 172.18.0.3:3306");
        let listen = "   0: 00000000:2328 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 77 1 0000000000000000 100 0 0 10 0";
        assert_eq!(
            parse_tcp_line(listen).unwrap().1,
            "TCP listening on 0.0.0.0:9000"
        );
        assert!(parse_tcp_line("sl local_address rem_address").is_none());
        let unix = "0000000000000000: 00000002 00000000 00010000 0001 01 9001 /run/php/www.sock";
        assert_eq!(
            parse_unix_line(unix),
            Some((9001, "Unix socket /run/php/www.sock".to_string()))
        );

        let mut sockets = HashMap::new();
        sockets.insert(inode, text);
        assert_eq!(
            describe_target("socket:[4242]", &sockets),
            "TCP 172.18.0.2:50000 → 172.18.0.3:3306"
        );
        assert_eq!(describe_target("socket:[1]", &sockets), "socket:[1]");
        assert_eq!(
            describe_target("/var/www/index.php", &sockets),
            "/var/www/index.php"
        );
    }

    #[test]
    fn status_fields_and_syscall_names() {
        let status =
            "Name:\tphp-fpm\nVmHWM:\t  20480 kB\nThreads:\t1\nvoluntary_ctxt_switches:\t42\n";
        assert_eq!(status_field(status, "VmHWM"), Some(20480));
        assert_eq!(status_field(status, "Threads"), Some(1));
        assert_eq!(status_field(status, "VmSwap"), None);
        #[cfg(target_arch = "x86_64")]
        {
            assert_eq!(syscall_name(7), Some("poll"));
            assert_eq!(syscall_name(43), Some("accept"));
        }
        assert_eq!(syscall_name(999_999), None);
        assert!(FD_SYSCALLS.contains(&"recvfrom"));
    }

    #[test]
    fn slow_trace_keeps_the_last_entry_of_the_worker() {
        let lines: Vec<String> = [
            "[01-Jan-2026 10:00:00]  [pool www] pid 12",
            "script_filename = /var/www/old.php",
            "",
            "[01-Jan-2026 10:00:05]  [pool www] pid 123",
            "script_filename = /var/www/other.php",
            "",
            "[01-Jan-2026 10:01:00]  [pool www] pid 12",
            "script_filename = /var/www/index.php",
            "[0x00007f] sleep() /var/www/index.php:3",
            "",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let trace = slow_trace(&lines, 12);
        assert_eq!(trace.len(), 3);
        assert!(trace[1].contains("index.php"));
        assert_eq!(slow_trace(&lines, 123).len(), 2);
        assert!(slow_trace(&lines, 1).is_empty());
    }

    #[test]
    fn log_mentions_match_whole_pids() {
        let lines: Vec<String> = [
            "WARNING: [pool www] child 12 exited on signal 11",
            "NOTICE: [pool www] child 123 started",
            "WARNING: [pool www] child 12, script '/x.php' executing too slow",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(log_mentions(&lines, 12).len(), 2);
        assert_eq!(log_mentions(&lines, 123).len(), 1);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn detail_of_a_live_process() {
        let d = detail(std::process::id() as i32);
        assert!(d.command.is_some());
        assert!(d.uptime_secs.is_some());
        assert!(d.cpu_secs.is_some());
        assert_eq!(d.threads.is_some(), d.vm_hwm_kb.is_some());
        assert!(d.cwd.is_some());
        // Our own descriptors and system call are always readable.
        assert!(!d.files.is_empty());
        assert!(d.syscall.is_some());
        assert!(!d.limited);
    }

    #[test]
    fn detail_of_a_missing_process_is_empty() {
        let d = detail(i32::MAX);
        assert!(d.command.is_none());
        assert!(d.files.is_empty());
    }
}
