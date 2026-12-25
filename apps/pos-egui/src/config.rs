//! GUI config persistence (`~/.config/rust-pos-egui/config.toml`:
//! nav, theme, tint MCP commands). Extracted verbatim from
//! main.rs in slice 12 (modular split step 1, see
//! ../MODULAR-SPLIT.md); no behaviour change.

// ---------- nav orientation config (persisted, plain file) ----------
pub(crate) fn config_path() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(base)
        .join("rust-pos-egui")
        .join("config.toml")
}
/// Read one `key = "value"` line from the GUI config file
/// (nav/theme/MCP commands all live there; slice 12 makes the
/// MCP commands GUI-editable in Settings -> Tint MCP).
pub(crate) fn config_get_at(path: &std::path::Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim();
        let v = rest.trim_matches('"').to_string();
        if v.is_empty() {
            None
        } else {
            Some(v)
        }
    })
}
pub(crate) fn config_get(key: &str) -> Option<String> {
    config_get_at(&config_path(), key)
}
/// Set (or clear, with `None`) one config key, preserving every
/// other line (nav, theme, the other MCP command).
pub(crate) fn config_set_at(
    path: &std::path::Path,
    key: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            !(l.starts_with(key) && l[key.len()..].trim_start().starts_with('='))
        })
        .map(|l| l.to_string())
        .collect();
    if let Some(v) = value {
        let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
        lines.push(format!("{key} = \"{escaped}\""));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("config dir: {e}"))?;
    }
    std::fs::write(path, lines.join("\n") + "\n").map_err(|e| format!("config write: {e}"))
}
pub(crate) fn config_set(key: &str, value: Option<&str>) -> Result<(), String> {
    config_set_at(&config_path(), key, value)
}
pub(crate) fn load_nav_top() -> bool {
    // --nav top|left overrides for one run (screenshots); not persisted.
    let args: Vec<String> = std::env::args().collect();
    for w in args.windows(2) {
        if w[0] == "--nav" {
            return w[1] == "top";
        }
    }
    std::fs::read_to_string(config_path())
        .map(|t| t.lines().any(|l| l.trim() == "nav = \"top\""))
        .unwrap_or(false)
}
pub(crate) fn save_nav_top(top: bool) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| !l.trim_start().starts_with("nav ="))
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("nav = \"{}\"", if top { "top" } else { "left" }));
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}
