//! Till screen (Phase 3C, split verbatim from till.rs).

use crate::*;

mod cart;
mod search;
mod strip;
mod totals;

/// Totals column allocation (slice 24 tender modal pane).
const TILL_TENDER_W: f32 = 252.0;
/// Slice 27 (Kiel): the visible F-key rail is gone — actions
/// live in the hamburger menu at the top of the Till, each
/// item labelled with its F-key shortcut. F1-F8/F11/F12
/// keyboard shortcuts keep working; F9/F10 do nothing (F10
/// Map removed entirely). Reclaimed rail width goes to the
/// Till content. (fkey, label, action)
pub(crate) const TILL_MENU_ACTIONS: [(u32, &str, &str); 10] = [
    (1, "Help", "help"),
    (2, "Search", "search"),
    (3, "Misc", "misc"),
    (4, "Complete Sale", "complete"),
    (5, "Save (Hold)", "hold"),
    (6, "Void", "void"),
    (7, "Packing Slip", "packing"),
    (8, "Print Invoice", "invoice"),
    (11, "Deposit", "deposit"),
    (12, "Email Invoice", "email"),
];

/// Fixed widths for the six Till customer-strip columns at full size.
const TILL_STRIP_WIDTHS: [f32; 6] = [102.0, 186.0, 146.0, 94.0, 120.0, 150.0];
/// Horizontal gap between strip columns (6px item_spacing + 6px explicit space).
const TILL_STRIP_GAP: f32 = 12.0;
/// Extra width reserved for the Clear button when a customer is attached.
const TILL_STRIP_CLEAR_W: f32 = 60.0;

fn till_strip_col_widths(has_customer: bool) -> [f32; 6] {
    let mut w = TILL_STRIP_WIDTHS;
    if has_customer {
        w[1] += TILL_STRIP_CLEAR_W;
    }
    w
}

