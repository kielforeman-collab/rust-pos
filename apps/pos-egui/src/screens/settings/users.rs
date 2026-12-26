//! Settings tab 2: Users, roles, PINs, and session revocation.

use super::need_signin;
use crate::*;

impl App {
    pub(super) fn settings_tab_users(&mut self, ui: &mut egui::Ui, theme: Theme, signed_in: bool) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(560.0);
                card(theme, ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Users & roles")
                                .strong()
                                .color(theme.accent)
                                .size(17.0),
                        );
                        if ui.button("Load users").clicked() {
                            self.fetch_users();
                        }
                        if ui.button("+ New user").clicked() {
                            self.user_sel = None;
                            self.uf_email.clear();
                            self.uf_name.clear();
                            self.uf_role = 0;
                            self.uf_active = true;
                            self.uf_password.clear();
                            self.uf_pin.clear();
                        }
                    });
                    need_signin(theme, signed_in, ui, "User management (Admin only)");
                    egui::ScrollArea::vertical()
                        .max_height(430.0)
                        .show(ui, |ui| {
                            if self.admin_users.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "No users loaded. Password/PIN hashes are never shown.",
                                    )
                                    .size(15.0)
                                    .color(theme.muted),
                                );
                            }
                            let mut pick = None;
                            for (i, u) in self.admin_users.iter().enumerate() {
                                let label = format!(
                                    "{} — {} · {}{}{}",
                                    u.name,
                                    u.email,
                                    u.role,
                                    if u.active { "" } else { " · INACTIVE" },
                                    match (u.has_password, u.has_pin) {
                                        (true, true) => " · password+PIN",
                                        (true, false) => " · password",
                                        (false, true) => " · PIN set",
                                        (false, false) => "",
                                    }
                                );
                                if ui
                                    .selectable_label(self.user_sel == Some(i), label)
                                    .clicked()
                                {
                                    pick = Some(i);
                                }
                            }
                            if let Some(i) = pick {
                                self.select_user(i);
                            }
                        });
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 580.0).max(340.0));
                card(theme, ui, |ui| {
                    ui.label(
                        egui::RichText::new(if self.user_sel.is_some() {
                            "Edit user"
                        } else {
                            "New user"
                        })
                        .strong()
                        .color(theme.accent)
                        .size(17.0),
                    );
                    let field = |ui: &mut egui::Ui, label: &str, buf: &mut String| {
                        ui.horizontal(|ui| {
                            ui.add_sized([130.0, 34.0], egui::Label::new(label));
                            ui.add_sized([300.0, 34.0], egui::TextEdit::singleline(buf));
                        });
                    };
                    field(ui, "Name", &mut self.uf_name);
                    if self.user_sel.is_none() {
                        field(ui, "Email", &mut self.uf_email);
                    } else {
                        ui.label(format!("Email: {}", self.uf_email));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Role");
                        for (i, r) in USER_ROLES.iter().enumerate() {
                            if ui.selectable_label(self.uf_role == i, *r).clicked() {
                                self.uf_role = i;
                            }
                        }
                    });
                    ui.checkbox(&mut self.uf_active, "Active");
                    ui.horizontal(|ui| {
                        ui.add_sized([130.0, 34.0], egui::Label::new("Password"));
                        ui.add_sized(
                            [300.0, 34.0],
                            egui::TextEdit::singleline(&mut self.uf_password)
                                .password(true)
                                .hint_text(if self.user_sel.is_some() {
                                    "blank = keep current"
                                } else {
                                    "at least 8 characters"
                                }),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized([130.0, 34.0], egui::Label::new("Counter PIN"));
                        ui.add_sized(
                            [300.0, 34.0],
                            egui::TextEdit::singleline(&mut self.uf_pin)
                                .password(true)
                                .hint_text("blank = keep / none"),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if self.user_sel.is_some() {
                                        "Save user"
                                    } else {
                                        "Create user"
                                    })
                                    .color(theme.on_accent),
                                )
                                .fill(theme.accent),
                            )
                            .clicked()
                        {
                            self.save_user();
                        }
                        if self.user_sel.is_some() {
                            if ui
                                .button(if self.uf_active {
                                    "Deactivate"
                                } else {
                                    "Reactivate"
                                })
                                .clicked()
                            {
                                self.uf_active = !self.uf_active;
                                self.save_user();
                            }
                            if ui.button("Revoke sessions").clicked() {
                                self.revoke_user_sessions();
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "New users need a password or a counter PIN. You cannot \
                                     deactivate or demote your own Admin account (edge enforces).",
                        )
                        .size(15.0)
                        .color(theme.muted),
                    );
                });
            });
        });
    }

    pub(crate) fn select_user(&mut self, i: usize) {
        if let Some(u) = self.admin_users.get(i).cloned() {
            self.user_sel = Some(i);
            self.uf_email = u.email;
            self.uf_name = u.name;
            self.uf_role = USER_ROLES.iter().position(|r| *r == u.role).unwrap_or(0);
            self.uf_active = u.active;
            self.uf_password.clear();
            self.uf_pin.clear();
        }
    }

    pub(crate) fn fetch_users(&mut self) {
        let Some((base, tok)) = self.edge_auth("Loading users") else {
            return;
        };
        match http_get(&base, "/admin/users", Some(&tok)) {
            Ok((200, v)) => {
                self.admin_users = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|u| AdminUserRow {
                                id: u["id"].as_str().unwrap_or("").to_string(),
                                email: u["email"].as_str().unwrap_or("").to_string(),
                                name: u["display_name"].as_str().unwrap_or("").to_string(),
                                role: u["role"].as_str().unwrap_or("").to_string(),
                                active: u["active"].as_bool().unwrap_or(false),
                                has_password: u["has_password"].as_bool().unwrap_or(false),
                                has_pin: u["has_pin"].as_bool().unwrap_or(false),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.status_msg = Some((
                    false,
                    format!("{} users loaded (Admin).", self.admin_users.len()),
                ));
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Users: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn save_user(&mut self) {
        let Some((base, tok)) = self.edge_auth("Saving a user") else {
            return;
        };
        let role = USER_ROLES[self.uf_role.min(USER_ROLES.len() - 1)];
        let (path, body) = match self.user_sel.and_then(|i| self.admin_users.get(i)) {
            Some(u) => {
                let mut body = serde_json::json!({
                    "display_name": self.uf_name.trim(),
                    "role": role,
                    "active": self.uf_active,
                });
                if !self.uf_password.is_empty() {
                    body["password"] = serde_json::json!(self.uf_password);
                }
                if !self.uf_pin.trim().is_empty() {
                    body["pin"] = serde_json::json!(self.uf_pin.trim());
                }
                (format!("/admin/users/{}", u.id), body)
            }
            None => {
                if self.uf_email.trim().is_empty() {
                    self.status_msg = Some((true, "New user needs an email.".into()));
                    return;
                }
                if self.uf_password.is_empty() && self.uf_pin.trim().is_empty() {
                    self.status_msg =
                        Some((true, "New user needs a password or a counter PIN.".into()));
                    return;
                }
                let mut body = serde_json::json!({
                    "email": self.uf_email.trim(),
                    "display_name": self.uf_name.trim(),
                    "role": role,
                    "active": self.uf_active,
                });
                if !self.uf_password.is_empty() {
                    body["password"] = serde_json::json!(self.uf_password);
                }
                if !self.uf_pin.trim().is_empty() {
                    body["pin"] = serde_json::json!(self.uf_pin.trim());
                }
                ("/admin/users".to_string(), body)
            }
        };
        match http_post(&base, &path, &body, Some(&tok)) {
            Ok((200, _)) | Ok((201, _)) => {
                self.uf_password.clear();
                self.uf_pin.clear();
                self.status_msg = Some((false, "User saved.".into()));
                self.fetch_users();
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("User: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }

    pub(crate) fn revoke_user_sessions(&mut self) {
        let Some((base, tok)) = self.edge_auth("Revoking sessions") else {
            return;
        };
        let Some(u) = self.user_sel.and_then(|i| self.admin_users.get(i)).cloned() else {
            return;
        };
        match http_post(
            &base,
            &format!("/admin/users/{}/revoke-sessions", u.id),
            &serde_json::json!({}),
            Some(&tok),
        ) {
            Ok((200, v)) => {
                self.status_msg = Some((
                    false,
                    format!("Revoked {} session(s) for {}.", v["revoked_count"], u.name),
                ))
            }
            Ok((st, v)) => {
                self.status_msg = Some((true, format!("Revoke: {}", plain_edge_error(st, &v))))
            }
            Err(e) => self.status_msg = Some((true, e)),
        }
    }
}
