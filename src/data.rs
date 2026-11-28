use crate::config::{Config, PoolConfig};
use crate::proc::{PoolScan, ScanResult, Worker};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct Row {
    pub name: String,
    /// PHP-FPM version of the master running this pool.
    pub version: Option<String>,
    pub cfg: Option<PoolConfig>,
    pub workers: usize,
    pub running: usize,
    pub idle: usize,
    pub backlog: Option<u32>,
    pub backlog_max: Option<u32>,
    pub scan: Option<PoolScan>,
}

/// Builds the rows (pools) from the /proc scan + configuration.
/// No network calls: workers/states read from /proc, backlog read from the
/// socket tables (/proc/net/tcp{,6}) for TCP listens, and for
/// Unix sockets, only the maximum supplied by listen.backlog is kept.
pub fn build_rows(scan: ScanResult, cfg: &Config) -> Vec<Row> {
    let mut names: Vec<String> = scan
        .pools
        .iter()
        .map(|p| p.name.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    for name in cfg.pools.keys() {
        names.push(name.clone());
    }
    names.sort();
    names.dedup();

    names
        .into_iter()
        .map(|name| {
            let wanted_version = cfg.pools.get(&name).and_then(|c| c.version.clone());
            // Prefer the run with the same PHP version; fall back to an
            // unversioned run only when no exact match exists.
            let sc = scan
                .pools
                .iter()
                .find(|p| p.name == name && p.version == wanted_version)
                .or_else(|| {
                    scan.pools
                        .iter()
                        .find(|p| p.name == name && (p.version.is_none() || wanted_version.is_none()))
                })
                .cloned();
            let workers = sc.as_ref().map(|p| p.workers.len()).unwrap_or(0);
            let running = sc
                .as_ref()
                .map(|p| p.workers.iter().filter(|w| w.state == 'R').count())
                .unwrap_or(0);
            let idle = sc
                .as_ref()
                .map(|p| p.workers.iter().filter(|w| w.state == 'S').count())
                .unwrap_or(0);
            let cfg = cfg.pools.get(&name).cloned();

            let (backlog, backlog_max) = match &cfg {
                Some(c) => match &c.listen {
                    Some(listen) if listen.starts_with('/') => (None, c.listen_backlog),
                    Some(listen) => (crate::proc::accept_backlog(listen), c.listen_backlog),
                    None => (None, None),
                },
                None => (None, None),
            };

            Row {
                version: cfg
                    .as_ref()
                    .and_then(|c| c.version.clone())
                    .or_else(|| sc.as_ref().and_then(|s| s.version.clone())),
                cfg,
                name,
                workers,
                running,
                idle,
                backlog,
                backlog_max,
                scan: sc,
            }
        })
        .collect()
}

pub fn mock_scan() -> ScanResult {
    let mut pools = Vec::new();
    let mk = |name: &str, n: usize, running: usize| {
        let workers: Vec<Worker> = (1..=n)
            .map(|i| Worker {
                pid: 10000 + i as i32,
                state: if i <= running { 'R' } else { 'S' },
                rss_kb: 20_000 + (i as i64) * 137,
            })
            .collect();
        PoolScan {
            name: name.to_string(),
            version: None,
            workers,
        }
    };
    pools.push(mk("www", 8, 4));
    pools.push(mk("api", 10, 9));
    pools.push(mk("legacy", 2, 2));
    pools.push(PoolScan {
        name: "app".to_string(),
        version: None,
        workers: Vec::new(),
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

    let config_files = ["/etc/php/8.2/fpm/php-fpm.conf", "/etc/php/8.3/fpm/php-fpm.conf"]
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
    }
}

pub fn mock_rows(cfg: &Config) -> Vec<Row> {
    let mut cfg_map = cfg.pools.clone();
    let mut take = |name: &str| cfg_map.remove(name);

    let scan = |name: &str, states: &[char], rss: i64| {
        Some(PoolScan {
            name: name.to_string(),
            version: cfg.pools.get(name).and_then(|c| c.version.clone()),
            workers: states
                .iter()
                .enumerate()
                .map(|(i, s)| Worker {
                    pid: 10000 + i as i32 + name.as_bytes()[0] as i32 * 100,
                    state: *s,
                    rss_kb: rss + i as i64 * 137,
                })
                .collect(),
        })
    };

    vec![
        Row {
            cfg: take("www"),
            name: "www".to_string(),
            version: cfg.pools.get("www").and_then(|c| c.version.clone()),
            workers: 3,
            running: 1,
            idle: 2,
            backlog: Some(0),
            backlog_max: Some(128),
            scan: scan("www", &['R', 'S', 'S'], 20_000),
        },
        Row {
            cfg: take("api"),
            name: "api".to_string(),
            version: cfg.pools.get("api").and_then(|c| c.version.clone()),
            workers: 10,
            running: 9,
            idle: 1,
            backlog: Some(2),
            backlog_max: Some(511),
            scan: scan(
                "api",
                &['R', 'R', 'S', 'R', 'R', 'R', 'R', 'R', 'R', 'R'],
                22_000,
            ),
        },
        Row {
            cfg: take("app"),
            name: "app".to_string(),
            version: cfg.pools.get("app").and_then(|c| c.version.clone()),
            workers: 0,
            running: 0,
            idle: 0,
            backlog: Some(0),
            backlog_max: Some(128),
            scan: scan("app", &[], 0),
        },
        Row {
            cfg: None,
            name: "legacy".to_string(),
            version: None,
            workers: 2,
            running: 2,
            idle: 0,
            backlog: None,
            backlog_max: None,
            scan: scan("legacy", &['R', 'R'], 18_000),
        },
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
                    version: None,
                    workers: vec![
                        Worker {
                            pid: 2,
                            state: 'R',
                            rss_kb: 10,
                        },
                        Worker {
                            pid: 3,
                            state: 'S',
                            rss_kb: 20,
                        },
                    ],
                },
                PoolScan {
                    name: "orphan".to_string(),
                    version: None,
                    workers: vec![Worker {
                        pid: 4,
                        state: 'S',
                        rss_kb: 30,
                    }],
                },
            ],
            masters: vec![1],
            master_info: Vec::new(),
        };

        let rows = build_rows(scan, &cfg);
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
        );
        assert!(rows.is_empty());
    }

    #[test]
    fn mock_rows_are_stable() {
        let cfg = mock_config();
        let rows = mock_rows(&cfg);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].name, "www");
        assert_eq!(rows[1].running, 9);
        assert!(rows[3].cfg.is_none());
        assert_eq!(mock_scan().masters, vec![4242]);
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
