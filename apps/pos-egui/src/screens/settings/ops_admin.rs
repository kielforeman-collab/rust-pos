//! Settings tab 6: Backups, audit log, sync/email status, and SMTP settings.

use super::need_signin;
use crate::*;

/// Canonical SMTP TLS mode (`off` | `starttls` | `tls`), accepting
/// the aliases the backend/rp-mail use. `None` = unsupported.
pub(crate) fn canonical_smtp_tls(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_lowercase().as_str() {
        "off" | "none" | "plain" => Some("off"),
        "starttls" | "start-tls" => Some("starttls"),
        "tls" | "ssl" | "implicit" | "implicit-tls" => Some("tls"),
        _ => None,
    }
}

/// Validate SMTP fields and build the `POST /admin/smtp-settings`
/// body. Password is write-only: blank is sent as "" meaning
/// keep the saved password (per contract); it is never echoed
/// into errors or status text. All-blank host/from/username
/// means unconfigure (nulls), which the edge may accept or
/// refuse — its answer is reported honestly.
#[allow(clippy::too_many_arguments)]
pub(crate) fn smtp_post_body(
    host: &str,
    port: &str,
    tls: &str,
    username: &str,
    password: &str,
    from: &str,
    password_set: bool,
) -> Result<serde_json::Value, String> {
    let host = host.trim();
    let from = from.trim();
    let username = username.trim();
    let tls = canonical_smtp_tls(tls)
        .ok_or_else(|| "TLS mode must be Off, STARTTLS, or TLS.".to_string())?;
    if host.chars().any(|c| c.is_whitespace()) || host.contains("://") || host.contains('/') {
        return Err("SMTP host must be a hostname only (no scheme, path, or spaces).".into());
    }
    if !from.is_empty()
        && (from.chars().any(|c| c.is_whitespace())
            || from.matches('@').count() != 1
            || from.starts_with('@')
            || from.ends_with('@'))
    {
        return Err("From address must look like name@example.com.".into());
    }
    let port_value = if port.trim().is_empty() {
        serde_json::Value::Null
    } else {
        match port.trim().parse::<u32>() {
            Ok(n) if (1..=65535).contains(&n) => serde_json::json!(n),
            _ => return Err("SMTP port must be a number from 1 to 65535, or blank.".into()),
        }
    };
    let configuring = !host.is_empty() || !from.is_empty() || !username.is_empty();
    if configuring && (host.is_empty() || from.is_empty()) {
        return Err("SMTP needs both a host and a from address (or clear both).".into());
    }
    if !username.is_empty() && password.is_empty() && !password_set {
        return Err("SMTP username needs a password (none saved yet).".into());
    }
    if username.is_empty() && !password.is_empty() {
        return Err("Enter the SMTP username for that password, or clear the password.".into());
    }
    let opt = |t: &str| {
        if t.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(t)
        }
    };
    Ok(serde_json::json!({
        "host": opt(host),
        // Unconfiguring (all blank) must also drop a leftover port,
        // else the edge refuses "host required when port is set".
        "port": if configuring { port_value } else { serde_json::Value::Null },
        "tls": tls,
        "username": opt(username),
        "password": password,
        // Clearing the username (or everything) must also clear
        // the saved credential, else the edge refuses the
        // username/password mismatch / kept password.
        "clear_password": username.is_empty(),
        "from_address": opt(from),
    }))
}

