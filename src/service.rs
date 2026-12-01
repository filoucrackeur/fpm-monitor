//! PHP-FPM services: what runs each master, and how to control it.
//!
//! A master is either supervised by systemd (`php8.2-fpm.service`) or started
//! by a plain command: `php-fpm -F` as the main process of a container, a
//! daemon launched by an init script, `supervisord`, `tini`… The two cases are
//! controlled differently:
//!
//! - a systemd unit goes through `systemctl`;
//! - a command is signalled directly (`SIGUSR2` reloads, `SIGQUIT` stops
//!   gracefully) and can only be started again when its binary is reachable
//!   from here.
//!
//! Anything that could take down more than the service itself is refused: a
//! master that is PID 1 of its container, or that lives in another PID
//! namespace, can only be reloaded.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::proc::MasterInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Systemd,
    Command,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Systemd => "systemd",
            Kind::Command => "command",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Reload,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Start, Action::Stop, Action::Restart, Action::Reload];

    pub fn parse(value: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
            Action::Reload => "reload",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// Stable identifier, used by the web API and to group the pools.
    pub id: String,
    /// Display name: the unit, or the name of the binary.
    pub name: String,
    pub kind: Kind,
    pub unit: Option<String>,
    pub user_unit: bool,
    /// Master PID while the service runs.
    pub pid: Option<i32>,
    /// PID of the master inside its own PID namespace (container seen from
    /// the host).
    pub nspid: Option<i32>,
    pub version: Option<String>,
    pub config: Option<String>,
    pub exe: Option<String>,
    /// Command name of the process that started the master.
    pub parent: Option<String>,
    pub running: bool,
    /// The binary can be executed from here, so a stopped command can be
    /// started again.
    pub startable: bool,
}

impl Service {
    /// The master is the main process of a container, or runs in one that is
    /// observed from outside.
    pub fn container(&self) -> bool {
        self.kind == Kind::Command && (self.nspid.is_some() || self.pid == Some(1))
    }

    /// Whether `action` makes sense for this service right now. The error is
    /// a short English reason shown next to the disabled button.
    pub fn can(&self, action: Action) -> Result<(), &'static str> {
        match (self.kind, action) {
            (_, Action::Start) if self.running => Err("already running"),
            (_, Action::Stop | Action::Reload) if !self.running => Err("not running"),
            (Kind::Systemd, _) => Ok(()),
            (Kind::Command, Action::Reload) => Ok(()),
            (Kind::Command, _) if self.nspid.is_some() => {
                Err("runs in another PID namespace (container): use its runtime")
            }
            (Kind::Command, _) if self.pid == Some(1) => {
                Err("PID 1 of this container: stopping it would stop the container")
            }
            (Kind::Command, Action::Stop) => Ok(()),
            (Kind::Command, Action::Start | Action::Restart) => {
                if self.startable {
                    Ok(())
                } else {
                    Err("the launch command is unknown or its binary is not reachable")
                }
            }
        }
    }
}

/// Services seen so far. A service whose master disappears is kept as
/// "stopped" for as long as it can be started again from here.
#[derive(Default)]
pub struct Registry {
    services: Vec<Service>,
    mock: bool,
    mock_stopped: HashSet<String>,
}

impl Registry {
    /// Registry for the demo mode: two fake services, controlled in memory.
    pub fn mock() -> Registry {
        Registry {
            mock: true,
            ..Default::default()
        }
    }

    /// Adds the installed PHP-FPM systemd units, so a stopped service is
    /// listed (and can be started) even when no master was ever seen.
    pub fn discover_units(&mut self) {
        for unit in systemd_units() {
            let id = format!("systemd:{unit}");
            if self.services.iter().any(|s| s.id == id) {
                continue;
            }
            self.services.push(Service {
                id,
                name: unit.clone(),
                kind: Kind::Systemd,
                version: crate::config::version_from_path(Path::new(&unit)),
                unit: Some(unit),
                user_unit: false,
                pid: None,
                nspid: None,
                config: None,
                exe: None,
                parent: None,
                running: false,
                startable: true,
            });
        }
    }

