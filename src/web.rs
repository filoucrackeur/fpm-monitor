//! Web UI mode (`--watch`): a tiny dependency-free HTTP server, a background
//! sampler and a JSON snapshot consumed by the embedded single-page app.
//!
//! Everything is standard library only. The server binds to loopback and never
//! makes an outgoing request. It is read-only unless `--control` is given, in
//! which case `POST /api/service` can start, stop, restart or reload a service.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::access;
use crate::config::Config;
use crate::data::{self, Row};
use crate::service::{self, Action, Registry, Service};
use crate::{i18n, logs, phpinfo, proc, worker};

/// Number of history points kept for the charts.
pub const HISTORY_LEN: usize = 60;
/// Default web port.
pub const DEFAULT_PORT: u16 = 8471;

const INDEX_HTML: &str = include_str!("web/index.html");

/// The php.net Fira webfonts, bundled so the page makes no outgoing request.
const FONTS: &[(&str, &[u8])] = &[
    (
        "/fonts/FiraSans-Book.woff2",
        include_bytes!("web/fonts/FiraSans-Book.woff2"),
    ),
    (
        "/fonts/FiraSans-BookItalic.woff2",
        include_bytes!("web/fonts/FiraSans-BookItalic.woff2"),
    ),
    (
        "/fonts/FiraSans-Medium.woff2",
        include_bytes!("web/fonts/FiraSans-Medium.woff2"),
    ),
    (
        "/fonts/FiraSans-MediumItalic.woff2",
        include_bytes!("web/fonts/FiraSans-MediumItalic.woff2"),
    ),
    (
        "/fonts/FiraMono-Regular.woff2",
        include_bytes!("web/fonts/FiraMono-Regular.woff2"),
    ),
    (
        "/fonts/FiraMono-Bold.woff2",
        include_bytes!("web/fonts/FiraMono-Bold.woff2"),
    ),
];

fn font_bytes(path: &str) -> Option<&'static [u8]> {
    FONTS
        .iter()
        .find(|(route, _)| *route == path)
        .map(|(_, body)| *body)
}
/// fpm-monitor favicon served at /favicon.ico.
const FAVICON: &[u8] = include_bytes!("web/favicon.ico");
/// Elephant mascot shown in the web header, served at /elephant.png.
const ELEPHANT: &[u8] = include_bytes!("web/elephant.png");

#[derive(Clone)]
pub struct WorkerView {
    pub pid: i32,
    pub state: char,
    pub rss_kb: i64,
    /// Start time of the process, to detect a recycled PID.
    pub start: u64,
}

#[derive(Clone)]
pub struct PoolView {
    /// Unique key of the pool (may carry an `@version` suffix).
    pub name: String,
    /// Real pool name, as found in the logs.
    pub pool: String,
    /// Identifier of the service running this pool.
    pub service: Option<String>,
    /// Workers in an abnormal state (D, Z or T).
    pub abnormal: usize,
    /// PHP-FPM version running this pool, when identifiable.
    pub version: Option<String>,
    pub pm: Option<String>,
    /// Value of the `listen` directive (Unix socket or TCP address).
    pub listen: Option<String>,
    pub workers: usize,
    pub running: usize,
    pub idle: usize,
    pub backlog: Option<u32>,
    pub backlog_max: Option<u32>,
    pub max_children: Option<u32>,
    pub max_requests: Option<u32>,
    pub min_spare: Option<u32>,
    pub max_spare: Option<u32>,
    pub memory_kb: i64,
    /// Effective PHP `memory_limit` for this pool, in bytes.
    pub memory_limit: Option<u64>,
    pub worker_list: Vec<WorkerView>,
    /// Requests completed since the previous sample (access log).
    pub requests: u32,
}

#[derive(Clone)]
pub struct LogView {
    pub name: String,
    pub pool: String,
    pub service: Option<String>,
    pub php_path: Option<String>,
    pub slow_path: Option<String>,
    pub access_path: Option<String>,
    pub php: Vec<String>,
    pub slow: Vec<String>,
    pub access: Vec<String>,
}

#[derive(Clone)]
pub struct PoolConfigView {
    pub name: String,
    pub version: Option<String>,
    pub config_file: Option<String>,
    pub directives: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct InstallationView {
    pub label: String,
    pub version: Option<String>,
    pub configs: Vec<String>,
    pub pools: Vec<String>,
}

#[derive(Clone, Default)]
pub struct ConfigView {
    pub globals: Vec<(String, String)>,
    pub pools: Vec<PoolConfigView>,
    pub installations: Vec<InstallationView>,
}

#[derive(Clone)]
pub struct HistPool {
    pub name: String,
    pub workers: usize,
    pub running: usize,
    pub idle: usize,
    pub backlog: Option<u32>,
    pub requests: u32,
    pub memory_kb: i64,
}

#[derive(Clone)]
pub struct Sample {
    pub time: u64,
    pub pools: Vec<HistPool>,
}

pub struct State {
    pub mock: bool,
    pub interval: u64,
    pub updated: u64,
    pub error: Option<String>,
    pub requests: u32,
    pub total_requests: u64,
    pub masters: Vec<i32>,
    /// Master details (config path, PHP version) for multi-version installs.
    pub master_info: Vec<proc::MasterInfo>,
    /// Services running the pools, in display order.
    pub services: Vec<Service>,
    /// Service actions are enabled (`--control`).
    pub control: bool,
    pub pools: Vec<PoolView>,
    pub logs: Vec<LogView>,
    pub config: ConfigView,
    pub history: Vec<Sample>,
    /// RAM reported by the OS, used as a reference for the total memory card.
    pub machine: Option<proc::MemInfo>,
    /// PHP memory budget configured for the pools, in KB.
    pub php_memory_kb: u64,
}

impl State {
    fn new(collected: Collected, interval: u64, mock: bool) -> State {
        let now = now_secs();
        let requests: u32 = collected.requests.values().copied().sum();
        let mut state = State {
            mock,
            interval,
            updated: now,
            error: collected.error,
            requests,
            total_requests: requests as u64,
            masters: collected.masters,
            master_info: collected.master_info,
            services: collected.services,
            control: false,
            pools: collected.pools,
            logs: collected.logs,
            config: collected.config,
            history: Vec::new(),
            machine: collected.machine,
            php_memory_kb: collected.php_memory_kb,
        };
        state.record(now);
        state
    }

    fn record(&mut self, now: u64) {
        if self.error.is_some() {
            return;
        }
        let pools = self
            .pools
            .iter()
            .map(|p| HistPool {
                name: p.name.clone(),
                workers: p.workers,
                running: p.running,
                idle: p.idle,
                backlog: p.backlog,
                requests: p.requests,
                memory_kb: p.memory_kb,
            })
            .collect();
        self.history.push(Sample { time: now, pools });
        if self.history.len() > HISTORY_LEN {
            self.history.remove(0);
        }
    }

    fn apply(&mut self, collected: Collected) {
        let now = now_secs();
        let requests: u32 = collected.requests.values().copied().sum();
        self.updated = now;
        self.error = collected.error;
        self.requests = requests;
        self.total_requests = self.total_requests.saturating_add(requests as u64);
        self.config = collected.config;
        self.machine = collected.machine;
        self.php_memory_kb = collected.php_memory_kb;
        if self.error.is_none() {
            self.masters = collected.masters;
            self.master_info = collected.master_info;
            self.services = collected.services;
            self.pools = collected.pools;
            self.logs = collected.logs;
        }
        self.record(now);
    }

    /// Serialises the whole snapshot as JSON (the shape the page expects).
    pub fn to_json(&self) -> String {
        let pools: Vec<String> = self.pools.iter().map(pool_json).collect();
        let logs: Vec<String> = self.logs.iter().map(log_json).collect();
        let pool_configs: Vec<String> = self
            .config
            .pools
            .iter()
            .map(|p| {
                format!(
                    "{{\"name\":\"{}\",\"version\":{},\"config_file\":{},\"directives\":{}}}",
                    esc(&p.name),
                    opt_str(p.version.as_deref()),
                    opt_str(p.config_file.as_deref()),
                    pairs_json(&p.directives)
                )
            })
            .collect();
        let installations: Vec<String> = self
            .config
            .installations
            .iter()
            .map(|i| {
                format!(
                    "{{\"label\":\"{}\",\"version\":{},\"configs\":{},\"pools\":{}}}",
                    esc(&i.label),
                    opt_str(i.version.as_deref()),
                    strings_json(&i.configs),
                    strings_json(&i.pools)
                )
            })
            .collect();
        let history: Vec<String> = self
            .history
            .iter()
            .map(|s| {
                let points: Vec<String> = s
                    .pools
                    .iter()
                    .map(|p| {
                        format!(
                            "{{\"name\":\"{}\",\"workers\":{},\"running\":{},\"idle\":{},\"backlog\":{},\"requests\":{},\"memory_kb\":{}}}",
                            esc(&p.name),
                            p.workers,
                            p.running,
                            p.idle,
                            opt_u32(p.backlog),
                            p.requests,
                            p.memory_kb
                        )
                    })
                    .collect();
                format!("{{\"time\":{},\"pools\":[{}]}}", s.time, points.join(","))
            })
            .collect();
        let masters: Vec<String> = self.masters.iter().map(|m| m.to_string()).collect();
        let master_info: Vec<String> = self
            .master_info
            .iter()
            .map(|m| {
                format!(
                    "{{\"pid\":{},\"config\":{},\"version\":{}}}",
                    m.pid,
                    opt_str(m.config.as_deref()),
                    opt_str(m.version.as_deref())
                )
            })
            .collect();
        let services: Vec<String> = self.services.iter().map(service_json).collect();
        format!(
            "{{\"mock\":{},\"interval\":{},\"updated\":{},\"error\":{},\"control\":{},\
             \"requests\":{},\"total_requests\":{},\"masters\":[{}],\"master_info\":[{}],\
             \"services\":[{}],\"machine_total_kb\":{},\"machine_available_kb\":{},\"php_memory_kb\":{},\
             \"pools\":[{}],\"logs\":[{}],\
             \"config\":{{\"globals\":{},\"pools\":[{}],\"installations\":[{}]}},\"history\":[{}]}}",
            self.mock,
            self.interval,
            self.updated,
            opt_str(self.error.as_deref()),
            self.control,
            self.requests,
            self.total_requests,
            masters.join(","),
            master_info.join(","),
            services.join(","),
            self.machine.map(|m| m.total_kb).unwrap_or(0),
            self.machine.map(|m| m.available_kb).unwrap_or(0),
            self.php_memory_kb,
            pools.join(","),
            logs.join(","),
            pairs_json(&self.config.globals),
            pool_configs.join(","),
            installations.join(","),
            history.join(",")
        )
    }
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    cache: &'static str,
    /// Methods advertised with a 405.
    allow: &'static str,
}

const TEXT: &str = "text/plain; charset=utf-8";
const JSON: &str = "application/json; charset=utf-8";

impl Response {
    fn new(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status,
            content_type,
            body: body.into(),
            cache: "no-store",
            allow: "GET, HEAD",
        }
    }

