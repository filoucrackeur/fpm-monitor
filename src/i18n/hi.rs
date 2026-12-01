use super::Labels;

pub(super) const LABELS: &Labels = &Labels {
    tab_monitoring: "निगरानी",
    tab_graphs: "ग्राफ़",
    tab_logs: "लॉग",
    tab_configs: "कॉन्फ़िगरेशन",
    pools: "पूल",
    workers: "वर्कर",
    running: "चालू",
    idle: "निष्क्रिय",
    backlog: "बैकलॉग",
    mem: "मेम",
    master: "मास्टर",
    help: "q बाहर · Tab अगला टैब · 1-4 टैब · ← → उप-टैब · ↑ ↓ निगरानी",
    no_pool: "कोई पूल नहीं मिला।",
    last_measurements: "पिछले {} माप",
    g_running: "चालू",
    g_workers: "वर्कर",
    g_idle: "निष्क्रिय",
    g_backlog: "बैकलॉग",
    log_php: "PHP लॉग",
    slow_queries: "धीमी क्वेरी",
    access: "एक्सेस",
    no_entries: "(कोई प्रविष्टि नहीं)",
    older_lines: "+{} पुरानी पंक्तियाँ",
    more_workers: "+{} और",
    pool_configs: "पूल कॉन्फ़िगरेशन",
    no_config: "कोई कॉन्फ़िगरेशन नहीं मिला।",
    unknown_pool: "अज्ञात पूल।",
    no_directives: "(कोई निर्देश नहीं पढ़ा गया)",
    master_pid: "मास्टर PID",
    legend: "संकेत:",
    leg_red: "लाल = संतृप्ति/बैकलॉग",
    leg_green: "हरा = स्वस्थ/निष्क्रिय",
    leg_white: "सफ़ेद = तटस्थ/ondemand",
    leg_blue: "नीला = सक्रिय/static",
    read_proc: "/proc पढ़ने में असमर्थ (Linux आवश्यक): {}",
    unknown_option: "अज्ञात विकल्प: {}",
    run_help: "--help के साथ चलाएँ",
    invalid_port: "अमान्य पोर्ट: {} (1-65535 अपेक्षित)",
    web_serving: "वेब UI http://127.0.0.1:{} पर सुन रहा है (Ctrl-C से बाहर)",
    web_error: "वेब UI शुरू नहीं हो सका: {}",
    skip_content: "सामग्री पर जाएँ",
    menu: "मेन्यू",
    language: "भाषा",
    web_dashboard: "वेब डैशबोर्ड",
    theme_dark: "गहरा मोड",
    theme_light: "हल्का मोड",
    connecting: "कनेक्ट हो रहा है…",
    disconnected: "डिस्कनेक्टेड",
    mock_data: "नमूना डेटा",
    live: "लाइव",
    updated: "अपडेट किया गया",
    pool: "पूल",
    type_label: "प्रकार",
    listen_unix: "Unix सॉकेट",
    listen_tcp: "TCP नेटवर्क",
    severity_other: "अन्य",
    severity: "गंभीरता",
    severity_notice: "सूचना",
    severity_warning: "चेतावनी",
    severity_error: "त्रुटि",
    log_type: "लॉग प्रकार",
    pool_choice: "पूल चयन",
    max_child: "अधिकतम चाइल्ड",
    max_req: "अधिकतम अनुरोध",
    min_spare: "min spare",
    max_spare: "max spare",
    max_backlog: "max backlog",
    configured_detected: "कॉन्फ़िगर + पहचाने गए",
    total_processes: "कुल प्रोसेस",
    state_r: "स्थिति R",
    state_s: "स्थिति S",
    pending_connections: "लंबित कनेक्शन",
    sum_rss: "वर्कर RSS का योग",
    global_directives: "वैश्विक निर्देश",
    footer_tagline: "स्थानीय प्रोसेस तालिका पढ़ता है, कोई नेटवर्क एक्सेस नहीं।",
    requests: "अनुरोध/से",
    total_requests: "कुल अनुरोध",
    copy: "कॉपी करें",
    copied: "कॉपी हो गया",
    min: "न्यूनतम",
    max: "अधिकतम",
    avg: "औसत",
    axis_x: "समय",
    axis_y: "मान",
    collection_error: "संग्रह त्रुटि:",
    cannot_reach: "fpm-monitor तक नहीं पहुँच सका:",
    refresh: "रिफ़्रेश",
    service: "सेवा",
    svc_start: "शुरू करें",
    svc_stop: "रोकें",
    svc_restart: "पुनः आरंभ करें",
    svc_reload: "रीलोड करें",
    svc_stopped: "रुकी हुई",
    svc_command: "कमांड",
    svc_none: "कोई सेवा नहीं",
    svc_confirm: "सेवा {1}: {0}?",
    svc_failed: "कार्रवाई विफल:",
    svc_done: "पूर्ण:",
    svc_control_off: "सेवा कार्रवाइयाँ अक्षम हैं: fpm-monitor को --control के साथ शुरू करें",
    st_r: "चल रहा है",
    st_s: "सो रहा है (निष्क्रिय या प्रतीक्षा में)",
    st_d: "अबाधित प्रतीक्षा (डिस्क I/O)",
    st_z: "ज़ॉम्बी",
    st_t: "रुका हुआ",
    worker: "Worker",
    back: "वापस",
    w_state: "स्थिति",
    w_uptime: "चालू अवधि",
    w_activity: "वर्तमान गतिविधि",
    w_open_files: "खुली फ़ाइलें",
    w_slow_trace: "अंतिम धीमा ट्रेस",
    w_gone: "यह worker अब मौजूद नहीं है।",
    w_limited:
        "सीमित दृश्य: worker किसकी प्रतीक्षा कर रहा है यह देखने के लिए fpm-monitor को root के रूप में चलाएँ।",
    search: "खोजें",
    http_status: "HTTP स्थिति",
    lines_shown: "{} / {} पंक्तियाँ",
    fullscreen: "पूर्ण स्क्रीन",
    exit_fullscreen: "पूर्ण स्क्रीन से बाहर निकलें",
    open_popup: "विंडो में खोलें",
    move_graph: "स्थानांतरित करें (खींचें या तीर कुंजियाँ)",
};