    /// Refreshes the registry from the masters of the latest scan and returns
    /// every known service, running ones and remembered ones.
    pub fn update(&mut self, masters: &[MasterInfo]) -> Vec<Service> {
        if self.mock {
            return self.mock_services();
        }
        let mut current: Vec<Service> = Vec::new();
        for master in masters {
            let mut service = from_master(master);
            if current.iter().any(|s| s.id == service.id) {
                service.id = format!("{}#{}", service.id, master.pid);
            }
            // Checking the binary costs two `stat` calls: reuse the answer
            // while the same master is alive.
            service.startable = match self
                .services
                .iter()
                .find(|s| s.id == service.id && s.pid == service.pid)
            {
                Some(known) => known.startable,
                None => startable(master),
            };
            current.push(service);
        }
        for known in &self.services {
            if current.iter().any(|s| s.id == known.id) {
                continue;
            }
            // Keep what can still be started; forget the rest.
            if known.kind == Kind::Systemd || known.startable {
                current.push(Service {
                    pid: None,
                    nspid: None,
                    running: false,
                    ..known.clone()
                });
            }
        }
        current.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        self.services = current.clone();
        current
    }

    pub fn find(&self, id: &str) -> Option<Service> {
        if self.mock {
            return self.mock_services().into_iter().find(|s| s.id == id);
        }
        self.services.iter().find(|s| s.id == id).cloned()
    }

    /// Demo mode: the action only flips the in-memory state.
    pub fn mock_execute(&mut self, service: &Service, action: Action) -> Result<String, String> {
        service.can(action)?;
        match action {
            Action::Stop => {
                self.mock_stopped.insert(service.id.clone());
            }
            Action::Start | Action::Restart => {
                self.mock_stopped.remove(&service.id);
            }
            Action::Reload => {}
        }
        Ok(format!("{} {} (mock)", action.as_str(), service.name))
    }

    fn mock_services(&self) -> Vec<Service> {
        let mut services = vec![
            Service {
                id: "systemd:php8.2-fpm.service".to_string(),
                name: "php8.2-fpm.service".to_string(),
                kind: Kind::Systemd,
                unit: Some("php8.2-fpm.service".to_string()),
                user_unit: false,
                pid: Some(4242),
                nspid: None,
                version: Some("8.2".to_string()),
                config: Some("/etc/php/8.2/fpm/php-fpm.conf".to_string()),
                exe: Some("/usr/sbin/php-fpm8.2".to_string()),
                parent: Some("systemd".to_string()),
                running: true,
                startable: true,
            },
            Service {
                id: "cmd:/etc/php/8.3/fpm/php-fpm.conf".to_string(),
                name: "php-fpm8.3".to_string(),
                kind: Kind::Command,
                unit: None,
                user_unit: false,
                pid: Some(4243),
                nspid: None,
                version: Some("8.3".to_string()),
                config: Some("/etc/php/8.3/fpm/php-fpm.conf".to_string()),
                exe: Some("/usr/sbin/php-fpm8.3".to_string()),
                parent: Some("tini".to_string()),
                running: true,
                startable: true,
            },
        ];
        for service in &mut services {
            if self.mock_stopped.contains(&service.id) {
                service.running = false;
                service.pid = None;
            }
        }
        services.sort_by(|a, b| a.name.cmp(&b.name));
        services
    }
}

fn from_master(master: &MasterInfo) -> Service {
    let (kind, id, name) = match &master.unit {
        Some(unit) => {
            let scope = if master.user_unit { "user:" } else { "" };
            (
                Kind::Systemd,
                format!("systemd:{scope}{unit}"),
                unit.clone(),
            )
        }
        None => {
            let name = master
                .exe
                .as_deref()
                .and_then(|exe| Path::new(exe).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "php-fpm".to_string());
            let what = master
                .config
                .as_deref()
                .or(master.exe.as_deref())
                .unwrap_or("php-fpm");
            // Two containers often share the same paths: only the PID tells
            // them apart when they are observed from the host.
            let id = match master.nspid {
                Some(_) => format!("cmd:{}:{what}", master.pid),
                None => format!("cmd:{what}"),
            };
            (Kind::Command, id, name)
        }
    };
    Service {
        id,
        name,
        kind,
        unit: master.unit.clone(),
        user_unit: master.user_unit,
        pid: Some(master.pid),
        nspid: master.nspid,
        version: master.version.clone(),
        config: master.config.clone(),
        exe: master.exe.clone(),
        parent: master.parent.clone(),
        running: true,
        startable: false,
    }
}