    fn text(status: u16, body: impl Into<Vec<u8>>) -> Response {
        Response::new(status, TEXT, body)
    }

    /// `{"ok":false,"error":"…"}` with the given status.
    fn failure(status: u16, error: &str) -> Response {
        Response::new(
            status,
            JSON,
            format!("{{\"ok\":false,\"error\":\"{}\"}}", esc(error)),
        )
    }

    fn font(body: &'static [u8]) -> Response {
        Response {
            status: 200,
            content_type: "font/woff2",
            body: body.to_vec(),
            cache: "public, max-age=31536000, immutable",
            allow: "GET, HEAD",
        }
    }

    fn image(body: &'static [u8]) -> Response {
        Response {
            status: 200,
            content_type: "image/png",
            body: body.to_vec(),
            cache: "public, max-age=31536000, immutable",
            allow: "GET, HEAD",
        }
    }

    fn reason(&self) -> &'static str {
        match self.status {
            200 => "OK",
            204 => "No Content",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Content Too Large",
            431 => "Request Header Fields Too Large",
            _ => "Internal Server Error",
        }
    }
}

/// Accepts a port in the `1-65535` range. `None` for anything else,
/// including `0` (the OS would pick an ephemeral port, which the CLI cannot
/// advertise) and non-numeric values.
pub fn parse_port(value: &str) -> Option<u16> {
    match value.parse::<u32>() {
        Ok(n) if (1..=65535).contains(&n) => Some(n as u16),
        _ => None,
    }
}

/// How the web UI is started.
pub struct Options {
    pub interval: Duration,
    pub port: u16,
    /// Serve demo data instead of reading the system.
    pub mock: bool,
    /// Allow service actions through `POST /api/service`.
    pub control: bool,
    /// UID of the launcher, to keep only its own masters when restricted.
    pub uid: Option<u32>,
}

/// Everything the request threads share.
pub struct Server {
    state: Mutex<State>,
    registry: Mutex<Registry>,
    /// Per-pool `phpinfo()` documents, collected on demand (refresh button).
    phpinfo: Mutex<HashMap<String, phpinfo::Info>>,
    mock: bool,
    control: bool,
    /// Random value embedded in the page and required by every action: a
    /// page from another origin cannot read it, so it cannot forge a request.
    token: String,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sampling context: what must survive from one sample to the next.
struct Sampler {
    cfg: Config,
    allowed: Option<HashSet<String>>,
    uid: Option<u32>,
    mock: bool,
    access: AccessTracker,
}

impl Server {
    fn new(sampler: &mut Sampler, interval: u64, control: bool) -> Server {
        let mut registry = if sampler.mock {
            Registry::mock()
        } else {
            Registry::default()
        };
        // A restricted user cannot control system units: do not list them.
        if !sampler.mock && sampler.allowed.is_none() {
            registry.discover_units();
        }
        let mut state = State::new(collect_with(sampler, &mut registry), interval, sampler.mock);
        state.control = control;
        Server {
            state: Mutex::new(state),
            registry: Mutex::new(registry),
            phpinfo: Mutex::new(HashMap::new()),
            mock: sampler.mock,
            control,
            token: random_token(),
        }
    }

    fn sample(&self, sampler: &mut Sampler) {
        let collected = {
            let mut registry = lock(&self.registry);
            collect_with(sampler, &mut registry)
        };
        lock(&self.state).apply(collected);
    }
}

/// 128 unpredictable bits without any dependency: the standard library seeds
/// each `RandomState` from the operating system.
fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    (0..2u64)
        .map(|i| {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u64(i);
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

/// Starts the web UI and blocks forever (Ctrl-C terminates the process).
pub fn run(cfg: Config, allowed: Option<HashSet<String>>, options: Options) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", options.port))?;
    let secs = options.interval.as_secs().max(1);
    println!(
        "{}",
        i18n::l()
            .web_serving
            .replace("{}", &options.port.to_string())
    );
    let mut sampler = Sampler {
        cfg,
        allowed,
        uid: options.uid,
        mock: options.mock,
        access: AccessTracker::default(),
    };
    let server = Arc::new(Server::new(&mut sampler, secs, options.control));
    let background = Arc::clone(&server);
    let interval = options.interval;
    thread::spawn(move || loop {
        thread::sleep(interval);
        background.sample(&mut sampler);
    });
    for stream in listener.incoming().flatten() {
        let server = Arc::clone(&server);
        thread::spawn(move || handle_conn(stream, &server));
    }
    Ok(())
}

/// Tracks access-log sizes to count completed requests
/// between two samples, without reading the whole file each pass.
#[derive(Default)]
struct AccessTracker {
    /// pool -> (log path, size read on the previous pass)
    files: HashMap<String, (String, u64)>,
}

impl AccessTracker {
    fn appended(&mut self, name: &str, path: Option<&str>) -> u32 {
        let path = match path {
            Some(path) if !path.is_empty() => path,
            _ => {
                self.files.remove(name);
                return 0;
            }
        };
        let size = match fs::metadata(path) {
            Ok(meta) => meta.len(),
            Err(_) => {
                self.files.remove(name);
                return 0;
            }
        };
        let previous = self
            .files
            .get(name)
            .filter(|(seen, _)| seen == path)
            .map(|(_, size)| *size);
        self.files
            .insert(name.to_string(), (path.to_string(), size));
        match previous {
            // Rotation, truncation or log change: count nothing
            // to avoid inventing traffic.
            Some(old) if old <= size => count_newlines(path, old, size),
            _ => 0,
        }
    }
}

fn count_newlines(path: &str, from: u64, to: u64) -> u32 {
    if to <= from {
        return 0;
    }
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return 0,
    };
    if file.seek(SeekFrom::Start(from)).is_err() {
        return 0;
    }
    let mut buf = [0u8; 8192];
    let mut remaining = to - from;
    let mut count = 0u32;
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let read = match file.read(&mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        count += buf[..read].iter().filter(|&&b| b == b'\n').count() as u32;
        remaining -= read as u64;
    }
    count
}

struct Collected {
    error: Option<String>,
    requests: HashMap<String, u32>,
    masters: Vec<i32>,
    master_info: Vec<proc::MasterInfo>,
    services: Vec<Service>,
    pools: Vec<PoolView>,
    logs: Vec<LogView>,
    config: ConfigView,
    machine: Option<proc::MemInfo>,
    php_memory_kb: u64,
}

/// PHP memory budget used as a reference for the total memory card: the global
/// `memory_limit` when set, otherwise the sum of the pool-specific limits.
fn php_memory_kb(cfg: &Config) -> u64 {
    if let Some(global) = cfg.global_memory_limit {
        if global > 0 {
            return global / 1024;
        }
    }
    cfg.pools
        .values()
        .filter_map(|p| p.memory_limit)
        .sum::<u64>()
        / 1024
}

#[cfg(test)]
fn collect(cfg: &Config, mock: bool) -> Collected {
    let mut sampler = Sampler {
        cfg: cfg.clone(),
        allowed: None,
        uid: None,
        mock,
        access: AccessTracker::default(),
    };
    let mut registry = if mock {
        Registry::mock()
    } else {
        Registry::default()
    };
    collect_with(&mut sampler, &mut registry)
}

fn log_views(pool_logs: &[logs::PoolLogs], rows: &[Row]) -> Vec<LogView> {
    pool_logs
        .iter()
        .zip(rows)
        .map(|(l, row)| LogView {
            name: l.name.clone(),
            pool: row.pool.clone(),
            service: row.service.clone(),
            php_path: l.php_log.clone(),
            slow_path: l.slow_log.clone(),
            access_path: l.access_log.clone(),
            php: l.php.clone(),
            slow: l.slow.clone(),
            access: l.access.clone(),
        })
        .collect()
}

/// Takes one sample: processes, services, logs, and the requests counted via
/// the lines added to the access logs since the previous sample. In demo
/// mode, simulated traffic is generated.
fn collect_with(sampler: &mut Sampler, registry: &mut Registry) -> Collected {
    let cfg = &sampler.cfg;
    if sampler.mock {
        let services = registry.update(&[]);
        let mut rows = data::mock_rows(cfg);
        for row in &mut rows {
            let stopped = services
                .iter()
                .any(|s| Some(&s.id) == row.service.as_ref() && !s.running);
            if stopped {
                row.stop();
            }
        }
        let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        let tick = now_secs();
        let requests = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let n = tick
                    .wrapping_mul(7)
                    .wrapping_add(i as u64 * 13)
                    .wrapping_div(11)
                    % 23;
                let count = if row.workers == 0 { 0 } else { 2 + n as u32 };
                (row.name.clone(), count)
            })
            .collect();
        let pools = pool_views(&rows, &requests, cfg);
        let masters: Vec<i32> = services.iter().filter_map(|s| s.pid).collect();
        let master_info = services
            .iter()
            .filter(|s| s.running)
            .map(|s| proc::MasterInfo {
                pid: s.pid.unwrap_or(0),
                config: s.config.clone(),
                version: s.version.clone(),
                ..Default::default()
            })
            .collect();
        return Collected {
            error: None,
            requests,
            masters,
            master_info,
            services,
            pools,
            logs: log_views(&logs::mock(&names), &rows),
            config: config_view(cfg),
            machine: proc::machine_memory(),
            php_memory_kb: php_memory_kb(cfg),
        };
    }

    let scan = match proc::scan() {
        Ok(scan) => scan,
        Err(e) => {
            return Collected {
                error: Some(e.to_string()),
                requests: HashMap::new(),
                masters: Vec::new(),
                master_info: Vec::new(),
                services: Vec::new(),
                pools: Vec::new(),
                logs: Vec::new(),
                config: config_view(cfg),
                machine: proc::machine_memory(),
                php_memory_kb: php_memory_kb(cfg),
            }
        }
    };
    let scan = access::filter_scan(scan, &sampler.allowed, sampler.uid);
    let masters = scan.masters.clone();
    let master_info = scan.master_info.clone();
    let services = registry.update(&scan.master_info);
    let rows = data::build_rows(scan, cfg, &services);
    let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
    let pool_logs = logs::collect(cfg, &names, 100);
    let requests = pool_logs
        .iter()
        .map(|log| {
            (
                log.name.clone(),
                sampler
                    .access
                    .appended(&log.name, log.access_log.as_deref()),
            )
        })
        .collect();
    let pools = pool_views(&rows, &requests, cfg);
    Collected {
        error: None,
        requests,
        masters,
        master_info,
        services,
        pools,
        logs: log_views(&pool_logs, &rows),
        config: config_view(cfg),
        machine: proc::machine_memory(),
        php_memory_kb: php_memory_kb(cfg),
    }
}

