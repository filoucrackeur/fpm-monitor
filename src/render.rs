use crate::data::Row;
use crate::i18n;
use crate::service::Service;
use crate::term::{pad, Color, Style};

fn headers() -> Vec<String> {
    let l = i18n::l();
    vec![
        l.pools.to_uppercase(),
        "TYPE".to_string(),
        l.workers.to_uppercase(),
        l.running.to_uppercase(),
        l.idle.to_uppercase(),
        l.backlog.to_uppercase(),
        "MAX_CHILD".to_string(),
        "MAX_REQ".to_string(),
        l.mem.to_uppercase(),
    ]
}

/// `Option<&Service>::is_none_or(|s| s.running)`, usable with the MSRV.
trait RunningOrUnknown {
    fn is_none_or_running(&self) -> bool;
}

impl RunningOrUnknown for Option<&Service> {
    fn is_none_or_running(&self) -> bool {
        match self {
            Some(service) => service.running,
            None => true,
        }
    }
}

struct Cell {
    plain: String,
    colored: String,
}

impl Cell {
    fn new(style: &Style, plain: &str, color: Option<Color>, bold: bool) -> Cell {
        let colored = match color {
            Some(c) if bold => style.paint_bold(plain, c),
            Some(c) => style.paint(plain, c),
            None => plain.to_string(),
        };
        Cell {
            plain: plain.to_string(),
            colored,
        }
    }
}

/// One-line description of a service, shown above its pools:
/// `php8.2-fpm.service · systemd · PID 4242`.
pub fn service_title(service: Option<&Service>) -> String {
    let l = i18n::l();
    let Some(service) = service else {
        return l.svc_none.to_string();
    };
    let mut parts = vec![service.name.clone()];
    parts.push(match service.kind {
        crate::service::Kind::Systemd => "systemd".to_string(),
        crate::service::Kind::Command => l.svc_command.to_string(),
    });
    if let Some(parent) = service.parent.as_deref().filter(|p| *p != "systemd") {
        parts.push(parent.to_string());
    }
    match service.pid {
        Some(pid) => parts.push(format!("PID {pid}")),
        None => parts.push(l.svc_stopped.to_string()),
    }
    parts.join(" · ")
}

/// Name of a pool under its service: the real pool name, with its PHP version
/// only when the service does not already run that version.
pub fn pool_label(row: &Row, services: &[Service]) -> String {
    let service = row
        .service
        .as_ref()
        .and_then(|id| services.iter().find(|s| &s.id == id));
    match &row.version {
        Some(version) if service.and_then(|s| s.version.as_ref()) != Some(version) => {
            format!("{} ({version})", row.pool)
        }
        _ => row.pool.clone(),
    }
}

