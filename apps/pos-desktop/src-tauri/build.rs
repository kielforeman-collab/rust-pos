//! Tauri build script. Also forces icon files world-readable (644)
//! before bundling: generated icons were mode 660 and the bundler
//! preserved that into the RPM (640 root:root), so GNOME showed a
//! blank icon for the user (Dec 24). Fix at build time, every build.

fn fix_icon_modes() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(entries) = std::fs::read_dir("icons") {
            for e in entries.flatten() {
                let _ = std::fs::set_permissions(
                    e.path(),
                    std::fs::Permissions::from_mode(0o644),
                );
            }
        }
    }
}

#[cfg(feature = "tauri-shell")]
fn main() {
    fix_icon_modes();
    tauri_build::build();
}

#[cfg(not(feature = "tauri-shell"))]
fn main() {
    fix_icon_modes();
}