fn pool_views(rows: &[Row], requests: &HashMap<String, u32>, cfg: &Config) -> Vec<PoolView> {
    rows.iter()
        .map(|r| {
            let memory_kb = r
                .scan
                .as_ref()
                .map(|s| s.workers.iter().map(|w| w.rss_kb.max(0)).sum())
                .unwrap_or(0);
            let worker_list = r
                .scan
                .as_ref()
                .map(|s| {
                    s.workers
                        .iter()
                        .map(|w| WorkerView {
                            pid: w.pid,
                            state: w.state,
                            rss_kb: w.rss_kb,
                            start: w.start,
                        })
                        .collect()
                })
                .unwrap_or_default();
            PoolView {
                name: r.name.clone(),
                pool: r.pool.clone(),
                service: r.service.clone(),
                abnormal: r.abnormal,
                version: r
                    .cfg
                    .as_ref()
                    .and_then(|c| c.version.clone())
                    .or_else(|| r.scan.as_ref().and_then(|s| s.version.clone())),
                pm: r.cfg.as_ref().and_then(|c| c.pm.clone()),
                listen: r.cfg.as_ref().and_then(|c| c.listen.clone()),
                workers: r.workers,
                running: r.running,
                idle: r.idle,
                backlog: r.backlog,
                backlog_max: r.backlog_max,
                max_children: r.cfg.as_ref().and_then(|c| c.max_children),
                max_requests: r.cfg.as_ref().and_then(|c| c.max_requests),
                min_spare: r.cfg.as_ref().and_then(|c| c.min_spare_servers),
                max_spare: r.cfg.as_ref().and_then(|c| c.max_spare_servers),
                memory_kb,
                memory_limit: r
                    .cfg
                    .as_ref()
                    .and_then(|c| c.memory_limit)
                    .or(cfg.global_memory_limit),
                worker_list,
                requests: requests.get(&r.name).copied().unwrap_or(0),
            }
        })
        .collect()
}

fn config_view(cfg: &Config) -> ConfigView {
    let mut pools: Vec<PoolConfigView> = cfg
        .pools
        .iter()
        .map(|(name, p)| PoolConfigView {
            name: if p.name.is_empty() {
                name.clone()
            } else {
                p.name.clone()
            },
            version: p.version.clone(),
            config_file: p
                .config_file
                .as_ref()
                .map(|f| f.to_string_lossy().into_owned()),
            directives: p.raw.clone(),
        })
        .collect();
    pools.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.version.cmp(&b.version)));
    let installations = cfg
        .installations()
        .into_iter()
        .map(|i| InstallationView {
            label: i.label,
            version: i.version,
            configs: i
                .configs
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            pools: i.pools,
        })
        .collect();
    ConfigView {
        globals: cfg.globals.clone(),
        pools,
        installations,
    }
}

/// Decodes `%XX` escapes and `+` in a query or form value. Works on bytes:
/// a stray `%` next to a multi-byte character must not split it.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => match (
                bytes.get(i + 1).copied().and_then(hex),
                bytes.get(i + 2).copied().and_then(hex),
            ) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|part| {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        if name == key {
            Some(percent_decode(value))
        } else {
            None
        }
    })
}

/// True for the names a browser uses to reach a loopback-only server.
///
/// Anything else in the `Host` header means the page was reached through a
/// foreign name resolving to 127.0.0.1 (DNS rebinding): such a page could
/// otherwise read the dashboard, and its token, from the visitor's browser.
fn loopback_host(host: &str) -> bool {
    let host = host.trim();
    // Strip the port: `[::1]:8471`, `127.0.0.1:8471`, `localhost:8471`.
    let name = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((addr, _)) => addr,
            None => return false,
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
            _ => host,
        }
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" {
        return true;
    }
    name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// `http://127.0.0.1:8471` → `127.0.0.1:8471`.
fn origin_host(origin: &str) -> Option<&str> {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))?;
    Some(rest.split('/').next().unwrap_or(rest))
}

/// One parsed HTTP request. Only what the server needs is kept.
#[derive(Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
    pub origin: Option<String>,
    pub token: Option<String>,
    pub body: String,
    /// User owning the client end of the connection, when it can be found.
    pub peer_uid: Option<u32>,
}

impl Request {
    #[cfg(test)]
    fn get(path: &str) -> Request {
        Request {
            method: "GET".to_string(),
            path: path.to_string(),
            host: Some("127.0.0.1:8471".to_string()),
            // The operator: the user running the tests.
            peer_uid: service::own_uid().or(Some(0)),
            ..Default::default()
        }
    }
}

/// Answers a request. Slow work (FastCGI, `systemctl`, signals) is done
/// without holding the state lock, so the sampler and the other requests are
/// never blocked behind it.
pub fn respond(server: &Server, request: &Request) -> Response {
    if let Some(host) = &request.host {
        if !loopback_host(host) {
            return Response::text(
                403,
                "forbidden: fpm-monitor only answers on 127.0.0.1 / localhost\n",
            );
        }
    }
    let (path, query) = request
        .path
        .split_once('?')
        .unwrap_or((request.path.as_str(), ""));
    match (request.method.as_str(), path) {
        ("POST", "/api/service") => service_action(server, request),
        ("GET" | "HEAD", "/api/worker") => worker_route(server, query, request),
        (_, "/api/service") => {
            let mut response = Response::text(405, "method not allowed\n");
            response.allow = "POST";
            response
        }
        ("GET" | "HEAD", _) => route(server, path, query),
        _ => Response::text(405, "method not allowed\n"),
    }
}

fn route(server: &Server, path: &str, query: &str) -> Response {
    match path {
        "/" | "/index.html" => Response::new(
            200,
            "text/html; charset=utf-8",
            INDEX_HTML
                .replace("__APP_VERSION__", env!("CARGO_PKG_VERSION"))
                .replace(
                    "__CONTROL_TOKEN__",
                    if server.control { &server.token } else { "" },
                ),
        ),
        "/api/state" => Response::new(200, JSON, lock(&server.state).to_json()),
        "/api/i18n" => Response::new(200, JSON, i18n_json()),
        "/api/phpinfo" => phpinfo_route(server, query),
        "/favicon.ico" => Response::new(200, "image/x-icon", FAVICON),
        "/elephant.png" => Response::image(ELEPHANT),
        _ => match font_bytes(path) {
            Some(body) => Response::font(body),
            None => Response::text(404, "not found\n"),
        },
    }
}

fn phpinfo_route(server: &Server, query: &str) -> Response {
    let Some(name) = query_value(query, "pool") else {
        return Response::text(400, "Missing pool: use /api/phpinfo?pool=<name>\n");
    };
    let (real, listen) = {
        let state = lock(&server.state);
        match state.pools.iter().find(|p| p.name == name) {
            Some(pool) => (pool.pool.clone(), pool.listen.clone()),
            None => return Response::text(404, format!("Unknown pool: {name}\n")),
        }
    };
    let refresh = query.split('&').any(|part| part == "refresh=1");
    let known = lock(&server.phpinfo).contains_key(&name);
    if refresh || !known {
        // The document comes from this pool's own FastCGI listener. The
        // request can take seconds: no lock is held meanwhile.
        let fresh = phpinfo::collect_pool(&real, listen.as_deref(), server.mock);
        lock(&server.phpinfo).insert(name.clone(), fresh);
    }
    let cache = lock(&server.phpinfo);
    match cache.get(&name) {
        Some(info) => match &info.error {
            Some(error) => Response::text(200, format!("Unable to read phpinfo(): {error}\n")),
            None => Response::new(200, "text/html; charset=utf-8", info.html.clone()),
        },
        None => Response::text(404, format!("Unknown pool: {name}\n")),
    }
}