/// Index of the row starting each service group, with that service.
/// Rows arrive sorted by service.
pub fn groups<'a>(rows: &[Row], services: &'a [Service]) -> Vec<(usize, Option<&'a Service>)> {
    let mut out: Vec<(usize, Option<&'a Service>)> = Vec::new();
    let mut previous: Option<&Option<String>> = None;
    for (i, row) in rows.iter().enumerate() {
        if previous != Some(&row.service) {
            let service = row
                .service
                .as_ref()
                .and_then(|id| services.iter().find(|s| &s.id == id));
            out.push((i, service));
            previous = Some(&row.service);
        }
    }
    out
}

pub fn render(rows: &[Row], masters: &[i32], services: &[Service], verbose: bool, style: &Style) {
    let table: Vec<Vec<Cell>> = rows
        .iter()
        .map(|r| row_cells(r, &pool_label(r, services), style))
        .collect();
    let widths = column_widths(&table);
    let starts = groups(rows, services);
    // A single anonymous group is the historical flat table.
    let grouped = !services.is_empty();

    let header: Vec<String> = headers()
        .iter()
        .enumerate()
        .map(|(i, h)| pad(&style.paint_bold(h, Color::Blue), h, widths[i]))
        .collect();
    println!("{}", header.join("  "));

    let total: usize = widths.iter().sum::<usize>() + (widths.len() - 1) * 2;
    println!("{}", style.paint(&"─".repeat(total), Color::Blue));

    for (i, row) in rows.iter().enumerate() {
        if grouped {
            if let Some((_, service)) = starts.iter().find(|(start, _)| *start == i) {
                let running = service.is_none_or_running();
                let title = format!("▸ {}", service_title(*service));
                let color = if running { Color::Blue } else { Color::Red };
                println!("{}", style.paint_bold(&title, color));
            }
        }
        let line: Vec<String> = table[i]
            .iter()
            .enumerate()
            .map(|(j, c)| pad(&c.colored, &c.plain, widths[j]))
            .collect();
        println!("{}", line.join("  "));
        print_workers(row, verbose, style);
    }

    println!();
    print_summary(rows, masters, style);
    print_legend(style);
}

fn row_cells(row: &Row, label: &str, style: &Style) -> Vec<Cell> {
    let cfg = row.cfg.as_ref();
    let max_children = cfg.and_then(|c| c.max_children);
    let max_requests = cfg.and_then(|c| c.max_requests);
    let pm = cfg.and_then(|c| c.pm.as_deref());

    let missing_static = row.workers == 0 && matches!(pm, Some("static") | Some("dynamic"));
    let workers_color = if missing_static {
        Color::Red
    } else {
        Color::White
    };

    let backlog_str = match (row.backlog, row.backlog_max) {
        (Some(b), Some(m)) if m > 0 => format!("{b}/{m}"),
        (Some(b), _) => b.to_string(),
        (None, _) => "-".to_string(),
    };
    let backlog_color = match row.backlog {
        Some(0) => Color::Green,
        Some(_) => Color::Red,
        None => Color::White,
    };
    let mem_str = match &row.scan {
        Some(sc) if !sc.workers.is_empty() => {
            let sum: i64 = sc.workers.iter().map(|w| w.rss_kb.max(0)).sum();
            fmt_mem(sum)
        }
        _ => "-".to_string(),
    };

    let name = format!("  {label}");
    vec![
        Cell::new(style, &name, Some(Color::White), true),
        Cell::new(style, pm.unwrap_or("?"), Some(type_color(pm)), false),
        Cell::new(style, &row.workers.to_string(), Some(workers_color), false),
        Cell::new(
            style,
            &row.running.to_string(),
            Some(load_color(row.running, max_children)),
            false,
        ),
        Cell::new(style, &row.idle.to_string(), Some(idle_color(row)), false),
        Cell::new(style, &backlog_str, Some(backlog_color), false),
        Cell::new(
            style,
            &max_children.map_or("-".to_string(), |v| v.to_string()),
            Some(Color::White),
            false,
        ),
        Cell::new(
            style,
            &max_requests.map_or("-".to_string(), |v| v.to_string()),
            Some(max_requests_color(max_requests)),
            false,
        ),
        Cell::new(style, &mem_str, Some(Color::White), false),
    ]
}

fn fmt_mem(kb: i64) -> String {
    if kb < 0 {
        return "-".to_string();
    }
    if kb >= 1_048_576 {
        format!("{:.1}G", kb as f64 / 1_048_576.0)
    } else if kb >= 1024 {
        format!("{:.1}M", kb as f64 / 1024.0)
    } else {
        format!("{kb}K")
    }
}

fn pool_mem_kb(row: &Row) -> i64 {
    match &row.scan {
        Some(sc) => sc.workers.iter().map(|w| w.rss_kb.max(0)).sum(),
        None => 0,
    }
}

fn column_widths(table: &[Vec<Cell>]) -> Vec<usize> {
    let mut widths: Vec<usize> = headers().iter().map(|h| h.chars().count()).collect();
    for row in table {
        for (i, c) in row.iter().enumerate() {
            let len = c.plain.chars().count();
            if len > widths[i] {
                widths[i] = len;
            }
        }
    }
    widths
}

fn type_color(pm: Option<&str>) -> Color {
    match pm {
        Some("static") => Color::Blue,
        Some("dynamic") => Color::Green,
        Some("ondemand") => Color::White,
        _ => Color::White,
    }
}

fn load_color(running: usize, max_children: Option<u32>) -> Color {
    if running == 0 {
        return Color::Green;
    }
    match max_children {
        Some(mc) if mc > 0 => {
            let ratio = running as f32 / mc as f32;
            if ratio >= 0.8 {
                Color::Red
            } else if ratio >= 0.5 {
                Color::White
            } else {
                Color::Green
            }
        }
        _ => Color::White,
    }
}

fn idle_color(row: &Row) -> Color {
    if row.idle > 0 {
        Color::Green
    } else if row.running > 0 {
        Color::Red
    } else {
        Color::White
    }
}

fn max_requests_color(mr: Option<u32>) -> Color {
    match mr {
        Some(0) | None => Color::White,
        Some(n) if n < 100 => Color::Red,
        Some(_) => Color::Green,
    }
}

fn print_workers(row: &Row, verbose: bool, style: &Style) {
    if !verbose {
        return;
    }
    if let Some(scan) = &row.scan {
        for (i, w) in scan.workers.iter().enumerate() {
            let state_color = match w.state {
                'R' => Color::Blue,
                'S' => Color::Green,
                'D' | 'Z' | 'X' | 'T' => Color::Red,
                _ => Color::White,
            };
            let branch = if i + 1 == scan.workers.len() {
                "└─"
            } else {
                "├─"
            };
            let rss = if w.rss_kb >= 0 {
                format!("{} KB", w.rss_kb)
            } else {
                "-".to_string()
            };
            println!(
                "     {branch} pid={:<7} state={} rss={}",
                w.pid,
                style.paint(&w.state.to_string(), state_color),
                style.paint(&rss, Color::White),
            );
        }
    }
}

fn print_summary(rows: &[Row], masters: &[i32], style: &Style) {
    let l = i18n::l();
    let total: usize = rows.iter().map(|r| r.workers).sum();
    let running: usize = rows.iter().map(|r| r.running).sum();
    let idle: usize = rows.iter().map(|r| r.idle).sum();
    let backlog: u32 = rows.iter().filter_map(|r| r.backlog).sum();

    // The totals are compared with the capacity of all the pools together.
    let capacity: u32 = rows
        .iter()
        .filter_map(|r| r.cfg.as_ref())
        .filter_map(|c| c.max_children)
        .sum();
    let load = load_color(running, Some(capacity).filter(|c| *c > 0));
    let idle_c = if idle > 0 { Color::Green } else { Color::White };
    let backlog_c = if backlog > 0 {
        Color::Red
    } else {
        Color::Green
    };

    println!(
        "{}: {} | {}: {} | {}: {} | {}: {} | {}: {} | {}: {}",
        style.paint_bold(l.pools, Color::Blue),
        style.paint(&rows.len().to_string(), Color::Blue),
        style.paint_bold(l.workers, Color::Blue),
        style.paint(&total.to_string(), Color::White),
        style.paint_bold(l.running, Color::Blue),
        style.paint(&running.to_string(), load),
        style.paint_bold(l.idle, Color::Blue),
        style.paint(&idle.to_string(), idle_c),
        style.paint_bold(l.backlog, Color::Blue),
        style.paint(&backlog.to_string(), backlog_c),
        style.paint_bold(l.mem, Color::Blue),
        style.paint(&fmt_mem(rows.iter().map(pool_mem_kb).sum()), Color::White,),
    );

    if !masters.is_empty() {
        let m: Vec<String> = masters.iter().map(|p| p.to_string()).collect();
        println!(
            "{} {}",
            style.paint_bold(l.master_pid, Color::Blue),
            style.paint(&m.join(", "), Color::White)
        );
    }
}

fn print_legend(style: &Style) {
    let l = i18n::l();
    println!(
        "{} {}",
        style.paint_bold(l.legend, Color::Blue),
        [
            style.paint(l.leg_red, Color::Red),
            style.paint(l.leg_green, Color::Green),
            style.paint(l.leg_white, Color::White),
            style.paint(l.leg_blue, Color::Blue),
        ]
        .join(" · ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_formatting() {
        assert_eq!(fmt_mem(-1), "-");
        assert_eq!(fmt_mem(0), "0K");
        assert_eq!(fmt_mem(1023), "1023K");
        assert_eq!(fmt_mem(1024), "1.0M");
        assert_eq!(fmt_mem(1536), "1.5M");
        assert_eq!(fmt_mem(1_048_576), "1.0G");
    }

    #[test]
    fn load_colors_are_threshold_based() {
        assert_eq!(load_color(0, Some(10)), Color::Green);
        assert_eq!(load_color(4, Some(10)), Color::Green);
        assert_eq!(load_color(5, Some(10)), Color::White);
        assert_eq!(load_color(8, Some(10)), Color::Red);
        assert_eq!(load_color(10, None), Color::White);
        assert_eq!(load_color(10, Some(0)), Color::White);
    }

    #[test]
    fn type_colors() {
        assert_eq!(type_color(Some("static")), Color::Blue);
        assert_eq!(type_color(Some("dynamic")), Color::Green);
        assert_eq!(type_color(Some("ondemand")), Color::White);
        assert_eq!(type_color(Some("unknown")), Color::White);
        assert_eq!(type_color(None), Color::White);
    }

    #[test]
    fn rows_are_grouped_under_their_service() {
        let cfg = crate::data::mock_config();
        let rows = crate::data::mock_rows(&cfg);
        let services = crate::service::Registry::mock().update(&[]);
        let starts = groups(&rows, &services);
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0].0, 0);
        assert_eq!(starts[1].0, 2);
        assert_eq!(
            service_title(starts[0].1),
            "php-fpm8.3 · command · tini · PID 4243"
        );
        assert_eq!(
            service_title(starts[1].1),
            "php8.2-fpm.service · systemd · PID 4242"
        );
        assert_eq!(service_title(None), "No service");
        let mut stopped = services[1].clone();
        stopped.pid = None;
        stopped.running = false;
        assert!(service_title(Some(&stopped)).ends_with("stopped"));
        assert!(Some(&services[0]).is_none_or_running());
        assert!(!Some(&stopped).is_none_or_running());
        // The version is not repeated under a service that already runs it.
        assert_eq!(pool_label(&rows[0], &services), "api");
        assert_eq!(pool_label(&rows[0], &[]), "api (8.3)");
        let mut other = crate::data::mock_rows(&cfg);
        other[3].version = Some("8.4".to_string());
        assert_eq!(pool_label(&other[3], &services), "www (8.4)");
    }

    #[test]
    fn max_requests_colors() {
        assert_eq!(max_requests_color(None), Color::White);
        assert_eq!(max_requests_color(Some(0)), Color::White);
        assert_eq!(max_requests_color(Some(500)), Color::Green);
        assert_eq!(max_requests_color(Some(10)), Color::Red);
    }
}
