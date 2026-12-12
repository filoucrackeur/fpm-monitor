//! Per-pool access scope based on the user who started fpm-monitor.
//!
//! Root (or a platform where the user cannot be determined) sees everything.
//! Any other user only sees the pools whose `user` directive matches that
//! account. This is application-level filtering: it does not replace Unix file
//! permissions, `hidepid`, or any other OS isolation mechanism.

use crate::config::{Config, PoolConfig};
use crate::proc::ScanResult;
use std::collections::HashSet;
use std::fs;
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub uid: Option<u32>,
    pub username: Option<String>,
}

impl Identity {
    /// Resolves the launcher identity once, at startup.
    pub fn current() -> Self {
        let uid = uid_from_proc().or_else(|| command_output(&["-u"]).and_then(|s| s.parse().ok()));
        let username = command_output(&["-un"]).or_else(|| uid.and_then(username_from_passwd));
        Self { uid, username }
    }

    /// True when filtering is meaningful: a non-root Unix user was detected.
    pub fn restricted(&self) -> bool {
        matches!(self.uid, Some(uid) if uid != 0)
    }

    /// Whether a pool belongs to this identity.
    pub fn allows(&self, pool: &PoolConfig) -> bool {
        if !self.restricted() {
            return true;
        }
        match pool.user.as_deref() {
            // PHP-FPM allows `user` to be omitted when it is not started as
            // root; those processes then run as the launcher.
            None => true,
            Some(declared) => {
                if self.username.as_deref() == Some(declared) {
                    return true;
                }
                match declared.parse::<u32>() {
                    Ok(uid) => Some(uid) == self.uid,
                    Err(_) => false,
                }
            }
        }
    }
}

/// Names of the pools visible to this identity. `None` means no filtering.
pub fn allowed_names(identity: &Identity, cfg: &Config) -> Option<HashSet<String>> {
    if !identity.restricted() {
        return None;
    }
    Some(
        cfg.pools
            .iter()
            .filter(|(_, pool)| identity.allows(pool))
            .map(|(key, pool)| {
                if pool.name.is_empty() {
                    key.clone()
                } else {
                    pool.name.clone()
                }
            })
            .collect(),
    )
}

/// Keeps only the configuration of the allowed pools.
///
/// A pool whose configured `user` does not match the launcher is still kept
/// when the scan shows it running under the launcher: PHP-FPM ignores `user`
/// when it does not run as root, so the configuration alone can be misleading.
/// The version must match too, so a stopped pool from another PHP version is
/// not pulled in by a running pool that happens to share its name.
pub fn filter_config(
    cfg: Config,
    allowed: &Option<HashSet<String>>,
    scan: Option<&ScanResult>,
    uid: Option<u32>,
) -> Config {
    let Some(allowed) = allowed else {
        return cfg;
    };
    let owned = |name: &str, version: Option<&str>| {
        uid.is_some_and(|uid| {
            scan.is_some_and(|scan| {
                scan.pools.iter().any(|pool| {
                    pool.name == name
                        && pool.uid == Some(uid)
                        && pool.version.as_deref() == version
                })
            })
        })
    };
    Config {
        pools: cfg
            .pools
            .into_iter()
            .filter(|(key, pool)| {
                let name = if pool.name.is_empty() {
                    key.as_str()
                } else {
                    &pool.name
                };
                allowed.contains(name) || owned(name, pool.version.as_deref())
            })
            .collect(),
        ..cfg
    }
}

/// Keeps only the scanned pools of the allowed identity.
///
/// A pool is visible when its workers run as the launcher (`uid`). When the
/// platform does not tell who owns the workers, the pool name must be one the
/// configuration attributes to the launcher.
///
/// A master is only kept when it reveals nothing more: it runs as the
/// launcher, or every pool it manages is visible anyway. Otherwise its PID
/// (and the service behind it) stays hidden, and the pools lose their link to
/// it.
pub fn filter_scan(
    scan: ScanResult,
    allowed: &Option<HashSet<String>>,
    uid: Option<u32>,
) -> ScanResult {
    let Some(allowed) = allowed else {
        return scan;
    };
    let visible = |pool: &crate::proc::PoolScan| match pool.uid {
        Some(owner) => Some(owner) == uid,
        None => allowed.contains(&pool.name),
    };
    let master_info: Vec<_> = scan
        .master_info
        .into_iter()
        .filter(|m| {
            let mut pools = scan.pools.iter().filter(|p| p.master == Some(m.pid));
            let own = m.uid.is_some() && m.uid == uid;
            own || (pools.clone().next().is_some() && pools.all(visible))
        })
        .collect();
    let masters: Vec<i32> = master_info.iter().map(|m| m.pid).collect();
    ScanResult {
        pools: scan
            .pools
            .into_iter()
            .filter(visible)
            .map(|mut pool| {
                if pool.master.is_some_and(|pid| !masters.contains(&pid)) {
                    pool.master = None;
                }
                pool
            })
            .collect(),
        masters,
        master_info,
    }
}