/// Everything known about one worker, for its debugging page. Only a PID
/// currently listed in a visible pool is accepted: the route cannot be used
/// to inspect arbitrary processes.
fn worker_route(server: &Server, query: &str, request: &Request) -> Response {
    let Some(pid) = query_value(query, "pid").and_then(|v| v.parse::<i32>().ok()) else {
        return Response::failure(400, "missing or invalid pid: use /api/worker?pid=<pid>");
    };
    let found = {
        let state = lock(&server.state);
        state.pools.iter().find_map(|pool| {
            let worker = pool.worker_list.iter().find(|w| w.pid == pid)?;
            let log = state.logs.iter().find(|l| l.name == pool.name);
            let service = pool
                .service
                .as_ref()
                .and_then(|id| state.services.iter().find(|s| &s.id == id))
                .map(|s| s.name.clone());
            Some((
                pool.clone(),
                worker.clone(),
                service,
                log.map(|l| worker::slow_trace(&l.slow, pid))
                    .unwrap_or_default(),
                log.map(|l| worker::log_mentions(&l.php, pid))
                    .unwrap_or_default(),
                log.and_then(|l| l.slow_path.clone()),
            ))
        })
    };
    let Some((pool, view, service, mut slow_trace, log, slow_path)) = found else {
        return Response::failure(404, "unknown worker");
    };
    if server.mock && worker::abnormal(view.state) {
        slow_trace = [
            format!("[30-Nov-2026 10:12:04]  [pool {}] pid {pid}", pool.pool),
            "script_filename = /var/www/api/public/index.php".to_string(),
            "[0x00007f2c1a815230] execute() /var/www/api/vendor/doctrine/dbal/src/Statement.php:212".to_string(),
            "[0x00007f2c1a8151a0] fetchOrders() /var/www/api/src/Repository/OrderRepository.php:87".to_string(),
            "[0x00007f2c1a815090] list() /var/www/api/src/Controller/OrderController.php:41".to_string(),
            "[0x00007f2c1a815020] handle() /var/www/api/public/index.php:12".to_string(),
        ]
        .to_vec();
    }
    let mut detail = if server.mock {
        mock_detail(&view)
    } else if worker::same_process(pid, view.start) {
        worker::detail(pid)
    } else {
        // The PID now belongs to another process.
        return Response::failure(404, "unknown worker");
    };
    if is_operator(request) == Some(false) {
        worker::redact(&mut detail);
    }
    let opt_num = |v: Option<u64>| v.map(|n| n.to_string()).unwrap_or_else(|| "null".into());
    let body = format!(
        "{{\"pid\":{},\"name\":\"{}\",\"pool\":\"{}\",\"service\":{},\"service_name\":{},\
         \"state\":\"{}\",\"rss_kb\":{},\"abnormal\":{},\"limited\":{},\"command\":{},\"uptime_secs\":{},\
         \"cpu_secs\":{},\"threads\":{},\"vm_hwm_kb\":{},\"vm_swap_kb\":{},\
         \"voluntary_switches\":{},\"involuntary_switches\":{},\"cwd\":{},\"syscall\":{},\
         \"waiting_on\":{},\"kernel_stack\":{},\"files\":{},\"io\":{},\"slow_path\":{},\
         \"slow_trace\":{},\"log\":{}}}",
        view.pid,
        esc(&pool.name),
        esc(&pool.pool),
        opt_str(pool.service.as_deref()),
        opt_str(service.as_deref()),
        esc(&view.state.to_string()),
        view.rss_kb,
        worker::abnormal(view.state),
        detail.limited,
        opt_str(detail.command.as_deref()),
        opt_num(detail.uptime_secs),
        detail
            .cpu_secs
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "null".into()),
        opt_num(detail.threads),
        opt_num(detail.vm_hwm_kb),
        opt_num(detail.vm_swap_kb),
        opt_num(detail.voluntary_switches),
        opt_num(detail.involuntary_switches),
        opt_str(detail.cwd.as_deref()),
        opt_str(detail.syscall.as_deref()),
        opt_str(detail.waiting_on.as_deref()),
        strings_json(&detail.kernel_stack),
        pairs_json(&detail.files),
        pairs_json(&detail.io),
        opt_str(slow_path.as_deref()),
        strings_json(&slow_trace),
        strings_json(&log),
    );
    Response::new(200, JSON, body)
}

/// Demo data for the worker page.
fn mock_detail(view: &WorkerView) -> worker::Detail {
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    let database = "TCP 172.18.0.2:50000 → 172.18.0.3:3306";
    // An NFS export: the classic reason for a worker waiting in state D.
    let export = "/mnt/nfs/exports/orders.csv";
    worker::Detail {
        limited: false,
        command: Some("php-fpm: pool api".to_string()),
        uptime_secs: Some(3_725),
        cpu_secs: Some(12.4),
        threads: Some(1),
        vm_hwm_kb: Some(view.rss_kb.max(0) as u64 + 2_048),
        vm_swap_kb: Some(0),
        voluntary_switches: Some(18_204),
        involuntary_switches: Some(312),
        cwd: Some("/var/www/api/public".to_string()),
        syscall: Some(
            match view.state {
                'D' => "pread64 (#17)",
                'R' => "running (user space)",
                _ => "accept (#43)",
            }
            .to_string(),
        ),
        waiting_on: Some(match view.state {
            'D' => format!("fd 9 → {export}"),
            'R' => format!("fd 7 → {database}"),
            _ => "fd 0 → TCP listening on 0.0.0.0:9001".to_string(),
        }),
        kernel_stack: Vec::new(),
        files: vec![
            pair("0", "TCP listening on 0.0.0.0:9001"),
            pair("1", "/dev/null"),
            pair("2", "/var/log/php-fpm.log"),
            pair("7", database),
            pair("9", export),
        ],
        io: vec![pair("rchar", "48211034"), pair("wchar", "9120443")],
    }
}

/// Runs a service action. Refused unless `--control` was given, the request
/// comes from the dashboard itself (loopback `Host`, same-site `Origin`) and
/// it carries the token embedded in the page.
fn service_action(server: &Server, request: &Request) -> Response {
    if !server.control {
        return Response::failure(
            403,
            "service control is disabled: start fpm-monitor with --control",
        );
    }
    if !request.host.as_deref().is_some_and(loopback_host) {
        return Response::failure(403, "missing or foreign Host header");
    }
    if let Some(origin) = &request.origin {
        if !origin_host(origin).is_some_and(loopback_host) {
            return Response::failure(403, "cross-origin request refused");
        }
    }
    // The token only proves the request comes from the dashboard page, which
    // any local user can load: the user behind the connection is checked too,
    // and a connection whose owner cannot be found is refused.
    if is_operator(request) == Some(false) {
        return Response::failure(
            403,
            "service actions are reserved to the user running fpm-monitor",
        );
    }
    let token_ok = request
        .token
        .as_deref()
        .is_some_and(|sent| !server.token.is_empty() && sent == server.token);
    if !token_ok {
        return Response::failure(403, "missing or invalid control token: reload the page");
    }
    let Some(action) = query_value(&request.body, "action").and_then(|a| Action::parse(&a)) else {
        return Response::failure(400, "unknown action");
    };
    let id = query_value(&request.body, "id").unwrap_or_default();
    let Some(target) = lock(&server.registry).find(&id) else {
        return Response::failure(404, "unknown service");
    };
    if let Err(reason) = target.can(action) {
        return Response::failure(409, reason);
    }
    let result = if server.mock {
        lock(&server.registry).mock_execute(&target, action)
    } else {
        // Can take up to a minute and a half: no lock is held.
        service::execute(&target, action)
    };
    // Leave a trace of who-did-what on the monitor's own output.
    match &result {
        Ok(_) => eprintln!("fpm-monitor: {} {}: ok", action.as_str(), target.name),
        Err(e) => eprintln!("fpm-monitor: {} {}: {e}", action.as_str(), target.name),
    }
    match result {
        Ok(message) => Response::new(
            200,
            JSON,
            format!("{{\"ok\":true,\"message\":\"{}\"}}", esc(&message)),
        ),
        Err(error) => Response::failure(500, &error),
    }
}

/// Users allowed to act on services: the one running the monitor, root, and
/// the one who started it through `sudo`.
fn operator_uids() -> Vec<u32> {
    let mut uids = vec![0];
    uids.extend(service::own_uid());
    uids.extend(
        std::env::var("SUDO_UID")
            .ok()
            .and_then(|v| v.parse::<u32>().ok()),
    );
    uids
}

/// Whether the client is the operator. `Some(false)` also covers a Linux
/// connection whose owner cannot be found (fail closed); `None` only where the
/// platform gives no way to tell (macOS, BSD), as documented in SECURITY.md.
fn is_operator(request: &Request) -> Option<bool> {
    if cfg!(target_os = "linux") || cfg!(test) {
        Some(
            request
                .peer_uid
                .is_some_and(|uid| operator_uids().contains(&uid)),
        )
    } else {
        None
    }
}

/// `127.0.0.1:8471`, `[::1]:8471`: the notation `worker::decode_addr` uses.
#[cfg(any(target_os = "linux", test))]
fn addr_text(addr: std::net::SocketAddr) -> String {
    let port = addr.port();
    match addr.ip() {
        IpAddr::V4(v4) => format!("{v4}:{port}"),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => format!("{v4}:{port}"),
            None => format!("[{v6}]:{port}"),
        },
    }
}

