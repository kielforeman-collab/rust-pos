//! Typst PDF rendering (gated behind the default-on `pdf` Cargo feature).

mod kpi_pdf;
mod statement_pdf;
mod typst;

pub use kpi_pdf::{
    render_kpi_dashboard_pdf, render_kpi_dashboard_pdf_async, render_kpi_dashboard_typst,
};
pub use statement_pdf::{
    frozen_statement_pdf, render_statement_pdf, render_statement_pdf_async, render_statement_typst,
};
pub use typst::resolve_typst_binary;
