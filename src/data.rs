use crate::config::{Config, PoolConfig};
use crate::proc::{PoolScan, ScanResult, Worker};
use crate::service::Service;
use crate::worker::abnormal;
use std::path::{Path, PathBuf};

pub struct Row {
    /// Unique row key. It carries an `@version` suffix when several PHP
    /// versions (or several services) define a pool with the same name.
    pub name: String,
    /// Real pool name, as written in the `[pool]` section and in the logs.
    pub pool: String,
    /// Identifier of the service running this pool, when known.
    pub service: Option<String>,
    /// PHP-FPM version of the master running this pool.
    pub version: Option<String>,
    pub cfg: Option<PoolConfig>,
    pub workers: usize,
    pub running: usize,
    pub idle: usize,
    /// Workers in an abnormal state (D, Z or T), shown in red.
    pub abnormal: usize,
    pub backlog: Option<u32>,
    pub backlog_max: Option<u32>,
    pub scan: Option<PoolScan>,
}

impl Row {
    /// Empties the row: used by the demo mode when its service is stopped.
    pub fn stop(&mut self) {
        self.workers = 0;
        self.running = 0;
        self.idle = 0;
        self.abnormal = 0;
        if let Some(scan) = &mut self.scan {
            scan.workers.clear();
        }
    }
}

fn real_name<'a>(key: &'a str, pool: &'a PoolConfig) -> &'a str {
    if pool.name.is_empty() {
        key
    } else {
        &pool.name
    }
}

/// How well a service matches the file a pool is configured in: the number of
/// path components of the master configuration directory when the pool file
/// lives below it, 0 otherwise.
fn install_score(service: &Service, pool: &PoolConfig) -> usize {
    let (Some(config), Some(file)) = (service.config.as_deref(), pool.config_file.as_deref())
    else {
        return 0;
    };
    let Some(dir) = Path::new(config).parent() else {
        return 0;
    };
    let depth = dir.components().count();
    if depth >= 2 && file.starts_with(dir) {
        depth
    } else {
        0
    }
}

/// Service a configured pool belongs to when none of its workers runs: the
/// one whose configuration directory holds the pool file, else the one with
/// the same PHP version, else the only service there is.
fn service_for_config<'a>(pool: &PoolConfig, services: &'a [Service]) -> Option<&'a Service> {
    let by_path = services
        .iter()
        .map(|s| (install_score(s, pool), s))
        .filter(|(score, _)| *score > 0)
        .max_by_key(|(score, _)| *score)
        .map(|(_, s)| s);
    by_path
        .or_else(|| {
            pool.version
                .as_ref()
                .and_then(|v| services.iter().find(|s| s.version.as_ref() == Some(v)))
        })
        .or_else(|| match services {
            [only] if pool.version.is_none() || only.version.is_none() => Some(only),
            _ => None,
        })
}

fn counts(scan: Option<&PoolScan>) -> (usize, usize, usize, usize) {
    let Some(scan) = scan else {
        return (0, 0, 0, 0);
    };
    let workers = &scan.workers;
    (
        workers.len(),
        workers.iter().filter(|w| w.state == 'R').count(),
        workers.iter().filter(|w| w.state == 'S').count(),
        workers.iter().filter(|w| abnormal(w.state)).count(),
    )
}

