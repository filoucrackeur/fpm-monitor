use super::Labels;

pub(super) const LABELS: &Labels = &Labels {
    tab_monitoring: "Monitorowanie",
    tab_graphs: "Wykresy",
    tab_logs: "Dzienniki",
    tab_configs: "Konfiguracje",
    pools: "Pule",
    workers: "Procesy",
    running: "Aktywne",
    idle: "Bezczynne",
    backlog: "Kolejka",
    mem: "Pamięć",
    master: "Master",
    help: "q wyjście · Tab następna zakładka · 1-4 zakładka · ← → podzakładka · ↑ ↓ monitorowanie",
    no_pool: "Nie wykryto żadnej puli.",
    last_measurements: "ostatnie {} pomiary",
    g_running: "aktywne",
    g_workers: "procesy",
    g_idle: "bezczynne",
    g_backlog: "kolejka",
    log_php: "Dziennik PHP",
    slow_queries: "Wolne zapytania",
    access: "Dostęp",
    no_entries: "(brak wpisów)",
    older_lines: "+{} starszych linii",
    more_workers: "+{} więcej",
    pool_configs: "Konfiguracje pul",
    no_config: "Nie znaleziono konfiguracji.",
    unknown_pool: "Nieznana pula.",
    no_directives: "(nie odczytano dyrektyw)",
    master_pid: "PID master",
    legend: "Legenda:",
    leg_red: "czerwony = nasycenie/kolejka",
    leg_green: "zielony = zdrowy/bezczynny",
    leg_white: "biały = neutralny/ondemand",
    leg_blue: "niebieski = aktywny/static",
    read_proc: "nie można odczytać /proc (wymagany Linux): {}",
    unknown_option: "nieznana opcja: {}",
    run_help: "uruchom z --help",
    invalid_port: "nieprawidłowy port: {} (oczekiwano 1-65535)",
    web_serving: "interfejs webowy nasłuchuje na http://127.0.0.1:{} (Ctrl-C, aby wyjść)",
    web_error: "nie można uruchomić interfejsu webowego: {}",
    skip_content: "Przejdź do treści",
    menu: "Menu",
    language: "Język",
    web_dashboard: "panel internetowy",
    theme_dark: "Tryb ciemny",
    theme_light: "Tryb jasny",
    connecting: "łączenie…",
    disconnected: "rozłączono",
    mock_data: "dane demonstracyjne",
    live: "na żywo",
    updated: "zaktualizowano",
    pool: "Pula",
    type_label: "Typ",
    listen_unix: "Gniazdo Unix",
    listen_tcp: "Sieć TCP",
    severity_other: "Inne",
    severity: "Ważność",
    severity_notice: "Uwaga",
    severity_warning: "Ostrzeżenie",
    severity_error: "Błąd",
    log_type: "Typ dziennika",
    pool_choice: "Wybór puli",
    max_child: "Maks. procesów potomnych",
    max_req: "Maks. żądań",
    min_spare: "min spare",
    max_spare: "max spare",
    max_backlog: "max backlog",
    configured_detected: "skonfigurowane + wykryte",
    total_processes: "procesy łącznie",
    state_r: "stan R",
    state_s: "stan S",
    pending_connections: "oczekujące połączenia",
    sum_rss: "suma RSS workerów",
    global_directives: "Globalne dyrektywy",
    footer_tagline: "odczytuje lokalną tabelę procesów, bez dostępu do sieci.",
    requests: "Żądania/s",
    total_requests: "Żądania łącznie",
    copy: "Kopiuj",
    copied: "Skopiowano",
    min: "min",
    max: "maks",
    avg: "śr.",
    axis_x: "czas",
    axis_y: "wartość",
    collection_error: "Błąd zbierania:",
    cannot_reach: "Nie można połączyć się z fpm-monitor:",
    refresh: "odświeżanie",
    service: "Usługa",
    svc_start: "Uruchom",
    svc_stop: "Zatrzymaj",
    svc_restart: "Uruchom ponownie",
    svc_reload: "Przeładuj",
    svc_stopped: "zatrzymana",
    svc_command: "polecenie",
    svc_none: "Bez usługi",
    svc_confirm: "{} usługę {}?",
    svc_failed: "Akcja nie powiodła się:",
    svc_done: "Gotowe:",
    svc_control_off: "Akcje usług są wyłączone: uruchom fpm-monitor z --control",
    st_r: "działa",
    st_s: "śpi (bezczynny lub czeka)",
    st_d: "oczekiwanie nieprzerywalne (dyskowe we/wy)",
    st_z: "zombie",
    st_t: "wstrzymany",
    worker: "Worker",
    back: "Wstecz",
    w_state: "Stan",
    w_uptime: "Czas działania",
    w_activity: "Bieżąca aktywność",
    w_open_files: "Otwarte pliki",
    w_slow_trace: "Ostatni wolny ślad",
    w_gone: "Ten worker już nie istnieje.",
    w_limited:
        "Widok ograniczony: uruchom fpm-monitor jako root, aby zobaczyć, na co czeka worker.",
    search: "Szukaj",
    http_status: "Kod HTTP",
    lines_shown: "{} / {} wierszy",
    fullscreen: "Pełny ekran",
    exit_fullscreen: "Zamknij pełny ekran",
    open_popup: "Otwórz w oknie",
    move_graph: "Przenieś (przeciągnij lub użyj strzałek)",
};

pub(super) const USAGE: &str = "\
fpm-monitor — monitor pul PHP-FPM (port fpm-monitor.c w Rust)

Użycie: fpm-monitor [OPCJE]

Opcje:
  -c, --config <ŚCIEŻKA> plik php-fpm.conf lub katalog pul do analizy
  -v, --verbose          pokaż szczegóły każdego procesu (pid, stan, RSS)
      --color            wymuś kolory
      --no-color         wyłącz kolory
  -t, --tui              interaktywny pulpit (jak Ember) — zakładki
                         monitorowanie, wykresy, dzienniki i konfiguracje
                         (podzakładki za pomocą ← →). Wyjście: q / Ctrl-C
      --interval <SEK>   interwał odświeżania TUI (domyślnie 1)
      --lang <JĘZYK>     język interfejsu: en (US), fr, zh, ar, es, it, ja, de,
                         ru, hi, id, ko, no, sv, fi, da, el, tr, pl, uk, th, vi
      --mock             pokaż dane demonstracyjne (test lokalny)
      --watch            uruchom interfejs webowy zamiast widoku CLI
      --port <PORT>      port interfejsu webowego (domyślnie 8471)
      --control          zezwól na akcje usług (start, stop, restart, reload) z interfejsu webowego
  -h, --help             pokaż tę pomoc
  -V, --version          Show the version

Wykrywanie jest automatyczne (typowe lokalizacje + dyrektywa include).
";