/// Effective UID of the monitor.
#[cfg(unix)]
pub fn own_uid() -> Option<u32> {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` takes no argument and cannot fail.
    Some(unsafe { geteuid() })
}

#[cfg(not(unix))]
pub fn own_uid() -> Option<u32> {
    None
}

/// Whether a process title can be believed. Anyone can name a process
/// "php-fpm: master process": only a master started by root or by the user
/// running the monitor may have its binary executed again, otherwise a local
/// user could have a privileged monitor run a program of their choice.
fn trusted_owner(master: &MasterInfo) -> bool {
    match (master.uid, own_uid()) {
        (Some(0), _) => true,
        (Some(owner), Some(me)) => owner == me,
        _ => false,
    }
}

/// A command can be started again when its master belongs to a trusted user
/// and the path of its binary resolves, in our own mount namespace, to the
/// very file the master is running.
fn startable(master: &MasterInfo) -> bool {
    if master.unit.is_some() {
        return true;
    }
    if master.nspid.is_some() || master.config.is_none() || !trusted_owner(master) {
        return false;
    }
    let Some(exe) = master.exe.as_deref() else {
        return false;
    };
    same_file(exe, &format!("/proc/{}/exe", master.pid))
}

#[cfg(unix)]
fn same_file(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_a: &str, _b: &str) -> bool {
    false
}

fn systemd_running() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// Installed PHP-FPM units, from `systemctl list-unit-files`.
fn systemd_units() -> Vec<String> {
    if !systemd_running() {
        return Vec::new();
    }
    let mut command = Command::new("systemctl");
    command.args([
        "list-unit-files",
        "--type=service",
        "--no-legend",
        "--no-pager",
        "*php*fpm*",
    ]);
    match run(&mut command, Duration::from_secs(5)) {
        Ok(out) => parse_unit_files(&out),
        Err(_) => Vec::new(),
    }
}

fn parse_unit_files(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|line| line.split_whitespace().next())
        // Template units (`php-fpm@.service`) cannot be started as such.
        .filter(|unit| unit.ends_with(".service") && !unit.contains("@.") && valid_unit(unit))
        .map(str::to_string)
        .collect()
}

/// Unit names only ever reach `systemctl` as a single argument, but anything
/// unexpected is still refused.
fn valid_unit(unit: &str) -> bool {
    !unit.is_empty()
        && !unit.starts_with('-')
        && unit
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | ':' | '\\'))
}

/// Runs `action` on a real service. Blocking: call it without holding a lock.
pub fn execute(service: &Service, action: Action) -> Result<String, String> {
    service.can(action)?;
    match service.kind {
        Kind::Systemd => systemctl(service, action),
        Kind::Command => match action {
            Action::Reload => signal_master(service, SIGUSR2).map(|_| "reload signal sent".into()),
            Action::Stop => stop_command(service).map(|_| "stopped".into()),
            Action::Start => start_command(service).map(|_| "started".into()),
            Action::Restart => {
                if service.running {
                    stop_command(service)?;
                }
                start_command(service).map(|_| "restarted".into())
            }
        },
    }
}

fn systemctl(service: &Service, action: Action) -> Result<String, String> {
    let unit = service
        .unit
        .as_deref()
        .filter(|u| valid_unit(u))
        .ok_or("invalid unit name")?;
    let base = |args: &[&str]| {
        let mut command = Command::new("systemctl");
        if service.user_unit {
            command.arg("--user");
        }
        command.args(args);
        command
    };
    // The unit was deduced from the master's cgroup: make sure systemd agrees
    // before acting on it.
    if let Some(pid) = service.pid {
        let main = run(
            &mut base(&["show", "--property=MainPID", "--value", "--", unit]),
            Duration::from_secs(5),
        )?;
        if main.trim().parse::<i32>().ok() != Some(pid) {
            return Err(format!(
                "{unit}: systemd reports main PID {} but the master is {pid}",
                main.trim()
            ));
        }
    }
    run(
        &mut base(&["--no-ask-password", action.as_str(), "--", unit]),
        Duration::from_secs(90),
    )
    .map(|_| format!("systemctl {} {unit}", action.as_str()))
}

fn signal_master(service: &Service, signal: i32) -> Result<(), String> {
    let pid = service.pid.ok_or("not running")?;
    if !crate::proc::is_master(pid) {
        return Err(format!("PID {pid} is no longer a PHP-FPM master"));
    }
    kill(pid, signal)
}

/// Graceful stop, then wait for the master to be gone.
fn stop_command(service: &Service) -> Result<(), String> {
    let pid = service.pid.ok_or("not running")?;
    signal_master(service, SIGQUIT)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while crate::proc::is_master(pid) {
        if Instant::now() >= deadline {
            return Err(format!(
                "PID {pid} is still shutting down after 30 s (workers finishing their requests?)"
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Starts the binary of a stopped command with its configuration file,
/// forcing it into the background so it outlives the monitor.
fn start_command(service: &Service) -> Result<(), String> {
    let exe = service.exe.as_deref().ok_or("unknown binary")?;
    let config = service.config.as_deref().ok_or("unknown configuration")?;
    let mut command = Command::new(exe);
    command.args(["--fpm-config", config, "--daemonize"]);
    run(&mut command, Duration::from_secs(30)).map(|_| ())
}

/// Runs a command with a deadline and returns its standard output, or its
/// error output when it fails.
fn run(command: &mut Command, timeout: Duration) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    // Drain both pipes from threads: a daemon that keeps them open must not
    // block us, and a chatty command must not block itself.
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.by_ref().take(64 * 1024).read_to_end(&mut buf);
            }
            let _ = tx.send(buf);
        });
        rx
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{program}: timed out after {} s",
                    timeout.as_secs()
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("{program}: {e}")),
        }
    };
    let text = |rx: std::sync::mpsc::Receiver<Vec<u8>>| {
        rx.recv_timeout(Duration::from_millis(500))
            .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
            .unwrap_or_default()
    };
    let (out, err) = (text(stdout), text(stderr));
    if status.success() {
        Ok(out)
    } else {
        let detail = if err.is_empty() { out } else { err };
        Err(if detail.is_empty() {
            format!("{program}: {status}")
        } else {
            detail
        })
    }
}

const SIGQUIT: i32 = 3;

#[cfg(all(
    target_os = "linux",
    not(any(
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    ))
))]
const SIGUSR2: i32 = 12;
#[cfg(all(target_os = "linux", any(target_arch = "mips", target_arch = "mips64")))]
const SIGUSR2: i32 = 17;
#[cfg(any(
    not(target_os = "linux"),
    target_arch = "sparc",
    target_arch = "sparc64"
))]
const SIGUSR2: i32 = 31;

/// `kill(2)`, straight from the C library the standard library already links:
/// the monitor ships in images that have neither `kill` nor a shell.
#[cfg(unix)]
fn kill(pid: i32, signal: i32) -> Result<(), String> {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid <= 1 {
        return Err(format!("refusing to signal PID {pid}"));
    }
    // SAFETY: `kill` takes two plain integers and has no memory-safety
    // requirement; a positive PID targets exactly one process.
    if unsafe { kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(format!(
            "cannot signal PID {pid}: {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(unix))]
fn kill(_pid: i32, _signal: i32) -> Result<(), String> {
    Err("signals are not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn master(pid: i32) -> MasterInfo {
        MasterInfo {
            pid,
            config: Some("/etc/php/8.2/fpm/php-fpm.conf".to_string()),
            version: Some("8.2".to_string()),
            exe: Some("/usr/sbin/php-fpm8.2".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn systemd_master_becomes_a_unit_service() {
        let mut m = master(100);
        m.unit = Some("php8.2-fpm.service".to_string());
        m.parent = Some("systemd".to_string());
        let services = Registry::default().update(&[m]);
        assert_eq!(services.len(), 1);
        let s = &services[0];
        assert_eq!(s.kind, Kind::Systemd);
        assert_eq!(s.id, "systemd:php8.2-fpm.service");
        assert_eq!(s.name, "php8.2-fpm.service");
        assert!(s.running && !s.container());
        assert_eq!(s.can(Action::Start), Err("already running"));
        for action in [Action::Stop, Action::Restart, Action::Reload] {
            assert_eq!(s.can(action), Ok(()));
        }
    }

    #[test]
    fn user_units_get_their_own_identifier() {
        let mut m = master(100);
        m.unit = Some("php-fpm.service".to_string());
        m.user_unit = true;
        let services = Registry::default().update(&[m]);
        assert_eq!(services[0].id, "systemd:user:php-fpm.service");
    }

    #[test]
    fn plain_command_is_signalled_not_systemctl() {
        let mut m = master(100);
        m.parent = Some("tini".to_string());
        let services = Registry::default().update(&[m]);
        let s = &services[0];
        assert_eq!(s.kind, Kind::Command);
        assert_eq!(s.name, "php-fpm8.2");
        assert_eq!(s.id, "cmd:/etc/php/8.2/fpm/php-fpm.conf");
        assert_eq!(s.can(Action::Reload), Ok(()));
        assert_eq!(s.can(Action::Stop), Ok(()));
        // /usr/sbin/php-fpm8.2 is not the binary of PID 100 on the test host.
        assert!(!s.startable);
        assert!(s.can(Action::Restart).is_err());
    }

    #[test]
    fn container_masters_can_only_be_reloaded() {
        let mut main_process = master(1);
        main_process.parent = None;
        let mut from_host = master(225_810);
        from_host.nspid = Some(6);
        from_host.config = Some("/usr/local/etc/php-fpm.conf".to_string());
        let services = Registry::default().update(&[main_process, from_host]);
        assert_eq!(services.len(), 2);
        for s in &services {
            assert!(s.container(), "{}", s.id);
            assert_eq!(s.can(Action::Reload), Ok(()));
            assert!(s.can(Action::Stop).is_err(), "{}", s.id);
            assert!(s.can(Action::Restart).is_err(), "{}", s.id);
        }
        assert!(services
            .iter()
            .any(|s| s.id == "cmd:225810:/usr/local/etc/php-fpm.conf"));
    }

    #[test]
    fn same_paths_in_two_masters_stay_distinct() {
        let services = Registry::default().update(&[master(100), master(200)]);
        assert_eq!(services.len(), 2);
        assert_ne!(services[0].id, services[1].id);
    }

    #[test]
    fn stopped_systemd_service_is_remembered() {
        let mut m = master(100);
        m.unit = Some("php8.2-fpm.service".to_string());
        let mut registry = Registry::default();
        registry.update(&[m]);
        let services = registry.update(&[]);
        assert_eq!(services.len(), 1);
        let s = &services[0];
        assert!(!s.running);
        assert_eq!(s.pid, None);
        assert_eq!(s.can(Action::Start), Ok(()));
        assert_eq!(s.can(Action::Restart), Ok(()));
        assert_eq!(s.can(Action::Stop), Err("not running"));
        assert_eq!(s.can(Action::Reload), Err("not running"));
        assert_eq!(registry.find(&s.id).as_ref(), Some(s));
    }

    #[test]
    fn stopped_command_that_cannot_be_started_is_forgotten() {
        let mut registry = Registry::default();
        registry.update(&[master(100)]);
        assert!(registry.update(&[]).is_empty());
    }

    #[test]
    fn mock_registry_simulates_actions() {
        let mut registry = Registry::mock();
        let services = registry.update(&[]);
        assert_eq!(services.len(), 2);
        assert_eq!(services[0].kind, Kind::Command);
        assert_eq!(services[1].kind, Kind::Systemd);
        let unit = registry.find("systemd:php8.2-fpm.service").unwrap();
        assert!(registry.mock_execute(&unit, Action::Start).is_err());
        registry.mock_execute(&unit, Action::Stop).unwrap();
        let stopped = registry.find(&unit.id).unwrap();
        assert!(!stopped.running);
        registry.mock_execute(&stopped, Action::Start).unwrap();
        assert!(registry.find(&unit.id).unwrap().running);
    }

    #[test]
    fn unit_file_listing_is_filtered() {
        let out = "php8.2-fpm.service enabled enabled\n\
                   php-fpm@.service static -\n\
                   phpsessionclean.timer enabled enabled\n\
                   --evil.service enabled enabled\n";
        assert_eq!(parse_unit_files(out), vec!["php8.2-fpm.service"]);
        assert!(valid_unit("php8.2-fpm.service"));
        assert!(!valid_unit("php fpm.service"));
        assert!(!valid_unit("a;b.service"));
        assert!(!valid_unit(""));
    }

    #[test]
    fn actions_round_trip_through_their_names() {
        for action in Action::ALL {
            assert_eq!(Action::parse(action.as_str()), Some(action));
        }
        assert_eq!(Action::parse("kill"), None);
        assert_eq!(Kind::Systemd.as_str(), "systemd");
        assert_eq!(Kind::Command.as_str(), "command");
    }

    #[test]
    fn run_reports_output_failure_and_missing_binaries() {
        assert!(run(
            &mut Command::new("fpm-monitor-no-such-binary"),
            Duration::from_secs(1)
        )
        .is_err());
        #[cfg(unix)]
        {
            let mut ok = Command::new("sh");
            ok.args(["-c", "echo hello"]);
            assert_eq!(run(&mut ok, Duration::from_secs(5)).as_deref(), Ok("hello"));
            let mut bad = Command::new("sh");
            bad.args(["-c", "echo nope >&2; exit 3"]);
            assert_eq!(
                run(&mut bad, Duration::from_secs(5)),
                Err("nope".to_string())
            );
            let mut slow = Command::new("sh");
            slow.args(["-c", "sleep 5"]);
            let err = run(&mut slow, Duration::from_millis(100)).unwrap_err();
            assert!(err.contains("timed out"), "{err}");
        }
    }

    #[test]
    fn execute_refuses_what_cannot_be_done() {
        let mut registry = Registry::mock();
        let command = registry.update(&[])[0].clone();
        assert_eq!(command.kind, Kind::Command);
        // Running: no start. The message is the reason shown in the UI.
        assert_eq!(
            execute(&command, Action::Start),
            Err("already running".into())
        );

        // The PID is not a PHP-FPM master: nothing is signalled or stopped.
        let stale = Service {
            pid: Some(i32::MAX),
            ..command.clone()
        };
        assert!(execute(&stale, Action::Reload)
            .unwrap_err()
            .contains("no longer"));
        assert!(execute(&stale, Action::Stop).is_err());
        assert!(execute(&stale, Action::Restart).is_err());

        // Stopped, with a binary that does not exist.
        let gone = Service {
            pid: None,
            running: false,
            exe: Some("/nonexistent/php-fpm".into()),
            ..command.clone()
        };
        assert!(execute(&gone, Action::Start)
            .unwrap_err()
            .contains("/nonexistent/php-fpm"));
        assert!(execute(&gone, Action::Restart).is_err());
        assert_eq!(execute(&gone, Action::Stop), Err("not running".into()));
        let unknown = Service {
            exe: None,
            ..gone.clone()
        };
        assert_eq!(start_command(&unknown), Err("unknown binary".into()));

        // A unit name that is not one is never handed to systemctl.
        let unit = Service {
            unit: Some("--evil".into()),
            pid: None,
            running: false,
            ..registry.find("systemd:php8.2-fpm.service").unwrap()
        };
        assert_eq!(
            execute(&unit, Action::Start),
            Err("invalid unit name".into())
        );
    }

    #[test]
    fn startable_needs_the_very_same_binary() {
        let mut m = master(std::process::id() as i32);
        m.uid = own_uid();
        // A look-alike master owned by somebody else is never executed.
        let mut foreign = m.clone();
        foreign.exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        foreign.uid = own_uid().map(|uid| uid + 1).filter(|uid| *uid != 0);
        assert!(!startable(&foreign));
        foreign.uid = None;
        assert!(!startable(&foreign));
        // Our own executable, through its real path: reachable.
        m.exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        #[cfg(target_os = "linux")]
        assert!(startable(&m));
        // Another file, another namespace, or no configuration: not startable.
        let mut other = m.clone();
        other.exe = Some("/bin/sh".into());
        assert!(!startable(&other));
        let mut nested = m.clone();
        nested.nspid = Some(7);
        assert!(!startable(&nested));
        let mut bare = m.clone();
        bare.config = None;
        assert!(!startable(&bare));
        m.unit = Some("php-fpm.service".into());
        assert!(startable(&m));
        assert!(!same_file("/nonexistent/a", "/nonexistent/b"));
        // Discovering units must never fail, with or without systemd.
        let mut registry = Registry::default();
        registry.discover_units();
        assert!(registry.update(&[]).iter().all(|s| s.kind == Kind::Systemd));
    }

    #[test]
    fn signalling_guards() {
        assert!(kill(1, SIGUSR2).is_err());
        assert!(kill(0, SIGQUIT).is_err());
        let service = Service {
            pid: Some(i32::MAX),
            ..Registry::mock().update(&[])[0].clone()
        };
        // Not a PHP-FPM master: nothing is signalled.
        assert!(signal_master(&service, SIGUSR2).is_err());
    }
}
