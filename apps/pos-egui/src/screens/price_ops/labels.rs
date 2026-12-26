//! Shelf-label queue screen and ZPL generator.

use super::import::{home_dir, ImportPreviewRow};
use crate::*;

/// One queued shelf label.
#[derive(Clone)]
pub(crate) struct LabelQueueRow {
    pub(crate) sku: String,
    pub(crate) name: String,
    pub(crate) upc: String,
    pub(crate) list_cents: i64,
    pub(crate) copies: String,
}

impl LabelQueueRow {
    /// Barcode printed on the tag + where it came from. UPC when
    /// the item has one; otherwise the SKU, said plainly so a
    /// scan failure at the till is not a mystery.
    pub(crate) fn barcode(&self) -> (String, &'static str) {
        if self.upc.trim().is_empty() {
            (self.sku.clone(), "SKU (no UPC on item)")
        } else {
            (self.upc.trim().to_string(), "UPC")
        }
    }
    pub(crate) fn copies_n(&self) -> Option<usize> {
        match self.copies.trim().parse::<usize>() {
            Ok(n) if (1..=999).contains(&n) => Some(n),
            _ => None,
        }
    }
}

/// ZPL for the whole queue (shelf tags, copies expanded).
/// Money::from_minor_units is scale-4 (amount × 10000), so
/// cents are multiplied by 100 — passing cents raw would print
/// a price 100× too small.
pub(crate) fn label_queue_zpl(queue: &[LabelQueueRow]) -> Result<String, String> {
    if queue.is_empty() {
        return Err("Label queue is empty — search and add items first.".into());
    }
    let mut out = String::new();
    for row in queue {
        let copies = row
            .copies_n()
            .ok_or_else(|| format!("{}: copies must be 1–999.", row.sku))?;
        let (barcode, _) = row.barcode();
        let zpl = rp_hw::label::shelf_label_zpl(
            &row.sku,
            &row.name,
            rp_domain::Money::from_minor_units(row.list_cents * 100, rp_domain::Currency::Cad),
            &barcode,
        );
        for _ in 0..copies {
            out.push_str(&zpl);
        }
    }
    Ok(out)
}