/// UID owning the client socket of a loopback connection, from the kernel
/// socket tables. `None` when it cannot be told (connection forwarded from
/// another network namespace, ambiguous table).
#[cfg(target_os = "linux")]
fn peer_uid(stream: &TcpStream) -> Option<u32> {
    let client = addr_text(stream.peer_addr().ok()?);
    let server = addr_text(stream.local_addr().ok()?);
    let mut table = String::new();
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = fs::read_to_string(path) {
            table.push_str(&text);
        }
    }
    find_socket_uid(&table, &client, &server)
}

#[cfg(not(target_os = "linux"))]
fn peer_uid(_stream: &TcpStream) -> Option<u32> {
    None
}

/// Owner of the established socket going from `client` to `server` (full
/// addresses and ports). Anything but exactly one match is refused.
#[cfg(any(target_os = "linux", test))]
fn find_socket_uid(table: &str, client: &str, server: &str) -> Option<u32> {
    let mut found = table.lines().filter_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        let established = f.get(3) == Some(&"01");
        let local = worker::decode_addr(f.get(1)?)?;
        let remote = worker::decode_addr(f.get(2)?)?;
        if established && local == client && remote == server {
            f.get(7)?.parse::<u32>().ok()
        } else {
            None
        }
    });
    let uid = found.next()?;
    match found.next() {
        Some(_) => None,
        None => Some(uid),
    }
}

/// Largest request head (request line + headers) and body accepted.
const MAX_HEAD: u64 = 16 * 1024;
const MAX_BODY: usize = 4 * 1024;

/// Reads one request. `Err` carries the response to send for a malformed or
/// oversized one. Reads are bounded: a client cannot make the server buffer
/// an endless line.
fn read_request(stream: &TcpStream) -> Result<Request, Response> {
    let bad = || Response::text(400, "bad request\n");
    let clone = stream.try_clone().map_err(|_| bad())?;
    let mut reader = BufReader::new(clone.take(MAX_HEAD));

    let mut line = String::new();
    if reader.read_line(&mut line).map_err(|_| bad())? == 0 {
        return Err(bad());
    }
    let mut parts = line.split_whitespace();
    let mut request = Request {
        method: parts.next().unwrap_or("").to_string(),
        path: parts.next().unwrap_or("").to_string(),
        ..Default::default()
    };
    if request.method.is_empty() || !request.path.starts_with('/') {
        return Err(bad());
    }

    let mut length = 0usize;
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            // The head did not fit in MAX_HEAD.
            Ok(0) => return Err(Response::text(431, "request header fields too large\n")),
            Ok(_) if header == "\r\n" || header == "\n" => break,
            Ok(_) => {}
            Err(_) => return Err(bad()),
        }
        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "host" => request.host = Some(value),
            "origin" => request.origin = Some(value),
            "x-fpm-monitor-token" => request.token = Some(value),
            "content-length" => length = value.parse().map_err(|_| bad())?,
            _ => {}
        }
    }
    if length > MAX_BODY {
        return Err(Response::text(413, "request body too large\n"));
    }
    if length > 0 {
        let mut body = vec![0u8; length];
        reader.get_mut().set_limit(length as u64);
        reader.read_exact(&mut body).map_err(|_| bad())?;
        request.body = String::from_utf8_lossy(&body).into_owned();
    }
    Ok(request)
}

fn handle_conn(mut stream: TcpStream, server: &Server) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    match read_request(&stream) {
        Ok(mut request) => {
            let path = request.path.split('?').next().unwrap_or("");
            if request.method == "POST" || path == "/api/worker" {
                request.peer_uid = peer_uid(&stream);
            }
            let response = respond(server, &request);
            let _ = write_response(&mut stream, &response, request.method == "HEAD");
        }
        Err(response) => {
            let _ = write_response(&mut stream, &response, false);
            // Lingering close: closing with unread input resets the
            // connection, and the client would never see the answer.
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut sink = [0u8; 8192];
            let mut left = 1usize << 20;
            while left > 0 {
                match stream.read(&mut sink) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => left = left.saturating_sub(n),
                }
            }
        }
    }
}

fn write_response(stream: &mut TcpStream, response: &Response, head: bool) -> std::io::Result<()> {
    let mut out: Vec<u8> = Vec::with_capacity(response.body.len() + 256);
    out.extend_from_slice(
        format!("HTTP/1.1 {} {}\r\n", response.status, response.reason()).as_bytes(),
    );
    if !response.content_type.is_empty() {
        out.extend_from_slice(format!("Content-Type: {}\r\n", response.content_type).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "Content-Length: {}\r\nCache-Control: {}\r\nConnection: close\r\n\
             X-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\n",
            response.body.len(),
            response.cache
        )
        .as_bytes(),
    );
    if response.status == 405 {
        out.extend_from_slice(format!("Allow: {}\r\n", response.allow).as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    if !head {
        out.extend_from_slice(&response.body);
    }
    stream.write_all(&out)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn i18n_json() -> String {
    let locales: Vec<String> = i18n::catalogue()
        .iter()
        .map(|locale| {
            format!(
                "{{\"code\":\"{}\",\"name\":\"{}\",\"labels\":{}}}",
                esc(locale.code),
                esc(locale.name),
                labels_json(locale.labels)
            )
        })
        .collect();
    format!("[{}]", locales.join(","))
}

/// Only the labels used by the web dashboard, with keys matching the page.
fn labels_json(l: &i18n::Labels) -> String {
    let pairs = [
        ("tab_monitoring", l.tab_monitoring),
        ("tab_graphs", l.tab_graphs),
        ("tab_logs", l.tab_logs),
        ("tab_configs", l.tab_configs),
        ("pools", l.pools),
        ("pool", l.pool),
        ("workers", l.workers),
        ("running", l.running),
        ("idle", l.idle),
        ("backlog", l.backlog),
        ("mem", l.mem),
        ("master", l.master),
        ("type", l.type_label),
        ("listen_unix", l.listen_unix),
        ("listen_tcp", l.listen_tcp),
        ("severity_other", l.severity_other),
        ("severity", l.severity),
        ("severity_notice", l.severity_notice),
        ("severity_warning", l.severity_warning),
        ("severity_error", l.severity_error),
        ("log_type", l.log_type),
        ("pool_choice", l.pool_choice),
        ("max_child", l.max_child),
        ("max_req", l.max_req),
        ("min_spare", l.min_spare),
        ("max_spare", l.max_spare),
        ("max_backlog", l.max_backlog),
        ("no_pool", l.no_pool),
        ("last_measurements", l.last_measurements),
        ("g_running", l.g_running),
        ("g_workers", l.g_workers),
        ("g_idle", l.g_idle),
        ("g_backlog", l.g_backlog),
        ("log_php", l.log_php),
        ("slow_queries", l.slow_queries),
        ("access", l.access),
        ("no_entries", l.no_entries),
        ("pool_configs", l.pool_configs),
        ("no_config", l.no_config),
        ("no_directives", l.no_directives),
        ("global_directives", l.global_directives),
        ("master_pid", l.master_pid),
        ("skip_content", l.skip_content),
        ("menu", l.menu),
        ("language", l.language),
        ("web_dashboard", l.web_dashboard),
        ("theme_dark", l.theme_dark),
        ("theme_light", l.theme_light),
        ("connecting", l.connecting),
        ("disconnected", l.disconnected),
        ("mock_data", l.mock_data),
        ("live", l.live),
        ("updated", l.updated),
        ("configured_detected", l.configured_detected),
        ("total_processes", l.total_processes),
        ("state_r", l.state_r),
        ("state_s", l.state_s),
        ("pending_connections", l.pending_connections),
        ("sum_rss", l.sum_rss),
        ("footer_tagline", l.footer_tagline),
        ("requests", l.requests),
        ("total_requests", l.total_requests),
        ("copy", l.copy),
        ("copied", l.copied),
        ("min", l.min),
        ("max", l.max),
        ("avg", l.avg),
        ("axis_x", l.axis_x),
        ("axis_y", l.axis_y),
        ("collection_error", l.collection_error),
        ("cannot_reach", l.cannot_reach),
        ("refresh", l.refresh),
        ("legend", l.legend),
        ("service", l.service),
        ("svc_start", l.svc_start),
        ("svc_stop", l.svc_stop),
        ("svc_restart", l.svc_restart),
        ("svc_reload", l.svc_reload),
        ("svc_stopped", l.svc_stopped),
        ("svc_command", l.svc_command),
        ("svc_none", l.svc_none),
        ("svc_confirm", l.svc_confirm),
        ("svc_failed", l.svc_failed),
        ("svc_done", l.svc_done),
        ("svc_control_off", l.svc_control_off),
        ("st_r", l.st_r),
        ("st_s", l.st_s),
        ("st_d", l.st_d),
        ("st_z", l.st_z),
        ("st_t", l.st_t),
        ("worker", l.worker),
        ("back", l.back),
        ("w_state", l.w_state),
        ("w_uptime", l.w_uptime),
        ("w_activity", l.w_activity),
        ("w_open_files", l.w_open_files),
        ("w_slow_trace", l.w_slow_trace),
        ("w_gone", l.w_gone),
        ("w_limited", l.w_limited),
        ("search", l.search),
        ("http_status", l.http_status),
        ("lines_shown", l.lines_shown),
        ("fullscreen", l.fullscreen),
        ("exit_fullscreen", l.exit_fullscreen),
        ("open_popup", l.open_popup),
        ("move_graph", l.move_graph),
    ];
    let items: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("\"{}\":\"{}\"", key, esc(value)))
        .collect();
    format!("{{{}}}", items.join(","))
}

fn opt_str(value: Option<&str>) -> String {
    match value {
        Some(v) => format!("\"{}\"", esc(v)),
        None => "null".to_string(),
    }
}

fn opt_u32(value: Option<u32>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    }
}

fn strings_json(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|v| format!("\"{}\"", esc(v))).collect();
    format!("[{}]", items.join(","))
}