/// Builds the rows (pools) from the /proc scan + configuration, each attached
/// to the service that runs it, in service order.
/// No network calls: workers/states read from /proc, backlog read from the
/// socket tables (/proc/net/tcp{,6}) for TCP listens, and for
/// Unix sockets, only the maximum supplied by listen.backlog is kept.
pub fn build_rows(scan: ScanResult, cfg: &Config, services: &[Service]) -> Vec<Row> {
    let service_of = |scan: &PoolScan| {
        scan.master
            .and_then(|pid| services.iter().find(|s| s.pid == Some(pid)))
    };
    let mut used = vec![false; scan.pools.len()];
    let mut rows: Vec<Row> = Vec::new();

    let mut keys: Vec<&String> = cfg.pools.keys().collect();
    keys.sort();
    for key in keys {
        let pool_cfg = &cfg.pools[key];
        let real = real_name(key, pool_cfg);
        let candidates = |used: &[bool]| -> Vec<usize> {
            (0..scan.pools.len())
                .filter(|&i| !used[i] && scan.pools[i].name == real)
                .collect()
        };
        let free = candidates(&used);
        // Prefer the workers of the service this file belongs to, then the
        // run with the same PHP version, then an unversioned one.
        let picked = free
            .iter()
            .copied()
            .map(|i| {
                let score = service_of(&scan.pools[i])
                    .map(|s| install_score(s, pool_cfg))
                    .unwrap_or(0);
                (score, i)
            })
            .filter(|(score, _)| *score > 0)
            .max_by_key(|(score, _)| *score)
            .map(|(_, i)| i)
            .or_else(|| {
                free.iter()
                    .copied()
                    .find(|&i| scan.pools[i].version == pool_cfg.version)
            })
            .or_else(|| {
                free.iter()
                    .copied()
                    .find(|&i| scan.pools[i].version.is_none() || pool_cfg.version.is_none())
            });
        let sc = picked.map(|i| {
            used[i] = true;
            scan.pools[i].clone()
        });
        let service = sc
            .as_ref()
            .and_then(service_of)
            .or_else(|| service_for_config(pool_cfg, services))
            .map(|s| s.id.clone());
        let (backlog, backlog_max) = match &pool_cfg.listen {
            Some(listen) if listen.starts_with('/') => (None, pool_cfg.listen_backlog),
            Some(listen) => (crate::proc::accept_backlog(listen), pool_cfg.listen_backlog),
            None => (None, None),
        };
        let (workers, running, idle, abnormal) = counts(sc.as_ref());
        rows.push(Row {
            name: key.clone(),
            pool: real.to_string(),
            service,
            version: pool_cfg
                .version
                .clone()
                .or_else(|| sc.as_ref().and_then(|s| s.version.clone())),
            workers,
            running,
            idle,
            abnormal,
            backlog,
            backlog_max,
            cfg: Some(pool_cfg.clone()),
            scan: sc,
        });
    }

    // Running pools that no configuration file describes.
    for (i, pool) in scan.pools.iter().enumerate() {
        if used[i] {
            continue;
        }
        let service = service_of(pool);
        let mut name = pool.name.clone();
        if rows.iter().any(|r| r.name == name) {
            let suffix = pool
                .version
                .clone()
                .or_else(|| pool.master.map(|pid| pid.to_string()))
                .unwrap_or_else(|| "?".to_string());
            name = format!("{}@{suffix}", pool.name);
        }
        if rows.iter().any(|r| r.name == name) {
            name = format!("{name}#{i}");
        }
        let (workers, running, idle, abnormal) = counts(Some(pool));
        rows.push(Row {
            name,
            pool: pool.name.clone(),
            service: service.map(|s| s.id.clone()),
            version: pool.version.clone(),
            cfg: None,
            workers,
            running,
            idle,
            abnormal,
            backlog: None,
            backlog_max: None,
            scan: Some(pool.clone()),
        });
    }

    let position = |row: &Row| {
        row.service
            .as_ref()
            .and_then(|id| services.iter().position(|s| &s.id == id))
            .unwrap_or(usize::MAX)
    };
    rows.sort_by(|a, b| {
        position(a)
            .cmp(&position(b))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub fn mock_scan() -> ScanResult {
    let mut pools = Vec::new();
    let mk = |name: &str, n: usize, running: usize| {
        let workers: Vec<Worker> = (1..=n)
            .map(|i| Worker {
                pid: 10000 + i as i32,
                state: if i <= running { 'R' } else { 'S' },
                rss_kb: 20_000 + (i as i64) * 137,
                ..Default::default()
            })
            .collect();
        PoolScan {
            name: name.to_string(),
            workers,
            ..Default::default()
        }
    };
    pools.push(mk("www", 8, 4));
    pools.push(mk("api", 10, 9));
    pools.push(mk("legacy", 2, 2));
    pools.push(PoolScan {
        name: "app".to_string(),
        ..Default::default()
    });
    ScanResult {
        pools,
        masters: vec![4242],
        master_info: Vec::new(),
    }
}

pub fn mock_config() -> Config {
    use std::collections::HashMap;

    let pool = |user: &str, pm: &str, max_children: u32, max_requests: u32, listen: &str| {
        let raw = vec![
            ("user".to_string(), user.to_string()),
            ("pm".to_string(), pm.to_string()),
            ("listen".to_string(), listen.to_string()),
            ("pm.max_children".to_string(), max_children.to_string()),
            ("pm.max_requests".to_string(), max_requests.to_string()),
        ];
        PoolConfig {
            user: Some(user.to_string()),
            pm: Some(pm.to_string()),
            listen: Some(listen.to_string()),
            listen_backlog: Some(128),
            max_children: Some(max_children),
            max_requests: Some(max_requests),
            raw,
            ..Default::default()
        }
    };

    let mut pools = HashMap::new();
    let mut www = pool("www-data", "static", 8, 500, "9000");
    www.name = "www".to_string();
    www.version = Some("8.2".to_string());
    www.config_file = Some(PathBuf::from("/etc/php/8.2/fpm/pool.d/www.conf"));
    pools.insert("www".to_string(), www);
    let mut api = pool("api", "dynamic", 10, 10, "9001");
    api.name = "api".to_string();
    api.version = Some("8.3".to_string());
    api.config_file = Some(PathBuf::from("/etc/php/8.3/fpm/pool.d/api.conf"));
    api.min_spare_servers = Some(2);
    api.max_spare_servers = Some(8);
    pools.insert("api".to_string(), api);
    let mut app = pool("app", "ondemand", 3, 1000, "9002");
    app.name = "app".to_string();
    app.version = Some("8.2".to_string());
    app.config_file = Some(PathBuf::from("/etc/php/8.2/fpm/pool.d/app.conf"));
    pools.insert("app".to_string(), app);

    let config_files = [
        "/etc/php/8.2/fpm/php-fpm.conf",
        "/etc/php/8.3/fpm/php-fpm.conf",
    ]
    .iter()
    .map(|p| crate::config::ConfigFile {
        path: PathBuf::from(p),
        version: crate::config::version_from_path(Path::new(p)),
    })
    .collect();

    Config {
        pools,
        config_files,
        global_max_requests: None,
        global_memory_limit: Some(128 * 1024 * 1024),
        globals: vec![("pid.file".to_string(), "/run/php-fpm.pid".to_string())],
        error_logs: Vec::new(),
    }
}

/// Identifiers of the two demo services (see `service::Registry::mock`).
const MOCK_UNIT: &str = "systemd:php8.2-fpm.service";
const MOCK_COMMAND: &str = "cmd:/etc/php/8.3/fpm/php-fpm.conf";

pub fn mock_rows(cfg: &Config) -> Vec<Row> {
    let row = |name: &str,
               service: &str,
               master: i32,
               states: &[char],
               rss: i64,
               backlog: Option<(u32, u32)>| {
        let pool_cfg = cfg.pools.get(name).cloned();
        let version = pool_cfg.as_ref().and_then(|c| c.version.clone());
        let workers: Vec<Worker> = states
            .iter()
            .enumerate()
            .map(|(i, s)| Worker {
                pid: 10000 + i as i32 + name.as_bytes()[0] as i32 * 100,
                state: *s,
                rss_kb: rss + i as i64 * 137,
                ..Default::default()
            })
            .collect();
        Row {
            name: name.to_string(),
            pool: name.to_string(),
            service: Some(service.to_string()),
            workers: workers.len(),
            running: workers.iter().filter(|w| w.state == 'R').count(),
            idle: workers.iter().filter(|w| w.state == 'S').count(),
            abnormal: workers.iter().filter(|w| abnormal(w.state)).count(),
            backlog: backlog.map(|(b, _)| b),
            backlog_max: backlog.map(|(_, m)| m),
            scan: Some(PoolScan {
                name: name.to_string(),
                version: version.clone(),
                master: Some(master),
                uid: None,
                workers,
            }),
            version,
            cfg: pool_cfg,
        }
    };

    vec![
        row(
            "api",
            MOCK_COMMAND,
            4243,
            // One worker waits on disk I/O (D): shown in red.
            &['D', 'R', 'S', 'R', 'R', 'R', 'R', 'R', 'R', 'R'],
            22_000,
            Some((2, 511)),
        ),
        row("legacy", MOCK_COMMAND, 4243, &['R', 'R'], 18_000, None),
        row("app", MOCK_UNIT, 4242, &[], 0, Some((0, 128))),
        row(
            "www",
            MOCK_UNIT,
            4242,
            &['R', 'S', 'S'],
            20_000,
            Some((0, 128)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(listen: &str, backlog: u32) -> PoolConfig {
        PoolConfig {
            listen: Some(listen.to_string()),
            listen_backlog: Some(backlog),
            ..Default::default()
        }
    }

    #[test]
    fn build_rows_merges_config_and_scan() {
        let mut cfg = Config::default();
        cfg.pools
            .insert("www".to_string(), pool("/run/php-fpm/www.sock", 128));
        cfg.pools
            .insert("api".to_string(), pool("/run/php-fpm/api.sock", 64));

        let scan = ScanResult {
            pools: vec![
                PoolScan {
                    name: "api".to_string(),
                    workers: vec![
                        Worker {
                            pid: 2,
                            state: 'R',
                            rss_kb: 10,
                            ..Default::default()
                        },
                        Worker {
                            pid: 3,
                            state: 'S',
                            rss_kb: 20,
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                PoolScan {
                    name: "orphan".to_string(),
                    workers: vec![Worker {
                        pid: 4,
                        state: 'S',
                        rss_kb: 30,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            masters: vec![1],
            master_info: Vec::new(),
        };

        let rows = build_rows(scan, &cfg, &[]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["api", "orphan", "www"]);

        let api = rows.iter().find(|r| r.name == "api").unwrap();
        assert_eq!(api.workers, 2);
        assert_eq!(api.running, 1);
        assert_eq!(api.idle, 1);
        assert_eq!(api.backlog, None); // unix socket: only the configured max
        assert_eq!(api.backlog_max, Some(64));

        let orphan = rows.iter().find(|r| r.name == "orphan").unwrap();
        assert!(orphan.cfg.is_none());
        assert_eq!(orphan.workers, 1);

        let www = rows.iter().find(|r| r.name == "www").unwrap();
        assert_eq!(www.workers, 0); // configured but not running
        assert_eq!(www.backlog_max, Some(128));
    }

    #[test]
    fn build_rows_without_config_or_scan() {
        let rows = build_rows(
            ScanResult {
                pools: Vec::new(),
                masters: Vec::new(),
                master_info: Vec::new(),
            },
            &Config::default(),
            &[],
        );
        assert!(rows.is_empty());
    }

    #[test]
    fn mock_rows_are_stable() {
        let cfg = mock_config();
        let rows = mock_rows(&cfg);
        assert_eq!(rows.len(), 4);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["api", "legacy", "app", "www"]);
        assert_eq!(rows[0].running, 8);
        assert_eq!(rows[0].abnormal, 1);
        assert!(rows[1].cfg.is_none());
        assert_eq!(rows[3].service.as_deref(), Some(MOCK_UNIT));
        assert_eq!(mock_scan().masters, vec![4242]);

        let mut stopped = mock_rows(&cfg).remove(0);
        stopped.stop();
        assert_eq!(
            (stopped.workers, stopped.running, stopped.abnormal),
            (0, 0, 0)
        );
        assert!(stopped.scan.unwrap().workers.is_empty());
    }

    fn versioned_pool(version: &str, max_children: u32) -> PoolConfig {
        PoolConfig {
            name: "www".to_string(),
            version: Some(version.to_string()),
            config_file: Some(PathBuf::from(format!(
                "/etc/php/{version}/fpm/pool.d/www.conf"
            ))),
            max_children: Some(max_children),
            ..Default::default()
        }
    }

    fn service(id: &str, pid: Option<i32>, version: &str) -> Service {
        Service {
            id: id.to_string(),
            name: id.to_string(),
            kind: crate::service::Kind::Systemd,
            unit: Some(id.to_string()),
            user_unit: false,
            pid,
            nspid: None,
            version: Some(version.to_string()),
            config: Some(format!("/etc/php/{version}/fpm/php-fpm.conf")),
            exe: None,
            parent: None,
            running: pid.is_some(),
            startable: true,
        }
    }

    fn scanned(name: &str, version: Option<&str>, master: i32, pids: &[i32]) -> PoolScan {
        PoolScan {
            name: name.to_string(),
            version: version.map(str::to_string),
            master: Some(master),
            uid: None,
            workers: pids
                .iter()
                .map(|pid| Worker {
                    pid: *pid,
                    state: 'S',
                    ..Default::default()
                })
                .collect(),
        }
    }

    #[test]
    fn same_pool_in_two_php_versions_gets_its_own_workers() {
        let mut cfg = Config::default();
        cfg.pools
            .insert("www@8.2".to_string(), versioned_pool("8.2", 5));
        cfg.pools
            .insert("www@8.3".to_string(), versioned_pool("8.3", 9));
        let services = vec![
            service("a", Some(100), "8.2"),
            service("b", Some(200), "8.3"),
        ];
        let scan = ScanResult {
            pools: vec![
                scanned("www", Some("8.2"), 100, &[1, 2]),
                scanned("www", Some("8.3"), 200, &[3, 4, 5]),
            ],
            masters: vec![100, 200],
            master_info: Vec::new(),
        };

        let rows = build_rows(scan, &cfg, &services);
        // No third, unconfigured "www" row: every run found its configuration.
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "www@8.2");
        assert_eq!(rows[0].pool, "www");
        assert_eq!(rows[0].workers, 2);
        assert_eq!(rows[0].service.as_deref(), Some("a"));
        assert_eq!(rows[1].name, "www@8.3");
        assert_eq!(rows[1].workers, 3);
        assert_eq!(rows[1].service.as_deref(), Some("b"));
    }

    #[test]
    fn stopped_service_keeps_its_configured_pools() {
        let mut cfg = Config::default();
        cfg.pools
            .insert("www@8.2".to_string(), versioned_pool("8.2", 5));
        cfg.pools
            .insert("www@8.3".to_string(), versioned_pool("8.3", 9));
        // 8.3 is stopped: no master, no workers, but its pool is still listed
        // below it so the service can be started from there.
        let mut stopped = service("b", None, "8.3");
        stopped.config = None;
        let services = vec![service("a", Some(100), "8.2"), stopped];
        let scan = ScanResult {
            pools: vec![scanned("www", Some("8.2"), 100, &[1])],
            masters: vec![100],
            master_info: Vec::new(),
        };
        let rows = build_rows(scan, &cfg, &services);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].name, "www@8.3");
        assert_eq!(rows[1].workers, 0);
        assert_eq!(rows[1].service.as_deref(), Some("b"));
    }

    #[test]
    fn unconfigured_pools_of_two_masters_stay_separate() {
        let services = vec![
            service("a", Some(100), "8.2"),
            service("b", Some(200), "8.2"),
        ];
        let scan = ScanResult {
            pools: vec![
                scanned("www", None, 100, &[1]),
                scanned("www", None, 200, &[2, 3]),
            ],
            masters: vec![100, 200],
            master_info: Vec::new(),
        };
        let rows = build_rows(scan, &Config::default(), &services);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "www");
        assert_eq!(rows[1].name, "www@200");
        assert_eq!(rows[1].pool, "www");
        assert_eq!(rows[1].workers, 2);
    }

    #[test]
    fn abnormal_workers_are_counted() {
        let mut pool = scanned("www", None, 100, &[1, 2, 3, 4]);
        pool.workers[0].state = 'D';
        pool.workers[1].state = 'Z';
        pool.workers[2].state = 'R';
        let rows = build_rows(
            ScanResult {
                pools: vec![pool],
                masters: vec![100],
                master_info: Vec::new(),
            },
            &Config::default(),
            &[],
        );
        assert_eq!(rows[0].running, 1);
        assert_eq!(rows[0].idle, 1);
        assert_eq!(rows[0].abnormal, 2);
    }

    #[test]
    fn mock_config_has_pools() {
        let cfg = mock_config();
        let mut names: Vec<&String> = cfg.pools.keys().collect();
        names.sort();
        assert_eq!(names, vec!["api", "app", "www"]);

        let map = &cfg.pools;
        assert_eq!(map["www"].max_children, Some(8));
        assert_eq!(map["api"].min_spare_servers, Some(2));
        assert_eq!(map["app"].pm.as_deref(), Some("ondemand"));
    }
}