impl App {
    pub(crate) fn labels_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.label_host.is_empty() && !self.hw_zpl_host.trim().is_empty() {
            self.label_host = self.hw_zpl_host.trim().to_string();
            if self.label_port.is_empty() {
                self.label_port = self.hw_zpl_port.trim().to_string();
            }
        }
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Find item").strong());
                ui.add_sized(
                    [360.0, 38.0],
                    egui::TextEdit::singleline(&mut self.label_search)
                        .hint_text("SKU or name — click result to queue a shelf tag"),
                );
                if ui.button("Queue changed price-import rows").clicked() {
                    self.labels_queue_from_import();
                }
                if ui.button("Clear queue").clicked() {
                    self.label_queue.clear();
                    self.status_msg = Some((false, "Label queue cleared.".into()));
                }
            });
            let q = self.label_search.trim().to_lowercase();
            if !q.is_empty() {
                let hits: Vec<usize> = self
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.search_text.contains(&q))
                    .take(6)
                    .map(|(i, _)| i)
                    .collect();
                for i in hits {
                    let p = self.products[i].clone();
                    if ui
                        .button(format!(
                            "{}  {}  {}  {}",
                            p.sku,
                            p.name,
                            money(p.list_cents),
                            if p.upc.trim().is_empty() {
                                "barcode: SKU (no UPC)"
                            } else {
                                "barcode: UPC"
                            }
                        ))
                        .clicked()
                    {
                        self.labels_add(LabelQueueRow {
                            sku: p.sku.clone(),
                            name: p.name.clone(),
                            upc: p.upc.clone(),
                            list_cents: p.list_cents,
                            copies: "1".into(),
                        });
                        self.label_search.clear();
                    }
                }
            }
            ui.label(
                egui::RichText::new(
                    "Shelf tags (ZPL): name, SKU, list price, Code 128 barcode — UPC when the item has one, otherwise the SKU (labelled in the queue).",
                )
                .size(15.0)
                .color(theme.muted),
            );
        });
        ui.add_space(10.0);
        card(theme, ui, |ui| {
            ui.set_min_width(ui.available_width());
            let total: usize = self
                .label_queue
                .iter()
                .map(|r| r.copies_n().unwrap_or(0))
                .sum();
            ui.label(
                egui::RichText::new(format!(
                    "Queue: {} item(s), {total} tag(s)",
                    self.label_queue.len()
                ))
                .strong()
                .color(theme.accent),
            );
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 170.0).max(110.0))
                .show(ui, |ui| {
                    if self.label_queue.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "Queue is empty — search above, or queue changed rows from a price-import preview.",
                            )
                            .color(theme.muted),
                        );
                    }
                    let mut remove: Option<usize> = None;
                    for (i, row) in self.label_queue.iter_mut().enumerate() {
                        let (barcode, source) = row.barcode();
                        ui.horizontal(|ui| {
                            ui.add_sized([150.0, 30.0], egui::Label::new(&row.sku));
                            ui.add_sized([360.0, 30.0], egui::Label::new(&row.name));
                            ui.add_sized(
                                [90.0, 30.0],
                                egui::Label::new(money(row.list_cents)),
                            );
                            ui.add_sized(
                                [250.0, 30.0],
                                egui::Label::new(format!("{barcode} · {source}")),
                            );
                            ui.label("Copies");
                            ui.add_sized(
                                [56.0, 32.0],
                                egui::TextEdit::singleline(&mut row.copies),
                            );
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        self.label_queue.remove(i);
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.label_queue.is_empty(),
                        egui::Button::new("Save ZPL to Downloads"),
                    )
                    .clicked()
                {
                    self.labels_save_zpl();
                }
                ui.label("ZPL host");
                ui.add_sized(
                    [180.0, 36.0],
                    egui::TextEdit::singleline(&mut self.label_host).hint_text("printer IP/host"),
                );
                ui.label("Port");
                ui.add_sized(
                    [80.0, 36.0],
                    egui::TextEdit::singleline(&mut self.label_port).hint_text("9100"),
                );
                if ui
                    .add_enabled(
                        !self.label_queue.is_empty(),
                        egui::Button::new(
                            egui::RichText::new("Send ZPL to printer").color(theme.on_accent),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    self.labels_send_zpl();
                }
            });
            if self.label_host.trim().is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No ZPL printer configured (Settings -> Hardware, or type host/port here). Saving the ZPL file to Downloads still works.",
                    )
                    .size(15.0)
                    .color(theme.amber_text),
                );
            }
        });
        self.price_ops_status(ui);
    }

    pub(crate) fn labels_add(&mut self, row: LabelQueueRow) {
        if let Some(existing) = self
            .label_queue
            .iter_mut()
            .find(|r| r.sku.eq_ignore_ascii_case(&row.sku))
        {
            let n = existing.copies_n().unwrap_or(1) + 1;
            existing.copies = n.to_string();
            existing.list_cents = row.list_cents;
            if existing.upc.trim().is_empty() {
                existing.upc = row.upc;
            }
        } else {
            self.label_queue.push(row);
        }
    }

    pub(crate) fn labels_queue_from_import(&mut self) {
        let changed: Vec<ImportPreviewRow> = self
            .imp_rows
            .iter()
            .filter(|r| r.applies())
            .cloned()
            .collect();
        if changed.is_empty() {
            self.status_msg = Some((
                true,
                "No changed rows in the price-import preview — load a CSV on Price import first."
                    .into(),
            ));
            return;
        }
        let n = changed.len();
        for r in changed {
            // New list price goes on the tag; UPC from the file,
            // else the catalog row.
            let upc = if r.upc.trim().is_empty() {
                self.products
                    .iter()
                    .find(|p| p.sku.eq_ignore_ascii_case(&r.sku))
                    .map(|p| p.upc.clone())
                    .unwrap_or_default()
            } else {
                r.upc.clone()
            };
            self.labels_add(LabelQueueRow {
                sku: r.sku,
                name: r.name,
                upc,
                list_cents: r.new_list_cents.unwrap_or(0),
                copies: "1".into(),
            });
        }
        self.status_msg = Some((
            false,
            format!("{n} changed price-import row(s) queued for shelf labels (new list price)."),
        ));
    }

    pub(crate) fn labels_save_zpl(&mut self) {
        let zpl = match label_queue_zpl(&self.label_queue) {
            Ok(z) => z,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let dir = std::path::PathBuf::from(home_dir()).join("Downloads");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.status_msg = Some((true, format!("Could not create {}: {e}", dir.display())));
            return;
        }
        let path = dir.join("shelf-labels.zpl");
        match std::fs::write(&path, &zpl) {
            Ok(()) => {
                self.status_msg = Some((
                    false,
                    format!(
                        "Saved {} bytes of ZPL to {} (overwrites previous shelf-labels.zpl).",
                        zpl.len(),
                        path.display()
                    ),
                ))
            }
            Err(e) => {
                self.status_msg = Some((true, format!("Could not write {}: {e}", path.display())))
            }
        }
    }

    pub(crate) fn labels_send_zpl(&mut self) {
        use std::io::Write;
        use std::net::ToSocketAddrs;
        let host = self.label_host.trim().to_string();
        if host.is_empty() {
            self.status_msg = Some((
                true,
                "No ZPL printer configured — set host/port here or in Settings -> Hardware. The ZPL file can still be saved to Downloads."
                    .into(),
            ));
            return;
        }
        let port: u16 = match self.label_port.trim().parse() {
            Ok(p) if p > 0 => p,
            _ if self.label_port.trim().is_empty() => 9100,
            _ => {
                self.status_msg = Some((true, "ZPL port must be a number (usually 9100).".into()));
                return;
            }
        };
        let zpl = match label_queue_zpl(&self.label_queue) {
            Ok(z) => z,
            Err(e) => {
                self.status_msg = Some((true, e));
                return;
            }
        };
        let addr = match format!("{host}:{port}").to_socket_addrs() {
            Ok(mut it) => match it.next() {
                Some(a) => a,
                None => {
                    self.status_msg = Some((true, format!("{host}:{port} did not resolve.")));
                    return;
                }
            },
            Err(e) => {
                self.status_msg = Some((true, format!("{host}:{port}: {e}")));
                return;
            }
        };
        let timeout = std::time::Duration::from_secs(5);
        match std::net::TcpStream::connect_timeout(&addr, timeout) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(timeout));
                match stream.write_all(zpl.as_bytes()) {
                    Ok(()) => {
                        let _ = stream.shutdown(std::net::Shutdown::Write);
                        self.status_msg = Some((
                            false,
                            format!(
                                "{} bytes accepted by {host}:{port} — check the tag printed and scans. (Accepted bytes are not proof of print.)",
                                zpl.len()
                            ),
                        ));
                    }
                    Err(e) => {
                        self.status_msg =
                            Some((true, format!("Writing to {host}:{port} failed: {e}")))
                    }
                }
            }
            Err(e) => {
                self.status_msg = Some((
                    true,
                    format!("Could not connect to ZPL printer {host}:{port}: {e}"),
                ))
            }
        }
    }
    pub(crate) fn demo_labels_rows(&mut self) {
        self.screen = Screen::Purchasing;
        self.po_tab = 4;
        self.label_queue = vec![
            LabelQueueRow {
                sku: "F4031X-001".into(),
                name: "Regal Select Eggshell Gallon (DEMO)".into(),
                upc: "023906119027".into(),
                list_cents: 10499,
                copies: "2".into(),
            },
            LabelQueueRow {
                sku: "8110-001".into(),
                name: "Sansin SDF Gallon (DEMO)".into(),
                upc: String::new(),
                list_cents: 8499,
                copies: "1".into(),
            },
        ];
        self.status_msg = Some((
            false,
            "DEMO label queue (seed rows) — search queues real catalog items.".into(),
        ));
    }
}