impl App {
    pub(super) fn settings_tab_ops_admin(
        &mut self,
        ui: &mut egui::Ui,
        theme: Theme,
        signed_in: bool,
    ) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(560.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Backups")
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        if ui.button("Load backups").clicked() {
                            self.fetch_backups();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Back up now").color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.backup_now();
                        }
                    });
                    need_signin(theme, signed_in, ui, "Backups (Admin only)");
                    if !self.backups_dir.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("Folder: {}", self.backups_dir))
                                .size(15.0)
                                .color(theme.muted),
                        );
                    }
                    if !self.pending_restore.is_empty() {
                        ui.label(
                            egui::RichText::new(&self.pending_restore)
                                .size(15.0)
                                .color(theme.amber_text),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .show(ui, |ui| {
                            if self.backups.is_empty() {
                                ui.label(
                                    egui::RichText::new("No backups loaded.")
                                        .size(15.0)
                                        .color(theme.muted),
                                );
                            }
                            let mut restore = None;
                            for b in &self.backups {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {} · {} KB",
                                            b.name,
                                            b.created,
                                            b.size_bytes / 1024
                                        ))
                                        .size(15.0),
                                    );
                                    if ui.button("Restore…").clicked() {
                                        restore = Some(b.name.clone());
                                    }
                                });
                            }
                            if let Some(name) = restore {
                                self.restore_confirm = Some(name);
                            }
                        });
                    ui.label(
                        egui::RichText::new(
                            "Restore is staged and applies on the next restart — \
                                     never swapped live under the running database.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Sync & HQ / Email")
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        if ui.button("Refresh status").clicked() {
                            self.fetch_sync_email();
                        }
                    });
                    ui.label(
                        egui::RichText::new(if self.sync_line.is_empty() {
                            "Sync: not loaded yet."
                        } else {
                            &self.sync_line
                        })
                        .size(15.0),
                    );
                    ui.label(
                        egui::RichText::new(if self.email_line.is_empty() {
                            "Email: not loaded yet."
                        } else {
                            &self.email_line
                        })
                        .size(15.0),
                    );
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 580.0).max(340.0));
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Email / SMTP settings")
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        if ui.button("Load SMTP").clicked() {
                            self.fetch_smtp_settings();
                        }
                        ui.label(
                            egui::RichText::new(if self.smtp_configured {
                                "Configured"
                            } else {
                                "Not configured — mail queues, not sent"
                            })
                            .size(15.0)
                            .color(if self.smtp_configured {
                                theme.accent_dark
                            } else {
                                theme.amber_text
                            }),
                        );
                    });
                    need_signin(theme, signed_in, ui, "SMTP settings (Manager/Admin)");
                    // Tab order: host, port, TLS, username,
                    // password, from, then Save.
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String, hint: &str| {
                        ui.horizontal(|ui| {
                            ui.add_sized([150.0, 32.0], egui::Label::new(label));
                            ui.add_sized(
                                [330.0, 32.0],
                                egui::TextEdit::singleline(buf).hint_text(hint),
                            );
                        });
                    };
                    field(ui, "SMTP host", &mut self.smtp_host, "mail.example.com");
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 32.0], egui::Label::new("Port"));
                        ui.add_sized(
                            [90.0, 32.0],
                            egui::TextEdit::singleline(&mut self.smtp_port).hint_text("587"),
                        );
                        ui.label("TLS");
                        for (value, label) in
                            [("off", "Off"), ("starttls", "STARTTLS"), ("tls", "TLS")]
                        {
                            if ui.selectable_label(self.smtp_tls == value, label).clicked() {
                                self.smtp_tls = value.to_string();
                            }
                        }
                    });
                    field(
                        ui,
                        "Username",
                        &mut self.smtp_username,
                        "blank = no auth (clears saved password)",
                    );
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 32.0], egui::Label::new("Password"));
                        ui.add_sized(
                            [330.0, 32.0],
                            egui::TextEdit::singleline(&mut self.smtp_password)
                                .password(true)
                                .hint_text(if self.smtp_password_set {
                                    "saved — blank = keep current"
                                } else {
                                    "not saved yet"
                                }),
                        );
                    });
                    field(ui, "From address", &mut self.smtp_from, "store@example.com");
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Save SMTP settings")
                                        .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.save_smtp_settings();
                        }
                        if !self.smtp_status.is_empty() {
                            ui.label(egui::RichText::new(&self.smtp_status).size(15.0));
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "Password is write-only: masked, never shown back or logged; \
                                     blank keeps the saved one. WARNING: a saved password is \
                                     stored plaintext in the store database, so backups contain \
                                     it — treat backups as credential-bearing, or clear these \
                                     settings and use RP_SMTP_* environment variables. Queued \
                                     mail is not sent yet — saving settings does not mark \
                                     anything sent; the sent-log status (left) is the truth.",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
                ui.add_space(10.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Audit log (recent)")
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        if ui.button("Load audit log").clicked() {
                            self.fetch_audit();
                        }
                    });
                    need_signin(theme, signed_in, ui, "Audit log (Admin only)");
                    egui::ScrollArea::vertical()
                        .max_height(170.0)
                        .show(ui, |ui| {
                            if self.audit_lines.is_empty() {
                                ui.label(
                                    egui::RichText::new("No audit entries loaded.")
                                        .size(15.0)
                                        .color(theme.muted),
                                );
                            }
                            for line in &self.audit_lines {
                                ui.label(egui::RichText::new(line).size(15.0));
                            }
                        });
                });
            });
        });
        // Restore confirm dialog.
        if let Some(name) = self.restore_confirm.clone() {
            if modal_escape_pressed(ui.ctx()) {
                self.restore_confirm = None;
            } else {
                let mut open = true;
                let resp = egui::Window::new("Restore backup?")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label(format!(
                            "Stage {name} to replace the database on the next restart? \
                                     The running database is untouched until then. \
                                     Take a fresh backup first if unsure."
                        ));
                        ui.horizontal(|ui| {
                            // Destructive/restart-affecting: Tab to
                            // the button and press Enter/Space.
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Stage restore").color(theme.on_accent),
                                    )
                                    .fill(theme.error),
                                )
                                .clicked()
                            {
                                self.restore_confirm = None;
                                self.stage_restore(&name);
                            }
                            if ui.button("Cancel").clicked() {
                                self.restore_confirm = None;
                            }
                        });
                    });
                lock_modal_layer(ui.ctx(), resp);
                if !open {
                    self.restore_confirm = None;
                }
            }
        }
    }

    pub(crate) fn fetch_backups(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading backups") else {
            return;
        };
        match http_get(&base, "/admin/backups", Some(&tok)) {
            Ok((200, v)) => {
                self.backups_dir = v["backups_dir"].as_str().unwrap_or("").to_string();
                self.pending_restore = match v["pending_restore"].as_object() {
                    Some(p) => format!(
                        "Restore staged: {} (staged {}) — applies on next restart.",
                        p["backup_name"].as_str().unwrap_or("?"),
                        p["staged_at"].as_str().unwrap_or("?")
                    ),
                    None => String::new(),
                };
                self.backups = v["backups"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|b| BackupRow {
                                name: b["file_name"].as_str().unwrap_or("").to_string(),
                                created: b["created_at"].as_str().unwrap_or("").to_string(),
                                size_bytes: b["size_bytes"].as_u64().unwrap_or(0),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let replica = match v["replication"].as_object() {
                    Some(r) => format!(
                        " Off-machine replication last attempt: {}.",
                        r["last_attempt_at"].as_str().unwrap_or("never")
                    ),
                    None => " No off-machine replication configured/recorded.".to_string(),
                };
                self.status_msg = Some((
                    false,
                    format!("{} backups listed.{replica}", self.backups.len()),
                ));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Backups: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn backup_now(&mut self) {
        let Some((base, tok)) = self.edge_auth("Backing up") else {
            return;
        };
        match http_post(&base, "/admin/backups", &serde_json::json!({}), Some(&tok)) {
            Ok((201, v)) | Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Backup taken: {} ({} KB).",
                        v["file_name"].as_str().unwrap_or("?"),
                        v["size_bytes"].as_u64().unwrap_or(0) / 1024
                    ),
                ));
                self.fetch_backups();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Backup: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn stage_restore(&mut self, name: &str) {
        let Some((base, tok)) = self.edge_auth("Restoring a backup") else {
            return;
        };
        match http_post(
            &base,
            &format!("/admin/backups/{name}/restore"),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((202, v)) | Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Restore staged: {} — restart the POS to apply it. Live database untouched until then.",
                        v["backup_name"].as_str().unwrap_or(name)
                    ),
                ));
                self.fetch_backups();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Restore: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn fetch_audit(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading the audit log") else {
            return;
        };
        match http_get(&base, "/admin/audit-logs?limit=50", Some(&tok)) {
            Ok((200, v)) => {
                self.audit_lines = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                format!(
                                    "{} · {} · {} {} · by {}{}",
                                    e["created_at"]
                                        .as_str()
                                        .unwrap_or("")
                                        .chars()
                                        .take(16)
                                        .collect::<String>(),
                                    e["action"].as_str().unwrap_or("?"),
                                    e["entity_type"].as_str().unwrap_or(""),
                                    e["entity_id"].as_str().unwrap_or(""),
                                    e["actor_name"]
                                        .as_str()
                                        .or_else(|| e["actor_email"].as_str())
                                        .unwrap_or("?"),
                                    e["reason_code"]
                                        .as_str()
                                        .map(|r| format!(" · {r}"))
                                        .unwrap_or_default()
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if self.audit_lines.is_empty() {
                    self.audit_lines = vec!["(no audit entries yet)".into()];
                }
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Audit: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    /// Apply a `/admin/smtp-settings` response. The password is
    /// never in the response (only `password_set`); the local
    /// password field is always cleared here.
    pub(crate) fn apply_smtp_response(&mut self, v: &serde_json::Value) {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        self.smtp_host = text("host");
        self.smtp_port = match &v["port"] {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(t) => t.clone(),
            _ => String::new(),
        };
        self.smtp_tls = canonical_smtp_tls(&text("tls"))
            .unwrap_or("starttls")
            .to_string();
        self.smtp_username = text("username");
        self.smtp_from = text("from_address");
        self.smtp_password.clear();
        self.smtp_password_set = v["password_set"].as_bool().unwrap_or(false);
        self.smtp_configured = v["configured"]
            .as_bool()
            .unwrap_or(!self.smtp_host.is_empty() && !self.smtp_from.is_empty());
        self.smtp_status = if self.smtp_configured {
            format!(
                "Configured: {}:{} ({}) from {}.",
                self.smtp_host,
                if self.smtp_port.is_empty() {
                    "default port"
                } else {
                    &self.smtp_port
                },
                self.smtp_tls,
                self.smtp_from
            )
        } else {
            "Not configured — email queues, not sent.".into()
        };
    }

    pub(crate) fn fetch_smtp_settings(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading SMTP settings") else {
            return;
        };
        match http_get(&base, "/admin/smtp-settings", Some(&tok)) {
            Ok((200, v)) => {
                self.apply_smtp_response(&v);
                self.status_msg = Some((false, format!("SMTP: {}", self.smtp_status)));
            }
            Ok((st, v)) => {
                self.smtp_status = format!("Load failed: {}", plain_edge_error(st, &v));
                self.status_msg = Some((true, format!("SMTP: {}", self.smtp_status)));
            }
            Err(e) => {
                self.smtp_status = format!("Load failed: {e}");
                self.status_msg = Some((true, e));
            }
        }
    }

    pub(crate) fn save_smtp_settings(&mut self) {
        let body = match smtp_post_body(
            &self.smtp_host,
            &self.smtp_port,
            &self.smtp_tls,
            &self.smtp_username,
            &self.smtp_password,
            &self.smtp_from,
            self.smtp_password_set,
        ) {
            Ok(b) => b,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let Some((base, tok)) = self.edge_auth("Saving SMTP settings") else {
            return;
        };
        match http_post(&base, "/admin/smtp-settings", &body, Some(&tok)) {
            Ok((200, v)) | Ok((201, v)) => {
                if v.get("host").is_some() || v.get("configured").is_some() {
                    self.apply_smtp_response(&v);
                } else {
                    self.smtp_password.clear();
                    self.fetch_smtp_settings();
                }
                self.status_msg = Some((
                    false,
                    format!(
                        "SMTP settings saved. {} Queued mail stays queued until the edge sends it.",
                        self.smtp_status
                    ),
                ));
                self.fetch_sync_email();
            }
            Ok((st, v)) => {
                // Keep the typed password (masked) for a retry;
                // never put it in the status text.
                self.status_msg =
                    Some((true, format!("SMTP settings: {}", plain_edge_error(st, &v))));
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn fetch_sync_email(&mut self) {
        let Some((base, tok)) = self.edge_auth("Sync/email status") else {
            return;
        };
        self.sync_line = match http_get(&base, "/pos/sync/state", Some(&tok)) {
            Ok((200, v)) => format!(
                "Sync & HQ: {} pending, {} dead-letter, last synced {}.",
                v["pending_count"],
                v["dead_letter_count"],
                v["last_synced_at"].as_str().unwrap_or("never")
            ),
            Ok((st, v)) => format!("Sync & HQ: {}", plain_edge_error(st, &v)),
            Err(e) => format!("Sync & HQ: {e}"),
        };
        self.email_line = match http_get(&base, "/pos/email/log?limit=5", Some(&tok)) {
            Ok((200, v)) => {
                let rows = v.as_array().cloned().unwrap_or_default();
                match rows.first() {
                    Some(r) => format!(
                        "Email: {} recent in sent log; latest {} to {} ({}). Queued = not sent yet; SMTP editor is on this tab.",
                        rows.len(),
                        r["status"].as_str().unwrap_or("?"),
                        r["recipient"].as_str().unwrap_or("?"),
                        r["subject"].as_str().unwrap_or("")
                    ),
                    None => "Email: sent log empty. Queued = not sent yet; SMTP editor is on this tab.".into(),
                }
            }
            Ok((st, v)) => format!("Email: {}", plain_edge_error(st, &v)),
            Err(e) => format!("Email: {e}"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smtp_body_blank_password_keeps_and_validates() {
        let body = smtp_post_body(
            "mail.example.com",
            "587",
            "STARTTLS",
            "store@example.com",
            "",
            "store@example.com",
            true,
        )
        .expect("valid smtp");
        assert_eq!(body["password"], "");
        assert_eq!(body["tls"], "starttls");
        assert_eq!(body["port"], 587);
        // Username with no saved/typed password is refused.
        assert!(smtp_post_body("h.example.com", "", "tls", "u", "", "a@b.co", false).is_err());
        // Host/from must come together; bad port/host/from refused.
        assert!(smtp_post_body("h.example.com", "", "tls", "", "", "", false).is_err());
        assert!(
            smtp_post_body("https://h.example.com", "", "tls", "", "", "a@b.co", false).is_err()
        );
        assert!(smtp_post_body("h.example.com", "99999", "tls", "", "", "a@b.co", false).is_err());
        assert!(smtp_post_body("h.example.com", "", "tls", "", "", "no-at", false).is_err());
        // Unconfigure drops a leftover port + clears the password.
        let cleared = smtp_post_body("", "587", "starttls", "", "", "", true).expect("clear smtp");
        assert!(cleared["host"].is_null() && cleared["port"].is_null());
        assert_eq!(cleared["clear_password"], true);
        assert_eq!(canonical_smtp_tls("ssl"), Some("tls"));
        assert_eq!(canonical_smtp_tls("bogus"), None);
    }
}