fn pairs_json(pairs: &[(String, String)]) -> String {
    let items: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("[\"{}\",\"{}\"]", esc(k), esc(v)))
        .collect();
    format!("[{}]", items.join(","))
}

fn service_json(s: &Service) -> String {
    let actions: Vec<String> = Action::ALL
        .iter()
        .map(|action| {
            // `null` when the action is available, the reason otherwise.
            let reason = s.can(*action).err();
            format!("\"{}\":{}", action.as_str(), opt_str(reason))
        })
        .collect();
    format!(
        "{{\"id\":\"{}\",\"name\":\"{}\",\"kind\":\"{}\",\"unit\":{},\"pid\":{},\
         \"nspid\":{},\"version\":{},\"config\":{},\"exe\":{},\"parent\":{},\
         \"container\":{},\"running\":{},\"actions\":{{{}}}}}",
        esc(&s.id),
        esc(&s.name),
        s.kind.as_str(),
        opt_str(s.unit.as_deref()),
        s.pid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "null".into()),
        s.nspid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "null".into()),
        opt_str(s.version.as_deref()),
        opt_str(s.config.as_deref()),
        opt_str(s.exe.as_deref()),
        opt_str(s.parent.as_deref()),
        s.container(),
        s.running,
        actions.join(",")
    )
}

fn pool_json(p: &PoolView) -> String {
    let workers: Vec<String> = p
        .worker_list
        .iter()
        .map(|w| {
            format!(
                "{{\"pid\":{},\"state\":\"{}\",\"rss_kb\":{},\"abnormal\":{}}}",
                w.pid,
                esc(&w.state.to_string()),
                w.rss_kb,
                worker::abnormal(w.state)
            )
        })
        .collect();
    format!(
        "{{\"name\":\"{}\",\"pool\":\"{}\",\"service\":{},\"version\":{},\"pm\":{},\"listen\":{},\
         \"workers\":{},\"running\":{},\"idle\":{},\"abnormal\":{},\
         \"backlog\":{},\"backlog_max\":{},\"max_children\":{},\"max_requests\":{},\
         \"min_spare\":{},\"max_spare\":{},\"memory_kb\":{},\"memory_limit_kb\":{},\"requests\":{},\"worker_list\":[{}]}}",
        esc(&p.name),
        esc(&p.pool),
        opt_str(p.service.as_deref()),
        opt_str(p.version.as_deref()),
        opt_str(p.pm.as_deref()),
        opt_str(p.listen.as_deref()),
        p.workers,
        p.running,
        p.idle,
        p.abnormal,
        opt_u32(p.backlog),
        opt_u32(p.backlog_max),
        opt_u32(p.max_children),
        opt_u32(p.max_requests),
        opt_u32(p.min_spare),
        opt_u32(p.max_spare),
        p.memory_kb,
        p.memory_limit
            .map(|bytes| (bytes / 1024).to_string())
            .unwrap_or_else(|| "null".to_string()),
        p.requests,
        workers.join(",")
    )
}

