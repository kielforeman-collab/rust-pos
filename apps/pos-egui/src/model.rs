//! Shared model types (catalog, colours, customers, cart,
//! Daily Work queues). Modular split step 4 (slice 15, see
//! MODULAR-SPLIT.md): moved verbatim from main.rs, pub(crate)
//! visibility only. Colour identity is (system, code) / the
//! full Sansin tuple; Gennex 32 / Sansin 48 shots per fl oz
//! travel with the system and are never converted.

/// Slice 27 alternate unit of measure for a product
/// (`product_uoms` row): selling 1 `code` moves exactly
/// `factor` base units out of stock. `list_price` is the
/// optional explicit price per alternate unit (exact
/// Decimal string); `None` derives base list x factor.
/// Money/quantity math is Decimal — never binary float.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AltUom {
    pub(crate) id: String,
    pub(crate) code: String,
    pub(crate) factor: rust_decimal::Decimal,
    pub(crate) list_price: Option<rust_decimal::Decimal>,
    pub(crate) sellable: bool,
    pub(crate) purchasable: bool,
}

#[derive(Clone)]
pub(crate) struct Product {
    pub(crate) id: String,
    pub(crate) sku: String,
    pub(crate) name: String,
    pub(crate) vendor: String,
    pub(crate) category: String,
    pub(crate) upc: String,
    pub(crate) list_cents: i64,
    pub(crate) cost_cents: i64,
    pub(crate) avg_cost_cents: i64,
    pub(crate) msrp_cents: i64,
    pub(crate) uom: String,
    pub(crate) product_type: String,
    pub(crate) sheen: String,
    pub(crate) paint_base: String,
    pub(crate) color_name: String,
    pub(crate) size_code: String,
    pub(crate) on_hand: String,
    // Real stock states (slice 5): allocated = ledger committed +
    // open layaway lines; on_order = ledger on-order + open PO
    // remaining (ordered - po_receive ledger); available =
    // on_hand - allocated. Will-call/delivery sales already deduct
    // on_hand at checkout, so they are NOT counted in allocated
    // (that would double-subtract); they live in Daily Work.
    pub(crate) allocated: String,
    pub(crate) on_order: String,
    pub(crate) available: String,
    pub(crate) search_text: String,
    /// Slice 27 alternate UOMs (empty = base UOM only).
    pub(crate) alt_uoms: Vec<AltUom>,
}

/// One row of the unified colour index. Identity is (system, code),
/// never name alone (three BM "Cloud White"s + Sansin 2003).
/// Shots-per-fluid-ounce travels with the system: Gennex 32,
/// Sansin 48 — never silently converted.
#[derive(Clone)]
pub(crate) struct Colour {
    pub(crate) system: String,
    pub(crate) code: String,
    pub(crate) name: String,
    pub(crate) collection: String,
    // Carried for the MCP formula fetch / swatch rendering step.
    pub(crate) rgb_hex: String,
    pub(crate) base: String,
    pub(crate) shots_per_fl_oz: i64, // 0 = unknown system, labelled as such
    pub(crate) search_text: String,
    // Sansin identity (interior, product, family) from tint-mcp
    // search_colours; identity is the whole tuple, never name alone.
    pub(crate) sansin: Option<(bool, String, String)>,
}

#[derive(Clone)]
pub(crate) struct QueueRow {
    /// Hold id / transaction id / PO id — the row action acts on
    /// THIS item (slice 11), never just switches screen.
    pub(crate) id: String,
    pub(crate) doc: String,
    pub(crate) detail: String,
    pub(crate) amount_cents: i64,
    pub(crate) when: String,
    /// Layaways only: grand_total - deposit_paid - pos_fee_total.
    pub(crate) balance_cents: i64,
}

/// Daily Work queues, read-only from the store DB (Decor Daily Work
/// takeaway: pending work is always visible, never buried).
/// Fulfilment is split (slice 11): will-call/pickup at the
/// counter vs deliveries out the door.
#[derive(Clone, Default)]
pub(crate) struct DailyWork {
    pub(crate) holds: Vec<QueueRow>,
    pub(crate) quotes: Vec<QueueRow>,
    pub(crate) layaways: Vec<QueueRow>,
    pub(crate) will_call: Vec<QueueRow>, // will-call / pickup, open
    pub(crate) deliveries: Vec<QueueRow>, // delivery, open
    pub(crate) purchase_orders: Vec<QueueRow>,
}

impl DailyWork {
    pub(crate) fn total(&self) -> usize {
        self.holds.len()
            + self.quotes.len()
            + self.layaways.len()
            + self.will_call.len()
            + self.deliveries.len()
            + self.purchase_orders.len()
    }
}

#[derive(Clone)]
pub(crate) struct Customer {
    pub(crate) id: String,
    pub(crate) account: String,
    pub(crate) cust_type: String,
    pub(crate) name: String,
    pub(crate) contact: String,
    pub(crate) email: String,
    pub(crate) phone: String,
    pub(crate) address: String,
    pub(crate) city: String,
    pub(crate) province: String,
    pub(crate) postal: String,
    pub(crate) price_level: String,
    pub(crate) price_level_id: String,
    pub(crate) credit_limit_cents: i64,
    pub(crate) charge_enabled: bool,
    pub(crate) credit_hold: bool,
    pub(crate) terms: String,
    pub(crate) require_po: bool,
    pub(crate) require_job: bool,
    pub(crate) notes: String,
    pub(crate) search_text: String,
    // Saved ship-to (migration 0035 columns,
    // loaded best-effort — an older DB without them leaves these
    // empty and the Map dialog says so, never invents).
    pub(crate) address2: String,
    pub(crate) ship_name: String,
    pub(crate) ship_address: String,
    pub(crate) ship_address2: String,
    pub(crate) ship_city: String,
    pub(crate) ship_province: String,
    pub(crate) ship_postal: String,
    pub(crate) ship_phone: String,
    pub(crate) ship_instructions: String,
}

/// Slice 21 per-line manual discount/override: the clerk's
/// entered unit price IS the final price (edge
/// `manual_unit_price` — level/contract/promo do not stack).
/// `pct_x100` is percent off list in hundredths (10% = 1000),
/// derived from list -> unit when the clerk typed a price.
/// Money stays integer cents; the reason is required by the
/// dialog and recorded on the price exception.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineDiscount {
    pub(crate) unit_cents: i64,
    pub(crate) pct_x100: i64,
    pub(crate) reason: String,
}

#[derive(Clone)]
pub(crate) struct CartLine {
    pub(crate) product: usize,
    pub(crate) qty: i64,
    pub(crate) note: Option<String>,
    /// Slice 20 F3 Misc: (entered description, entered unit price
    /// in cents) on the catalog's MISC item. The entered price is
    /// the line's list price — the edge price-level matrix and
    /// store tax apply exactly as for any other line (labelled in
    /// the dialog); no eco fee unless the MISC item carries one.
    pub(crate) misc: Option<(String, i64)>,
    /// Slice 21 manual discount/override on this line.
    pub(crate) disc: Option<LineDiscount>,
    /// Slice 27 selected alternate UOM code; `None` sells in
    /// the product's base UOM. Qty counts selected units;
    /// stock moves qty x factor base units (edge-enforced).
    pub(crate) uom: Option<String>,
}