pub(super) const USAGE: &str = "\
fpm-monitor — PHP-FPM पूल मॉनिटर (fpm-monitor.c का Rust पोर्ट)

उपयोग: fpm-monitor [विकल्प]

विकल्प:
  -c, --config <पथ>    विश्लेषण के लिए php-fpm.conf फ़ाइल या पूल निर्देशिका
  -v, --verbose          प्रत्येक वर्कर का विवरण दिखाएँ (pid, स्थिति, RSS)
      --color            रंग बाध्य करें
      --no-color         रंग अक्षम करें
  -t, --tui              इंटरैक्टिव डैशबोर्ड (Ember जैसा) — टैब
                         निगरानी, ग्राफ़, लॉग और कॉन्फ़िगरेशन (उप-टैब
                         ← → से नेविगेट करें)। बाहर: q / Ctrl-C
      --interval <सेकंड>   TUI रीफ़्रेश अंतराल (डिफ़ॉल्ट 1)
      --lang <भाषा>      UI भाषा: en (US), fr, zh, ar, es, it, ja, de,
                         ru, hi, id, ko, no, sv, fi, da, el, tr, pl, uk, th, vi
      --mock             डेमो डेटा दिखाएँ (स्थानीय परीक्षण)
      --watch            CLI दृश्य के बजाय वेब UI शुरू करें
      --port <PORT>      वेब UI पोर्ट (डिफ़ॉल्ट 8471)
      --control          वेब UI से सेवा कार्रवाइयों (start, stop, restart, reload) की अनुमति दें
  -h, --help             यह सहायता दिखाएँ
  -V, --version          Show the version

पहचान स्वचालित है (सामान्य स्थान + include निर्देश)।
";