/// Greedy wrap plan for the customer strip: wide content stays on
/// one row (identical to the legacy layout); narrow content wraps
/// columns onto extra rows instead of clipping the rightmost one.
fn till_strip_rows(avail_w: f32, has_customer: bool) -> Vec<Vec<usize>> {
    let widths = till_strip_col_widths(has_customer);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut cur_w = 0.0_f32;
    for (i, w) in widths.iter().enumerate() {
        let gap = if cur.is_empty() { 0.0 } else { TILL_STRIP_GAP };
        if !cur.is_empty() && cur_w + gap + w > avail_w + 0.5 {
            rows.push(std::mem::take(&mut cur));
            cur_w = w + 0.0;
            cur.push(i);
        } else {
            cur_w += gap + w;
            cur.push(i);
        }
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    rows
}

/// Draw one responsive customer-strip column (0 Order Type, 1 Customer,
/// 2 Job Name, 3 Customer PO, 4 Price Level, 5 Salesperson).
/// Slice 27 grid column plan (1100x700 clipping fix): pure
/// function of card inner width. Description absorbs extra
/// width at 1366/1920; at narrow widths the fixed columns
/// compress to floors (Item/Qty/List/Disc/Unit/Total) before
/// Description drops below 140 — fonts never shrink, and the
/// Discount header + x button always end inside the card.
/// Returns (desc_w, qty_x, um_x, list_x, disc_x, unit_x,
/// amt_x, x_x) offsets from the card inner left edge; the
/// last column (x button, 26 wide) ends at x_x + 26 <= cw
/// for every cw >= 640.
fn till_grid_layout(cw: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    // Full-size fixed widths: item 112, qty 86, um 76,
    // list 70, disc 66, unit 74, total 78, x 26 (+6 gap
    // after description) = 594 fixed.
    let desc_full = cw - 594.0;
    let (item, qty, list, disc, unit, total, desc) = if desc_full >= 140.0 {
        (112.0, 86.0, 70.0, 66.0, 74.0, 78.0, desc_full)
    } else {
        // Compress fixed columns toward floors, keep desc 140
        // as long as possible, then desc takes the remainder.
        let fixed_full = 594.0;
        let fixed_floor = 88.0 + 78.0 + 72.0 + 58.0 + 54.0 + 62.0 + 70.0 + 26.0 + 6.0;
        let fixed = (cw - 110.0).clamp(fixed_floor, fixed_full);
        let t = (fixed_full - fixed) / (fixed_full - fixed_floor);
        let lerp = |full: f32, floor: f32| full - (full - floor) * t;
        (
            lerp(112.0, 88.0),
            lerp(86.0, 78.0),
            lerp(70.0, 58.0),
            lerp(66.0, 54.0),
            lerp(74.0, 62.0),
            lerp(78.0, 70.0),
            (cw - fixed).max(80.0),
        )
    };
    let qty_x = item + desc + 6.0;
    let um_x = qty_x + qty;
    let list_x = um_x + if desc_full >= 140.0 { 76.0 } else { 72.0 };
    let disc_x = list_x + list;
    let unit_x = disc_x + disc;
    let amt_x = unit_x + unit;
    let x_x = amt_x + total;
    (desc, qty_x, um_x, list_x, disc_x, unit_x, amt_x, x_x)
}

impl App {
    pub(crate) fn till(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        if self.colour_history_open {
            let mut open = true;
            let mut pick: Option<(String, String)> = None;
            let esc = modal_escape_pressed(ui.ctx());
            if !esc {
                let resp = egui::Window::new("Colour history")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .default_width(640.0)
                    .default_pos([360.0, 110.0])
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            egui::RichText::new(
                                "Stored formulas, newest first. Pick one to park that                              (system, code) colour — then add a base.",
                            )
                            .size(15.0)
                            .color(theme.muted),
                        );
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for (label, system, code) in self.colour_history_lines.clone() {
                                if code.is_empty() {
                                    ui.label(egui::RichText::new(label).size(15.0));
                                } else if ui
                                    .add_sized(
                                        [ui.available_width(), 30.0],
                                        egui::Button::new(egui::RichText::new(label).size(15.0)),
                                    )
                                    .clicked()
                                {
                                    pick = Some((system, code));
                                }
                            }
                        });
                    });
                lock_modal_layer(ui.ctx(), resp);
            }
            if !open || esc {
                self.colour_history_open = false;
            }
            if let Some((system, code)) = pick {
                self.colour_history_open = false;
                let found = self.colours.iter().position(|c| {
                    c.code.eq_ignore_ascii_case(&code)
                        && (c.system.to_lowercase().contains(&system.to_lowercase())
                            || system.to_lowercase().contains("gennex")
                                && c.system.to_lowercase().contains("gennex"))
                });
                match found {
                    Some(ci) => self.attach_colour(ci),
                    None => {
                        self.status_msg = Some((
                            true,
                            format!(
                                "{system} {code} is not in the local colour index — search it above."
                            ),
                        ));
                    }
                }
            }
        }
        // F-keys mirror the right rail. Any open modal owns the
        // keyboard, and a focused text field keeps F-keys from firing
        // actions mid-entry.
        let fkey = if !fkey_shortcuts_allowed(self.any_modal_open(), ui.ctx().text_edit_focused()) {
            None
        } else {
            ui.ctx().input(|i| {
                [
                    egui::Key::F1,
                    egui::Key::F2,
                    egui::Key::F3,
                    egui::Key::F4,
                    egui::Key::F5,
                    egui::Key::F6,
                    egui::Key::F7,
                    egui::Key::F8,
                    egui::Key::F11,
                    egui::Key::F12,
                ]
                .iter()
                .position(|k| i.key_pressed(*k))
                .map(|n| [1, 2, 3, 4, 5, 6, 7, 8, 11, 12][n])
            })
        };
        match fkey {
            Some(1) => {} // F1 Help toggles globally in App::ui
            Some(11) => {
                if self.cart.is_empty() {
                    self.status_msg =
                        Some((true, "Cart is empty — nothing to take a deposit on.".into()));
                } else {
                    self.deposit_open = true;
                }
            }
            Some(3) => self.misc_open = true,
            Some(4) => self.primary_action(),
            Some(5) => self.park_hold(),
            Some(6) => self.open_void(),
            Some(7) => self.fetch_doc(true),
            Some(8) => self.fetch_doc(false),
            Some(12) => self.email_last(),
            Some(2) => {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            }
            Some(n) => {
                self.status_msg = Some((false, format!("F{n} is not wired in this slice yet.")));
            }
            None => {}
        }

        self.refresh_preview();
        let full_h = ui.available_height().max(0.0);
        // Slice 27: no F-key rail — content takes the full
        // Till width (rail width reclaimed). Actions are in
        // the hamburger menu in the header row.
        let till_rect = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(ui.available_width(), full_h),
        );
        ui.allocate_rect(till_rect, egui::Sense::hover());
        let mut menu_action: Option<&'static str> = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(till_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
            |ui| {
                ui.set_width(till_rect.width());
                ui.set_max_width(till_rect.width());
                ui.shrink_clip_rect(till_rect);
                menu_action = self.till_content(ui);
            },
        );
        match menu_action {
            Some("complete") => self.primary_action(),
            Some("void") => self.open_void(),
            Some("hold") => self.park_hold(),
            Some("packing") => self.fetch_doc(true),
            Some("invoice") => self.fetch_doc(false),
            Some("deposit") => {
                if self.cart.is_empty() {
                    self.status_msg =
                        Some((true, "Cart is empty — nothing to take a deposit on.".into()));
                } else {
                    self.deposit_open = true;
                }
            }
            Some("help") => self.help_open = true,
            Some("email") => self.email_last(),
            Some("misc") => self.misc_open = true,
            Some("search") => {
                ui.ctx()
                    .memory_mut(|m| m.request_focus(egui::Id::new("till_search")));
            }
            _ => {}
        }
    }

    fn till_content(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let theme = self.theme;
        // Pin width to the clip rect: the customer strip's fixed
        // fields would otherwise expand the Ui past the content
        // column at narrow widths and poison every width below.
        let content_w = ui.clip_rect().width().max(0.0);
        ui.set_width(content_w);
        let menu_action = self.till_header_menu(ui, "Point of Sale");
        if self.demo_menu_open {
            // Screenshot harness: hamburger menu rendered open
            // (same items/labels/disabled rules as the popup).
            egui::Area::new(egui::Id::new("demo_menu_open"))
                .fixed_pos(ui.clip_rect().min + egui::vec2(8.0, 44.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(260.0);
                        for (fkey, label, action) in TILL_MENU_ACTIONS {
                            let enabled = match action {
                                "complete" | "hold" | "void" | "deposit" => !self.cart.is_empty(),
                                "packing" | "invoice" | "email" => self.last_txn.is_some(),
                                _ => true,
                            };
                            let item = egui::Button::new(
                                egui::RichText::new(format!("{label}    F{fkey}")).size(15.0),
                            )
                            .min_size(egui::vec2(260.0, 32.0));
                            let _ = ui.add_enabled(enabled, item);
                        }
                    });
                });
        }
        let mut complete_action = false;
        self.till_customer_strip(ui, theme);
        ui.add_space(8.0);
        self.till_search_and_colour(ui, theme);
        self.till_holds_bar(ui, theme);

        // Grid + stock (left) | totals/tender (right). The F-key
        // rail was already reserved full-height on the far right in
        // till(); this row only budgets the remaining content width.
        let main_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let row = ui.available_rect_before_wrap();
            // Clamp to the capped content column: available_rect can
            // exceed it at narrow widths, which pushed the totals
            // card under the pinned F-rail (1100px screenshot).
            let row_w = (ui.clip_rect().max.x - row.min.x).max(0.0);
            let row = egui::Rect::from_min_size(row.min, egui::vec2(row_w, main_h));
            let left_w = (row.width() - TILL_TENDER_W - 8.0).max(0.0);
            let left_rect = egui::Rect::from_min_size(row.min, egui::vec2(left_w, main_h));
            let totals_rect = egui::Rect::from_min_size(
                egui::pos2(row.min.x + left_w + 8.0, row.min.y),
                egui::vec2(TILL_TENDER_W, main_h),
            );
            ui.allocate_rect(row, egui::Sense::hover());
            // Slice 24: fixed rects + clip so overflowing grid content
            // at narrow widths is clipped instead of pushing totals or
            // the pinned rail off-screen. Extra width at 1366 goes to
            // Description.
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.set_max_width(left_w);
                    ui.shrink_clip_rect(left_rect);
                    self.till_cart_pane(ui, theme, main_h);
                },
            );

            // Totals + status + sign-in (slice 24: permanent tender
            // pane gone — tender lives in the Complete Sale modal;
            // no ScrollArea here). Fixed rect so narrowing the
            // window never hides totals/Complete or the F-rail.
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(totals_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                |ui| {
                    ui.set_max_width(TILL_TENDER_W);
                    ui.set_min_width(TILL_TENDER_W);
                    ui.shrink_clip_rect(totals_rect);
                    if self.till_totals_pane(ui, theme, main_h) {
                        complete_action = true;
                    }
                },
            );
        });
        if complete_action {
            Some("complete")
        } else {
            menu_action
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_width(row: &[usize], widths: &[f32; 6]) -> f32 {
        row.iter().map(|&i| widths[i]).sum::<f32>()
            + TILL_STRIP_GAP * row.len().saturating_sub(1) as f32
    }

    #[test]
    fn till_menu_actions_no_f9_f10_shortcuts_labelled() {
        // Slice 27: hamburger menu carries the old rail
        // actions with F labels; F10 Map is gone entirely.
        let keys: Vec<u32> = TILL_MENU_ACTIONS.iter().map(|(k, _, _)| *k).collect();
        assert_eq!(keys, vec![1, 2, 3, 4, 5, 6, 7, 8, 11, 12]);
        assert!(TILL_MENU_ACTIONS
            .iter()
            .all(|(_, label, _)| *label != "Map"));
    }

    #[test]
    fn till_grid_layout_fits_1100_1366_1920() {
        // Card inner widths after nav/totals at the three
        // proof sizes (approx): 1100 -> ~784, 1366 -> ~1050,
        // 1920 -> ~1600. Discount header and x button must
        // end inside the card; desc never below 140 there.
        for cw in [616.0, 700.0, 784.0, 1050.0, 1600.0] {
            let (desc, _qty, _um, _list, disc_x, _unit, _amt, x_x) = till_grid_layout(cw);
            assert!(desc >= 100.0, "cw {cw} desc {desc}");
            assert!(disc_x + 60.0 <= cw, "cw {cw} disc ends {}", disc_x + 60.0);
            assert!(x_x + 26.0 <= cw + 0.5, "cw {cw} x ends {}", x_x + 26.0);
        }
        // Extra width goes to Description only.
        let (d1366, ..) = till_grid_layout(1050.0);
        let (d1920, ..) = till_grid_layout(1600.0);
        assert_eq!(d1920 - d1366, 550.0);
    }

    #[test]
    fn customer_strip_wide_stays_single_row() {
        assert_eq!(till_strip_rows(1046.0, false), vec![vec![0, 1, 2, 3, 4, 5]]);
        assert_eq!(till_strip_rows(1046.0, true), vec![vec![0, 1, 2, 3, 4, 5]]);
    }

    #[test]
    fn customer_strip_narrow_wraps_all_columns_in_order() {
        for has_customer in [false, true] {
            let widths = till_strip_col_widths(has_customer);
            for avail in [780.0, 760.0, 600.0, 400.0, 120.0] {
                let rows = till_strip_rows(avail, has_customer);
                let flat: Vec<usize> = rows.iter().flatten().copied().collect();
                assert_eq!(flat, vec![0, 1, 2, 3, 4, 5]);
                for row in &rows {
                    assert!(!row.is_empty());
                    if row.len() > 1 {
                        assert!(
                            row_width(row, &widths) <= avail + 0.5,
                            "row {row:?} exceeds {avail}"
                        );
                    }
                }
                assert!(rows.iter().any(|r| r.contains(&5)), "salesperson missing");
            }
        }
    }

    #[test]
    fn customer_strip_1100px_moves_salesperson_to_second_row() {
        // Slice 27: rail gone, 1100 window - 184 nav - 24
        // margins - 24 card = 868 — strip fits one row again.
        let rows = till_strip_rows(868.0, false);
        assert_eq!(rows, vec![vec![0, 1, 2, 3, 4, 5]]);
        // Narrower still wraps in order, nothing clipped.
        let rows = till_strip_rows(780.0, false);
        assert_eq!(rows, vec![vec![0, 1, 2, 3, 4], vec![5]]);
    }
}