/// Reads the effective UID from Linux `/proc`, without spawning a process.
fn uid_from_proc() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    parse_uid_status(&status)
}

fn parse_uid_status(status: &str) -> Option<u32> {
    status
        .lines()
        .find(|line| line.starts_with("Uid:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
}

/// Debian/macOS fallback when `id -un` is unavailable.
fn username_from_passwd(uid: u32) -> Option<String> {
    let passwd = fs::read_to_string("/etc/passwd").ok()?;
    parse_passwd(&passwd, uid)
}

fn parse_passwd(passwd: &str, uid: u32) -> Option<String> {
    for line in passwd.lines() {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let _password = fields.next()?;
        let value = fields.next()?;
        if value.parse::<u32>().ok() == Some(uid) {
            return Some(name.to_string());
        }
    }
    None
}

fn command_output(args: &[&str]) -> Option<String> {
    for binary in ["/usr/bin/id", "id"] {
        let Ok(output) = Command::new(binary).args(args).output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc::Worker;

    fn identity(uid: Option<u32>, username: Option<&str>) -> Identity {
        Identity {
            uid,
            username: username.map(str::to_string),
        }
    }

    fn pool(user: Option<&str>) -> PoolConfig {
        PoolConfig {
            user: user.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn root_sees_every_pool() {
        let root = identity(Some(0), Some("root"));
        let cfg = Config {
            pools: [("www".into(), pool(Some("www-data")))]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        assert!(root.allows(&pool(Some("nobody"))));
        assert!(allowed_names(&root, &cfg).is_none());
    }

    #[test]
    fn non_root_only_matches_declared_user() {
        let user = identity(Some(1000), Some("www-data"));
        assert!(user.allows(&pool(Some("www-data"))));
        assert!(user.allows(&pool(Some("1000"))));
        assert!(user.allows(&pool(None)));
        assert!(!user.allows(&pool(Some("api"))));
        assert!(!user.allows(&pool(Some("2000"))));
    }

    #[test]
    fn unknown_username_fails_closed() {
        let user = identity(Some(1000), None);
        assert!(user.restricted());
        assert!(!user.allows(&pool(Some("www-data"))));
        assert!(user.allows(&pool(None)));
    }

    #[test]
    fn restricted_scope_filters_config_and_scan() {
        let user = identity(Some(1000), Some("www-data"));
        let mut cfg = Config::default();
        cfg.pools.insert("www".into(), pool(Some("www-data")));
        cfg.pools.insert("api".into(), pool(Some("api")));
        let allowed = allowed_names(&user, &cfg).unwrap();
        assert_eq!(allowed, ["www".to_string()].into_iter().collect());

        let filtered = filter_config(cfg, &Some(allowed.clone()), None, Some(1000));
        assert!(filtered.pools.contains_key("www"));
        assert!(!filtered.pools.contains_key("api"));

        let scan = ScanResult {
            pools: vec![
                crate::proc::PoolScan {
                    name: "www".into(),
                    version: None,
                    master: Some(42),
                    uid: None,
                    workers: vec![Worker {
                        pid: 1,
                        state: 'S',
                        rss_kb: 1,
                        ..Default::default()
                    }],
                },
                // Same master, somebody else's pool: the master stays hidden.
                crate::proc::PoolScan {
                    name: "api".into(),
                    master: Some(42),
                    ..Default::default()
                },
            ],
            masters: vec![42],
            master_info: vec![crate::proc::MasterInfo {
                pid: 42,
                uid: Some(0),
                ..Default::default()
            }],
        };
        let scan = filter_scan(scan, &Some(allowed), Some(1000));
        assert_eq!(scan.pools.len(), 1);
        assert_eq!(scan.pools[0].name, "www");
        assert!(scan.masters.is_empty());
        assert!(scan.master_info.is_empty());
        // The pool no longer points at a master the user must not see.
        assert_eq!(scan.pools[0].master, None);
    }

    fn owned_pool(name: &str, master: i32, uid: u32) -> crate::proc::PoolScan {
        crate::proc::PoolScan {
            name: name.into(),
            master: Some(master),
            uid: Some(uid),
            ..Default::default()
        }
    }

    fn owned_master(pid: i32, uid: u32) -> crate::proc::MasterInfo {
        crate::proc::MasterInfo {
            pid,
            uid: Some(uid),
            ..Default::default()
        }
    }

    #[test]
    fn restricted_user_keeps_their_own_master() {
        let scan = ScanResult {
            pools: vec![owned_pool("www", 42, 1000)],
            masters: vec![42, 43],
            master_info: vec![owned_master(42, 1000), owned_master(43, 0)],
        };
        let allowed = Some(["www".to_string()].into_iter().collect());
        let scan = filter_scan(scan, &allowed, Some(1000));
        assert_eq!(scan.masters, vec![42]);
        assert_eq!(scan.pools[0].master, Some(42));
    }

    #[test]
    fn config_filter_uses_live_ownership_when_user_is_ignored() {
        // PHP-FPM ignores `user` when it does not run as root: the 8.6 pool
        // runs as the launcher, so its configuration stays visible. The
        // stopped 8.5 pool with the same name must not come along.
        let user = identity(Some(1000), Some("philippe"));
        let mut cfg = Config::default();
        let mut old = pool(Some("_www"));
        old.name = "www".into();
        old.version = Some("8.5".into());
        let mut current = pool(Some("_www"));
        current.name = "www".into();
        current.version = Some("8.6".into());
        cfg.pools.insert("www@8.5".into(), old);
        cfg.pools.insert("www@8.6".into(), current);
        let allowed = allowed_names(&user, &cfg).unwrap();
        assert!(allowed.is_empty());

        let scan = ScanResult {
            pools: vec![crate::proc::PoolScan {
                name: "www".into(),
                version: Some("8.6".into()),
                master: Some(42),
                uid: Some(1000),
                ..Default::default()
            }],
            masters: vec![42],
            master_info: vec![owned_master(42, 1000)],
        };
        let filtered = filter_config(cfg.clone(), &Some(allowed.clone()), Some(&scan), Some(1000));
        assert!(filtered.pools.contains_key("www@8.6"));
        assert!(!filtered.pools.contains_key("www@8.5"));

        // A live pool owned by somebody else unlocks nothing.
        let foreign = ScanResult {
            pools: vec![crate::proc::PoolScan {
                name: "www".into(),
                version: Some("8.6".into()),
                uid: Some(2000),
                ..Default::default()
            }],
            masters: vec![],
            master_info: vec![],
        };
        let filtered = filter_config(cfg, &Some(allowed), Some(&foreign), Some(1000));
        assert!(filtered.pools.is_empty());
    }

    #[test]
    fn worker_owner_decides_not_the_pool_name() {
        // A container started by root whose only pool runs as the launcher,
        // without any configuration file on the host: the pool is theirs, and
        // so is the view of its master.
        // Another master runs a pool with an allowed *name* as someone else.
        let scan = ScanResult {
            pools: vec![
                owned_pool("www", 42, 1000),
                owned_pool("www", 50, 33),
                owned_pool("mine", 60, 1000),
                owned_pool("theirs", 60, 33),
            ],
            masters: vec![42, 50, 60],
            master_info: vec![
                owned_master(42, 0),
                owned_master(50, 0),
                owned_master(60, 0),
            ],
        };
        let allowed = Some(["www".to_string()].into_iter().collect());
        let scan = filter_scan(scan, &allowed, Some(1000));
        let seen: Vec<(&str, Option<i32>)> = scan
            .pools
            .iter()
            .map(|p| (p.name.as_str(), p.master))
            .collect();
        // Master 60 also runs somebody else's pool: it stays hidden.
        assert_eq!(seen, vec![("www", Some(42)), ("mine", None)]);
        assert_eq!(scan.masters, vec![42]);
    }

    #[test]
    fn unrestricted_scope_keeps_everything() {
        let cfg = Config {
            pools: [("api".into(), pool(Some("api")))].into_iter().collect(),
            ..Default::default()
        };
        let scan = ScanResult {
            pools: vec![crate::proc::PoolScan {
                name: "api".into(),
                ..Default::default()
            }],
            masters: vec![42],
            master_info: Vec::new(),
        };
        assert!(filter_config(cfg.clone(), &None, None, Some(1000)).pools.contains_key("api"));
        let kept = filter_scan(scan, &None, Some(0));
        assert_eq!(kept.pools.len(), 1);
        assert_eq!(kept.masters, vec![42]);
    }

    #[test]
    fn parses_linux_uid_line() {
        let status = "Name:\tphp-fpm\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\n";
        assert_eq!(parse_uid_status(status), Some(1000));
        assert_eq!(parse_uid_status("Name:\tphp-fpm\n"), None);
    }

    #[test]
    fn parses_passwd_uid() {
        let passwd = "root:x:0:0:root:/root:/bin/sh\nwww-data:x:33:33:www:/var/www:/bin/sh\n";
        assert_eq!(parse_passwd(passwd, 33).as_deref(), Some("www-data"));
        assert_eq!(parse_passwd(passwd, 99), None);
    }
}