fn log_json(l: &LogView) -> String {
    format!(
        "{{\"name\":\"{}\",\"pool\":\"{}\",\"service\":{},\
         \"php_path\":{},\"slow_path\":{},\"access_path\":{},\
         \"php\":{},\"slow\":{},\"access\":{}}}",
        esc(&l.name),
        esc(&l.pool),
        opt_str(l.service.as_deref()),
        opt_str(l.php_path.as_deref()),
        opt_str(l.slow_path.as_deref()),
        opt_str(l.access_path.as_deref()),
        strings_json(&l.php),
        strings_json(&l.slow),
        strings_json(&l.access)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    fn mock_state() -> State {
        State::new(collect(&data::mock_config(), true), 1, true)
    }

    fn mock_server(control: bool) -> Server {
        let mut sampler = Sampler {
            cfg: data::mock_config(),
            allowed: None,
            uid: None,
            mock: true,
            access: AccessTracker::default(),
        };
        Server::new(&mut sampler, 1, control)
    }

    /// GET on a read-only mock server.
    fn route(_state: &State, path: &str) -> Response {
        respond(&mock_server(false), &Request::get(path))
    }

    fn post(server: &Server, body: &str, token: Option<&str>) -> Response {
        respond(
            server,
            &Request {
                method: "POST".to_string(),
                path: "/api/service".to_string(),
                host: Some("127.0.0.1:8471".to_string()),
                origin: Some("http://127.0.0.1:8471".to_string()),
                token: token.map(str::to_string),
                body: body.to_string(),
                peer_uid: service::own_uid().or(Some(0)),
            },
        )
    }

    fn body(response: &Response) -> String {
        String::from_utf8_lossy(&response.body).into_owned()
    }

    fn http_get(request: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let shared = Arc::new(mock_server(false));
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_conn(stream, &shared);
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        server.join().unwrap();
        out
    }

    #[test]
    fn parse_port_accepts_valid_values() {
        assert_eq!(parse_port("1"), Some(1));
        assert_eq!(parse_port("8471"), Some(8471));
        assert_eq!(parse_port("65535"), Some(65535));
    }

    #[test]
    fn parse_port_rejects_invalid_values() {
        for value in ["", "0", "65536", "-1", "abc", "84 71", "12.5"] {
            assert_eq!(parse_port(value), None, "{value}");
        }
    }

    #[test]
    fn json_escapes_control_characters() {
        assert_eq!(esc("a\"b\\c\n\t"), "a\\\"b\\\\c\\n\\t");
        assert_eq!(esc("é"), "é");
        assert!(esc("\u{1}").starts_with("\\u0001"));
    }

    #[test]
    fn route_serves_the_page_and_the_api() {
        let state = mock_state();
        let page = route(&state, "/");
        assert_eq!(page.status, 200);
        assert_eq!(page.content_type, "text/html; charset=utf-8");
        let html = String::from_utf8_lossy(&page.body);
        assert!(html.contains("fpm-monitor"));
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        assert!(html.contains(&version), "footer version missing from page");
        assert!(!html.contains("__APP_VERSION__"));
        assert!(html.contains(".graph .legend i.solid"));
        assert!(html.contains("curveLine.style.color = cssVar(metric.color)"));

        let api = route(&state, "/api/state");
        assert_eq!(api.status, 200);
        assert_eq!(api.content_type, "application/json; charset=utf-8");
        let json = String::from_utf8_lossy(&api.body);
        assert!(json.starts_with('{'));
        assert!(json.contains("\"pools\""));
        assert!(json.contains("\"listen\":\"9000\""));
    }

    #[test]
    fn route_uses_the_first_path_segment_only() {
        let state = mock_state();
        assert_eq!(route(&state, "/?tab=graphs").status, 200);
        assert_eq!(route(&state, "/api/state?x=1").status, 200);
        assert_eq!(route(&state, "/index.html").status, 200);
    }

    #[test]
    fn route_serves_favicon_and_404() {
        let state = mock_state();
        let icon = route(&state, "/favicon.ico");
        assert_eq!(icon.status, 200);
        assert_eq!(icon.content_type, "image/x-icon");
        assert_eq!(&icon.body[..4], b"\x00\x00\x01\x00");
        assert!(!icon.body.is_empty());
        assert_eq!(route(&state, "/nope").status, 404);
    }

    #[test]
    fn snapshot_json_exposes_pools_logs_and_config() {
        let state = mock_state();
        let json = state.to_json();
        assert!(json.contains("\"mock\":true"));
        assert!(json.contains("\"name\":\"www\""));
        assert!(json.contains("\"worker_list\""));
        assert!(json.contains("\"max_children\":8"));
        assert!(json.contains("\"php_log\"") || json.contains("\"php_path\""));
        assert!(json.contains("\"globals\""));
        assert!(json.contains("\"history\""));
        assert!(json.contains("\"error\":null"));
        assert!(json.contains("\"php_memory_kb\":131072"));
        assert!(json.contains("\"version\":\"8.2\""));
        assert!(json.contains("\"installations\""));
        assert!(json.contains("\"master_info\""));
        assert!(json.contains("\"machine_total_kb\":"));
        assert!(json.contains("\"machine_available_kb\":"));
    }

    #[test]
    fn php_memory_uses_global_limit_then_pool_limits() {
        let cfg = data::mock_config();
        assert_eq!(php_memory_kb(&cfg), 128 * 1024);
        let mut cfg = cfg;
        cfg.global_memory_limit = None;
        cfg.pools.get_mut("www").unwrap().memory_limit = Some(64 * 1024 * 1024);
        assert_eq!(php_memory_kb(&cfg), 64 * 1024);
    }

    #[test]
    fn history_is_capped() {
        let cfg = data::mock_config();
        let mut state = State::new(collect(&cfg, true), 1, true);
        for _ in 0..HISTORY_LEN * 2 {
            state.apply(collect(&cfg, true));
        }
        assert_eq!(state.history.len(), HISTORY_LEN);
        assert!(!state.history.is_empty());
    }

    #[test]
    fn error_does_not_append_history() {
        let cfg = data::mock_config();
        let mut state = State::new(collect(&cfg, true), 1, true);
        let before = state.history.len();
        state.apply(Collected {
            error: Some("boom".to_string()),
            requests: HashMap::new(),
            masters: Vec::new(),
            master_info: Vec::new(),
            services: Vec::new(),
            pools: Vec::new(),
            logs: Vec::new(),
            config: config_view(&cfg),
            machine: None,
            php_memory_kb: 0,
        });
        assert_eq!(state.error.as_deref(), Some("boom"));
        assert_eq!(state.history.len(), before);
        assert!(state.to_json().contains("\"error\":\"boom\""));
    }

    #[test]
    fn config_view_lists_globals_and_sorted_pools() {
        let cfg = data::mock_config();
        let view = config_view(&cfg);
        assert!(!view.globals.is_empty());
        let names: Vec<&str> = view.pools.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["api", "app", "www"]);
        assert!(!view.pools[0].directives.is_empty());
        assert_eq!(view.installations.len(), 2);
        assert_eq!(view.installations[0].version.as_deref(), Some("8.2"));
        assert_eq!(view.installations[1].version.as_deref(), Some("8.3"));
    }

    #[test]
    fn http_get_returns_the_index() {
        let response = http_get("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.contains("Content-Type: text/html; charset=utf-8"));
        assert!(response.contains("fpm-monitor"));
        assert!(response.contains("class=\"brand-logo\""));
        assert!(response.contains("src=\"/elephant.png\""));
        assert!(response.contains("class=\"brand-link\" href=\"/\""));
        assert!(response.contains("<h1>fpm<span>-</span>monitor</h1>"));
        assert!(response.contains("id=\"theme\""));
        assert!(response.contains("data-theme"));
        assert!(response.contains("details.workers"));
        assert!(response.contains("openPools"));
        assert!(response.contains("id=\"phpMenuToggle\""));
        assert!(response.contains("aria-controls=\"phpMenuList\">PHP info</button>"));
        assert!(!response.contains("id=\"headerFlame\""));
        assert!(response.contains("data-panel=\"infophp\""));
        assert!(response.contains("data.machine_available_kb"));
        assert!(response.contains("data.php_memory_kb"));
        assert!(response.contains("function flameColor"));
        // Services, their action buttons, the three-level log selection, the
        // worker links with their legend and the worker page.
        assert!(response.contains("function updateServiceRow"));
        assert!(response.contains("svc-btn"));
        let service = response.find("id=\"logServiceSelect\"").unwrap();
        let pool = response.find("id=\"logPoolSelect\"").unwrap();
        assert!(
            service < pool,
            "the service list comes before the pool list"
        );
        assert!(response.contains("item.href = \"#worker/\" + worker.pid"));
        assert!(response.contains("function stateLegend"));
        assert!(response.contains("data-panel=\"worker\""));
        assert!(response.contains("X-FPM-Monitor-Token"));
        assert!(!response.contains("__CONTROL_TOKEN__"));
        // Search for every kind of log, HTTP status filter for access logs.
        assert!(response.contains("search.type = \"search\""));
        assert!(response.contains("multiSelect(\"status\", t(\"http_status\")"));
        assert!(response.contains("function accessStatus"));
        assert!(!response.contains("id=\"tab-info\""));
        assert!(
            !response.contains("<kbd"),
            "the shortcut badges were removed"
        );
        assert!(
            response.contains(
                "header.menu-open nav {\n      display: flex;\n      flex-direction: column;"
            ),
            "the compact menu must show one item per line"
        );
        // Graphs: one summary card per chart, a responsive grid, full screen.
        assert!(response.contains("function renderGraphSummary"));
        assert!(response.contains(".graphs { grid-template-columns: repeat(2, minmax(0, 1fr)); }"));
        assert!(response.contains(".graphs { grid-template-columns: repeat(4, minmax(0, 1fr)); }"));
        assert!(response.contains("function toggleGraphFullscreen"));
        // Each chart can be opened alone in a window and moved by drag and
        // drop; the order is kept in localStorage.
        assert!(response.contains("function openGraphPopup"));
        assert!(response.contains("#graph/"));
        assert!(response.contains("const GRAPH_ORDER_KEY = \"fpm-monitor.graphOrder\""));
    }

    #[test]
    fn http_serves_the_i18n_catalogue() {
        let response = http_get("GET /api/i18n HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.contains("Content-Type: application/json; charset=utf-8"));
        assert!(response.contains("\"code\":\"fr\""));
        assert!(response.contains("\"name\":\"Français\""));
        assert!(response.contains("\"tab_monitoring\":\"Monitoring\""));
        assert!(response.contains("\"skip_content\":\"Aller au contenu\""));
        assert!(response.contains("\"listen_unix\":\"Socket Unix\""));
        assert_eq!(i18n::catalogue().len(), 22);
        let mut codes: Vec<&str> = i18n::catalogue().iter().map(|l| l.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 22);
        for locale in i18n::catalogue() {
            assert!(
                !locale.name.is_empty(),
                "{} has no native name",
                locale.code
            );
            let json = labels_json(locale.labels);
            assert!(
                !json.contains("\"\""),
                "{} has an empty web label",
                locale.code
            );
        }
    }

    #[test]
    fn route_serves_the_elephant_mascot() {
        let state = mock_state();
        let response = route(&state, "/elephant.png");
        assert_eq!(response.status, 200);
        assert_eq!(response.content_type, "image/png");
        assert_eq!(&response.body[..4], b"\x89PNG");
        assert_eq!(response.cache, "public, max-age=31536000, immutable");
    }

    #[test]
    fn route_serves_the_pool_phpinfo_html() {
        let state = mock_state();
        let response = route(&state, "/api/phpinfo?pool=www");
        assert_eq!(response.status, 200);
        assert_eq!(response.content_type, "text/html; charset=utf-8");
        let body = String::from_utf8(response.body).unwrap();
        assert!(body.starts_with("<!DOCTYPE html>"));
        assert!(body.contains("phpinfo()"));
        assert!(body.contains("pool www"), "phpinfo must come from the pool");
        assert!(!body.contains("X-Powered-By"));
        assert_eq!(route(&state, "/api/phpinfo?pool=www&refresh=1").status, 200);
        assert_eq!(route(&state, "/api/phpinfo").status, 400);
        assert_eq!(route(&state, "/api/phpinfo?pool=nope").status, 404);
    }

    #[test]
    fn query_values_are_percent_decoded() {
        assert_eq!(
            query_value("pool=www%20api&x=1", "pool").as_deref(),
            Some("www api")
        );
        assert_eq!(
            query_value("pool=www+api", "pool").as_deref(),
            Some("www api")
        );
        assert_eq!(query_value("x=1", "pool"), None);
        // Malformed escapes are kept as-is, even next to multi-byte text.
        assert_eq!(percent_decode("%a\u{e9}"), "%a\u{e9}");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("caf%C3%A9"), "caf\u{e9}");
    }

    #[test]
    fn only_loopback_hosts_are_served() {
        for host in [
            "127.0.0.1",
            "127.0.0.1:8471",
            "localhost:8471",
            "LOCALHOST",
            "localhost.:80",
            "[::1]:8471",
            "127.8.9.10:1",
        ] {
            assert!(loopback_host(host), "{host}");
        }
        for host in [
            "evil.example:8471",
            "192.168.1.10:8471",
            "127.0.0.1.evil.example",
            "localhost.evil.example",
            "[::2]:8471",
            "[::1",
            "",
        ] {
            assert!(!loopback_host(host), "{host}");
        }
        assert_eq!(origin_host("http://localhost:8471"), Some("localhost:8471"));
        assert_eq!(origin_host("https://evil.example/x"), Some("evil.example"));
        assert_eq!(origin_host("null"), None);

        // DNS rebinding: a foreign name pointing at 127.0.0.1 gets nothing.
        let server = mock_server(true);
        let mut rebound = Request::get("/");
        rebound.host = Some("evil.example:8471".to_string());
        let response = respond(&server, &rebound);
        assert_eq!(response.status, 403);
        assert!(!body(&response).contains(&server.token));
        // A client that sends no Host at all is not a browser.
        let mut bare = Request::get("/api/state");
        bare.host = None;
        assert_eq!(respond(&server, &bare).status, 200);
    }

    #[test]
    fn state_groups_pools_under_services() {
        let json = mock_state().to_json();
        assert!(json.contains("\"control\":false"));
        assert!(json.contains("\"services\":[{\"id\":\"cmd:/etc/php/8.3/fpm/php-fpm.conf\""));
        assert!(json.contains("\"kind\":\"systemd\""));
        assert!(json.contains("\"kind\":\"command\""));
        assert!(json.contains("\"parent\":\"tini\""));
        assert!(json.contains("\"service\":\"systemd:php8.2-fpm.service\""));
        assert!(json.contains(
            "\"actions\":{\"start\":\"already running\",\"stop\":null,\"restart\":null,\"reload\":null}"
        ));
        // The demo has one worker in state D, flagged for the red display.
        assert!(json.contains("\"pid\":19700,\"state\":\"D\",\"rss_kb\":22000,\"abnormal\":true"));
        assert!(json.contains("\"idle\":1,\"abnormal\":1,"));
        assert!(!json.contains("stuck"));
        // Logs carry the real pool name and the service for the drop-downs.
        assert!(json.contains("\"name\":\"api\",\"pool\":\"api\",\"service\":\"cmd:"));
    }

    #[test]
    fn service_actions_are_off_by_default() {
        let server = mock_server(false);
        let page = body(&respond(&server, &Request::get("/")));
        assert!(page.contains("const CONTROL_TOKEN = \"\";"));
        assert!(!page.contains(&server.token));
        let response = post(
            &server,
            "id=systemd%3Aphp8.2-fpm.service&action=stop",
            Some(&server.token),
        );
        assert_eq!(response.status, 403);
        assert!(body(&response).contains("--control"));
        assert!(
            lock(&server.registry)
                .find("systemd:php8.2-fpm.service")
                .unwrap()
                .running
        );
    }

    #[test]
    fn service_actions_need_the_page_token_and_a_local_origin() {
        let server = mock_server(true);
        let stop = "id=systemd%3Aphp8.2-fpm.service&action=stop";
        let token = server.token.clone();
        assert_eq!(token.len(), 32);
        assert!(body(&respond(&server, &Request::get("/"))).contains(&token));

        assert_eq!(post(&server, stop, None).status, 403);
        assert_eq!(post(&server, stop, Some("wrong")).status, 403);
        assert_eq!(post(&server, stop, Some("")).status, 403);

        let mut foreign = Request {
            method: "POST".to_string(),
            path: "/api/service".to_string(),
            host: Some("127.0.0.1:8471".to_string()),
            origin: Some("https://evil.example".to_string()),
            token: Some(token.clone()),
            body: stop.to_string(),
            peer_uid: service::own_uid().or(Some(0)),
        };
        assert_eq!(respond(&server, &foreign).status, 403);
        foreign.origin = None;
        foreign.host = None;
        assert_eq!(respond(&server, &foreign).status, 403);

        // Another local user, even with the token read from the page.
        let mut other_user = Request {
            method: "POST".to_string(),
            path: "/api/service".to_string(),
            host: Some("127.0.0.1:8471".to_string()),
            token: Some(token.clone()),
            body: stop.to_string(),
            peer_uid: Some(4_000_000),
            ..Default::default()
        };
        let refused = respond(&server, &other_user);
        assert_eq!(refused.status, 403);
        assert!(body(&refused).contains("reserved to the user"));
        // Owner not found: refused too (fail closed).
        other_user.peer_uid = None;
        assert_eq!(respond(&server, &other_user).status, 403);
        assert!(operator_uids().contains(&0));

        // Nothing above went through.
        assert!(
            lock(&server.registry)
                .find("systemd:php8.2-fpm.service")
                .unwrap()
                .running
        );

        let get = respond(&server, &Request::get("/api/service"));
        assert_eq!(get.status, 405);
        assert_eq!(get.allow, "POST");
    }

    #[test]
    fn service_actions_run_and_show_in_the_next_sample() {
        let server = mock_server(true);
        let token = server.token.clone();
        let id = "id=systemd%3Aphp8.2-fpm.service";

        assert_eq!(
            post(&server, &format!("{id}&action=explode"), Some(&token)).status,
            400
        );
        assert_eq!(
            post(&server, "id=nope&action=stop", Some(&token)).status,
            404
        );
        // Already running: refused before anything is attempted.
        let start = post(&server, &format!("{id}&action=start"), Some(&token));
        assert_eq!(start.status, 409);
        assert!(body(&start).contains("already running"));

        let stop = post(&server, &format!("{id}&action=stop"), Some(&token));
        assert_eq!(stop.status, 200, "{}", body(&stop));
        assert!(body(&stop).contains("\"ok\":true"));

        let mut sampler = Sampler {
            cfg: data::mock_config(),
            allowed: None,
            uid: None,
            mock: true,
            access: AccessTracker::default(),
        };
        server.sample(&mut sampler);
        let json = lock(&server.state).to_json();
        assert!(json.contains("\"control\":true"));
        assert!(json.contains("\"name\":\"php8.2-fpm.service\",\"kind\":\"systemd\",\"unit\":\"php8.2-fpm.service\",\"pid\":null"));
        assert!(json.contains("\"running\":false"));
        // Its pools stay listed, without workers.
        assert!(json.contains("\"name\":\"www\",\"pool\":\"www\",\"service\":\"systemd:php8.2-fpm.service\",\"version\":\"8.2\",\"pm\":\"static\",\"listen\":\"9000\",\"workers\":0"));
        assert!(json.contains("\"masters\":[4243]"));

        assert_eq!(
            post(&server, &format!("{id}&action=reload"), Some(&token)).status,
            409
        );
        assert_eq!(
            post(&server, &format!("{id}&action=start"), Some(&token)).status,
            200
        );
        assert!(
            lock(&server.registry)
                .find("systemd:php8.2-fpm.service")
                .unwrap()
                .running
        );
    }

    #[test]
    fn connection_owner_needs_the_exact_established_socket() {
        let head = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
        let listen = "   0: 0100007F:2117 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 11 1\n";
        let client = "   1: 0100007F:C350 0100007F:2117 01 00000000:00000000 00:00000000 00000000    33 0 12 1\n";
        let server = "   2: 0100007F:2117 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000 0 13 1\n";
        let table = format!("{head}{listen}{client}{server}");
        assert_eq!(
            find_socket_uid(&table, "127.0.0.1:50000", "127.0.0.1:8471"),
            Some(33)
        );
        // Same ports, another address: not the connection being served.
        assert_eq!(
            find_socket_uid(&table, "127.0.0.2:50000", "127.0.0.1:8471"),
            None
        );
        // A socket that is not established does not count.
        let closing = client.replace(" 01 ", " 08 ");
        assert_eq!(
            find_socket_uid(
                &format!("{head}{closing}"),
                "127.0.0.1:50000",
                "127.0.0.1:8471"
            ),
            None
        );
        // Ambiguous: two matching entries, nobody is trusted.
        let twice = format!("{head}{client}{}", client.replace(" 33 ", " 0 "));
        assert_eq!(
            find_socket_uid(&twice, "127.0.0.1:50000", "127.0.0.1:8471"),
            None
        );
        assert_eq!(
            addr_text("127.0.0.1:8471".parse().unwrap()),
            "127.0.0.1:8471"
        );
        assert_eq!(addr_text("[::1]:8471".parse().unwrap()), "[::1]:8471");
        assert_eq!(
            addr_text("[::ffff:127.0.0.1]:8471".parse().unwrap()),
            "127.0.0.1:8471"
        );
    }

    #[test]
    fn worker_details_are_for_the_operator_only() {
        let server = mock_server(false);
        let mut stranger = Request::get("/api/worker?pid=19700");
        stranger.peer_uid = Some(4_000_000);
        let json = body(&respond(&server, &stranger));
        assert!(json.contains("\"limited\":true"));
        assert!(json.contains("\"files\":[]"));
        assert!(!json.contains("3306"));
        assert!(json.contains("\"cwd\":null"));
        stranger.peer_uid = None;
        assert!(body(&respond(&server, &stranger)).contains("\"files\":[]"));
    }

    #[test]
    fn worker_page_data() {
        let server = mock_server(false);
        let stuck = respond(&server, &Request::get("/api/worker?pid=19700"));
        assert_eq!(stuck.status, 200);
        assert_eq!(stuck.content_type, JSON);
        let json = body(&stuck);
        assert!(json.contains("\"pid\":19700"));
        assert!(json.contains("\"pool\":\"api\""));
        assert!(json.contains("\"service_name\":\"php-fpm8.3\""));
        assert!(json.contains("\"state\":\"D\""));
        assert!(json.contains("\"abnormal\":true"));
        assert!(json.contains("\"syscall\":\"pread64 (#17)\""));
        assert!(json.contains("/mnt/nfs/exports/orders.csv"));
        assert!(json.contains("172.18.0.3:3306"));
        assert!(json.contains("\"files\":[[\"0\","));

        // Only workers of a visible pool can be inspected.
        assert_eq!(
            respond(&server, &Request::get("/api/worker?pid=1")).status,
            404
        );
        assert_eq!(
            respond(&server, &Request::get("/api/worker?pid=abc")).status,
            400
        );
        assert_eq!(respond(&server, &Request::get("/api/worker")).status, 400);
    }

    #[test]
    fn oversized_and_malformed_requests_are_rejected() {
        let long = format!(
            "GET /{} HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "a".repeat(40_000)
        );
        assert!(http_get(&long).starts_with("HTTP/1.1 431 "));
        let big_body =
            "POST /api/service HTTP/1.1\r\nHost: localhost\r\nContent-Length: 999999\r\n\r\n";
        assert!(http_get(big_body).starts_with("HTTP/1.1 413 "));
        assert!(http_get("GET nope HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 400 "));
        let rebound = http_get("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n");
        assert!(rebound.starts_with("HTTP/1.1 403 Forbidden\r\n"));
        let ok = http_get("GET / HTTP/1.1\r\nHost: localhost:8471\r\n\r\n");
        assert!(ok.contains("X-Frame-Options: SAMEORIGIN"));
        assert!(ok.contains("X-Content-Type-Options: nosniff"));
    }

    #[test]
    fn route_serves_the_php_net_fonts() {
        let state = mock_state();
        for (path, minimum) in [
            ("/fonts/FiraSans-Book.woff2", 100_000),
            ("/fonts/FiraSans-BookItalic.woff2", 100_000),
            ("/fonts/FiraSans-Medium.woff2", 100_000),
            ("/fonts/FiraSans-MediumItalic.woff2", 100_000),
            ("/fonts/FiraMono-Regular.woff2", 50_000),
            ("/fonts/FiraMono-Bold.woff2", 50_000),
        ] {
            let response = route(&state, path);
            assert_eq!(response.status, 200, "{path}");
            assert_eq!(response.content_type, "font/woff2", "{path}");
            assert!(response.body.len() > minimum, "{path}");
            assert_eq!(&response.body[..4], b"wOF2", "{path}");
            assert_eq!(response.cache, "public, max-age=31536000, immutable");
        }
        assert_eq!(route(&state, "/fonts/unknown.woff2").status, 404);
    }

    #[test]
    fn http_head_has_headers_but_no_body() {
        let response = http_get("HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.contains("Content-Length:"));
        assert!(body.is_empty());
    }

    #[test]
    fn http_rejects_unsupported_methods() {
        let response = http_get("POST /api/state HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(response.contains("Allow: GET, HEAD"));
        let response = http_get("DELETE /api/service HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.contains("Allow: POST"));
    }

    #[test]
    fn http_returns_404_for_unknown_paths() {
        let response = http_get("GET /missing HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 404 Not Found\r\n"));
    }
}
