//! Purchasing price-ops screens (Phase 3C, split verbatim from price_ops.rs).

use crate::*;

mod edi;
mod import;
mod labels;

pub(crate) use import::ImportPreviewRow;
#[cfg(feature = "selftest")]
pub(crate) use import::{
    build_import_preview, expand_home_path, parse_csv_text, parse_price_cents, url_encode,
};
#[cfg(feature = "selftest")]
pub(crate) use labels::label_queue_zpl;
pub(crate) use labels::LabelQueueRow;

impl App {
    fn price_ops_status(&mut self, ui: &mut egui::Ui) {
        if let Some((err, msg)) = &self.status_msg {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(msg).color(if *err {
                egui::Color32::from_rgb(0xb0, 0x23, 0x2a)
            } else {
                self.theme.accent_dark
            }));
        }
    }
}
