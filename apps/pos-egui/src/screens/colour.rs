//! colour screen + its App methods. Slice 16 modular
//! screens split: moved verbatim from main.rs,
//! pub(crate) visibility only, no behaviour change.

use crate::*;

impl App {
    /// Fetch a formula from ColorX (Gennex 32) or Open Sansin Tint
    /// (48) over MCP stdio. Command from RP_COLORX_MCP_CMD /
    /// RP_SANSIN_MCP_CMD (no listener, no shell). Honest error when
    /// unconfigured/unreachable — never a fabricated formula.
    pub(crate) fn attach_colour(&mut self, ci: usize) {
        let c = self.colours[ci].clone();
        let Some(li) = self.selected_line.filter(|i| *i < self.cart.len()) else {
            // Colour-first (slice 15): park the colour, suggest
            // bases, attach automatically when a base is added.
            self.pending_colour = Some(c.clone());
            self.status_msg = Some((
                false,
                format!(
                    "Colour {} {} ({}) picked — add a base paint line and the formula attaches.",
                    c.code, c.name, c.system
                ),
            ));
            return;
        };
        self.pending_colour = None;
        let shots_label = if c.shots_per_fl_oz > 0 {
            format!(" · {} shots/fl oz", c.shots_per_fl_oz)
        } else {
            String::new()
        };
        let base_prod = self.products[self.cart[li].product].clone();
        // ColorX product code = SKU family (F549-001 -> F549); can by size suffix.
        let prod_code = base_prod
            .sku
            .split('-')
            .next()
            .unwrap_or("F549")
            .to_string();
        let can = if base_prod.sku.ends_with("-004") {
            "quart"
        } else if base_prod.sku.ends_with("-005") {
            "5gallon"
        } else if base_prod.sku.ends_with("-008") {
            "8oz"
        } else {
            "gallon"
        };
        let fetched = match &c.sansin {
            Some((interior, product, family)) => {
                sansin_get_formula_identity(*interior, product, family, &c.code, &c.name, can)
            }
            None => mcp_get_formula(&c.system, &c.code, &prod_code, can),
        };
        match fetched {
            Ok(colorants) => {
                let summary = colorants
                    .iter()
                    .map(|(code, oz, shots)| format!("{code} {oz}x{shots}"))
                    .collect::<Vec<_>>()
                    .join(" + ");
                // Snapshot into tint_formulas history via edge.
                let mut saved: String;
                if let (Some(base), Some((tok, _))) = (self.edge_base.clone(), self.session.clone())
                {
                    let prod = self.products[self.cart[li].product].clone();
                    let ml = if prod.sku.ends_with("-004") {
                        946
                    } else if prod.sku.ends_with("-005") {
                        18927
                    } else {
                        3785
                    };
                    let per = if c.shots_per_fl_oz > 0 {
                        c.shots_per_fl_oz
                    } else {
                        32
                    };
                    let lines: Vec<_> = colorants
                        .iter()
                        .map(|(code, oz, shots)| {
                            // Fractional shots folded into decimal oz
                            // (integer milli-oz math, no float money):
                            // total = oz + shots/per.
                            let oz_milli = parse_milli(oz);
                            let shots_milli = parse_milli(shots);
                            let total_milli = oz_milli + shots_milli / per;
                            serde_json::json!({"code": code,
                            "oz": format!("{}.{:03}", total_milli / 1000,
                                (total_milli % 1000).abs()),
                            "shots": 0})
                        })
                        .collect();
                    let cust = self
                        .till_customer
                        .and_then(|i| self.customers.get(i))
                        .map(|x| x.id.clone());
                    let body = serde_json::json!({
                        "customer_id": cust, "job_id": null,
                        "color_code": c.code, "color_name": c.name,
                        "base_product_id": prod.id,
                        "container_volume_ml": ml, "sheen": null,
                        "colorants": lines,
                        "external_formula_ref": format!("{}:{}", c.system, c.code),
                        "tint_system": c.system,
                        "shots_per_fl_oz": c.shots_per_fl_oz,
                    });
                    match http_post(&base, "/pos/tinting/formulas", &body, Some(&tok)) {
                        Ok((200 | 201, _)) => saved = " · saved to colour history".into(),
                        Ok((st, v)) => {
                            saved = format!(" · history save failed: {}", edge_error(st, &v))
                        }
                        Err(e) => saved = format!(" · history save failed: {e}"),
                    }
                } else {
                    saved = " · sign in (live/copy mode) to save history".into();
                }
                self.cart[li].note = Some(format!(
                    "Tint: {} {} · {}{} — {}",
                    c.code, c.name, c.system, shots_label, summary
                ));
                self.status_msg = Some((
                    false,
                    format!(
                        "Formula {} {} fetched via MCP: {}{}",
                        c.code, c.name, summary, saved
                    ),
                ));
                self.till_search.clear();
            }
            Err(e) => {
                self.cart[li].note = Some(format!(
                    "Tint: {} {} · {}{} — formula via MCP pending",
                    c.code, c.name, c.system, shots_label
                ));
                self.status_msg =
                    Some((true, format!("Colour attached, formula not fetched: {e}")));
            }
        }
    }

    /// Unified colour search: one Till search field
    /// answers products AND colours. Ranking: code/name prefix
    /// first, then the selected line's tint system (Sansin base ->
    /// Sansin 48 first, BM base -> Gennex 32 first), never
    /// auto-picking by name. Timed against the sub-5 ms target.
    pub(crate) fn refresh_colour_hits(&mut self) {
        let q = self.till_search.trim().to_lowercase();
        if q == self.colour_query_cached {
            return;
        }
        self.colour_query_cached = q.clone();
        if q.len() < 2 {
            self.colour_hits.clear();
            self.colour_ms = 0.0;
            return;
        }
        // Merge Sansin identities from tint-mcp (long-lived child,
        // one search per distinct settled query, cached). Failure
        // is silent here — Settings shows the MCP status; local
        // index still answers.
        if !self.sansin_mcp_failed && !self.sansin_queried.iter().any(|x| x == &q) {
            self.sansin_queried.push(q.clone());
            if self.sansin_mcp.is_none() {
                match SansinMcp::spawn() {
                    Ok(m) => self.sansin_mcp = Some(m),
                    Err(_) => self.sansin_mcp_failed = true,
                }
            }
            if let Some(m) = &mut self.sansin_mcp {
                match m.call(
                    "search_colours",
                    serde_json::json!({"query": q, "limit": 25}),
                ) {
                    Ok(payload) => {
                        if let Some(results) = payload["results"].as_array() {
                            for h in results {
                                let interior = h["interior"].as_bool().unwrap_or(false);
                                let product = h["product"].as_str().unwrap_or("").to_string();
                                let family = h["family"].as_str().unwrap_or("").to_string();
                                let code = h["code"].as_str().unwrap_or("").to_string();
                                let name = h["colour"].as_str().unwrap_or("").to_string();
                                if code.is_empty() || name.is_empty() {
                                    continue;
                                }
                                // Drop identity-less local Sansin rows for
                                // the same code+name (catalog placeholders).
                                self.colours.retain(|x| {
                                    !(x.sansin.is_none()
                                        && x.system.to_lowercase().contains("sansin")
                                        && x.code.eq_ignore_ascii_case(&code)
                                        && x.name.eq_ignore_ascii_case(&name))
                                });
                                let exists = self.colours.iter().any(|x| {
                                    x.sansin
                                        .as_ref()
                                        .map(|(i, pr, fa)| {
                                            *i == interior && *pr == product && *fa == family
                                        })
                                        .unwrap_or(false)
                                        && x.code.eq_ignore_ascii_case(&code)
                                        && x.name.eq_ignore_ascii_case(&name)
                                });
                                if !exists {
                                    let side = if interior { "Interior" } else { "Exterior" };
                                    let collection = format!("{side} · {product} · {family}");
                                    let search_text =
                                        format!("{code} {name} Sansin {collection}").to_lowercase();
                                    self.colours.push(Colour {
                                        system: "Sansin".into(),
                                        code,
                                        name,
                                        collection,
                                        rgb_hex: String::new(),
                                        base: h["base"].as_str().unwrap_or("").to_string(),
                                        shots_per_fl_oz: 48,
                                        search_text,
                                        sansin: Some((interior, product, family)),
                                    });
                                }
                            }
                        }
                    }
                    Err(_) => {
                        self.sansin_mcp = None;
                        self.sansin_mcp_failed = true;
                    }
                }
            }
        }
        let t = Instant::now();
        let prefer_sansin = self
            .selected_line
            .and_then(|i| self.cart.get(i))
            .map(|l| {
                self.products[l.product]
                    .vendor
                    .to_lowercase()
                    .contains("sansin")
            })
            .unwrap_or(false);
        let mut scored: Vec<(i64, usize)> = self
            .colours
            .iter()
            .enumerate()
            .filter(|(_, c)| c.search_text.contains(&q))
            .map(|(i, c)| {
                let mut score = 0i64;
                if c.code.to_lowercase().starts_with(&q) {
                    score -= 4;
                }
                if c.name.to_lowercase().starts_with(&q) {
                    score -= 3;
                }
                let is_sansin = c.system.to_lowercase().contains("sansin");
                if is_sansin == prefer_sansin {
                    score -= 2;
                }
                (score, i)
            })
            .collect();
        scored.sort();
        self.colour_hits = scored.into_iter().take(6).map(|(_, i)| i).collect();
        self.colour_ms = t.elapsed().as_secs_f64() * 1000.0;
    }

    /// Bases that fit a pending colour: vendor by tint system
    /// (Sansin colour -> Sansin base, Gennex -> Benjamin Moore),
    /// recommended base first when the colour carries one.
    pub(crate) fn attach_pending_colour(&mut self, pc: Colour) {
        let ci = match self
            .colours
            .iter()
            .position(|x| x.system == pc.system && x.code == pc.code && x.sansin == pc.sansin)
        {
            Some(i) => i,
            None => {
                self.colours.push(pc);
                self.colours.len() - 1
            }
        };
        self.attach_colour(ci);
    }

    pub(crate) fn base_suggestions(&self, c: &Colour) -> Vec<usize> {
        let mut scored: Vec<(i64, usize)> = self
            .products
            .iter()
            .enumerate()
            .filter(|(_, pr)| base_vendor_matches(&c.system, &pr.vendor))
            .map(|(i, pr)| {
                let mut score = 0i64;
                if !c.base.is_empty() && pr.paint_base.eq_ignore_ascii_case(c.base.trim()) {
                    score -= 4;
                }
                if pr.on_hand.trim().parse::<f64>().unwrap_or(0.0) > 0.0 {
                    score -= 2;
                }
                if pr.product_type.to_lowercase().contains("base")
                    || pr.category.to_lowercase().contains("paint")
                {
                    score -= 1;
                }
                (score, i)
            })
            .collect();
        scored.sort();
        scored.into_iter().take(4).map(|(_, i)| i).collect()
    }

    /// Colour history modal data: edge formulas when signed in
    /// (scoped to the attached customer when there is one),
    /// otherwise local tint_formulas read-only.
    pub(crate) fn load_colour_history(&mut self) {
        self.colour_history_open = true;
        let mut lines: Vec<(String, String, String)> = Vec::new();
        if let (Some(base), Some((tok, _))) = (self.edge_base.clone(), self.session.clone()) {
            let cust = self
                .till_customer
                .and_then(|i| self.customers.get(i))
                .map(|c| c.id.clone());
            // Edge requires a colour query or customer_id.
            let q = self
                .pending_colour
                .as_ref()
                .map(|c| c.code.clone())
                .unwrap_or_else(|| self.till_search.trim().to_string());
            let path = match &cust {
                Some(id) => format!("/pos/tinting/formulas?customer_id={id}"),
                None if !q.is_empty() => {
                    format!("/pos/tinting/formulas?query={}", q.replace(' ', "%20"))
                }
                None => "/pos/tinting/formulas?query=".to_string(),
            };
            match http_get(&base, &path, Some(&tok)) {
                Ok((200, v)) => {
                    let rows = v.as_array().cloned().unwrap_or_default();
                    for r in rows.iter().take(60) {
                        lines.push((
                            format!(
                                "{} {} · {} · {} shots/fl oz · {}",
                                cell_text(&r["color_code_snapshot"]),
                                cell_text(&r["color_name_snapshot"]),
                                cell_text(&r["tint_system"]),
                                cell_text(&r["shots_per_fl_oz"]),
                                cell_text(&r["dispensed_at"])
                            ),
                            cell_text(&r["tint_system"]),
                            cell_text(&r["color_code_snapshot"]),
                        ));
                    }
                    if lines.is_empty() {
                        lines.push((
                            "No stored formulas yet for this scope.".into(),
                            String::new(),
                            String::new(),
                        ));
                    }
                }
                Ok((st, v)) => lines.push((edge_error(st, &v), String::new(), String::new())),
                Err(e) => lines.push((e, String::new(), String::new())),
            }
        } else {
            let path = self.view_db_path();
            if let Some(conn) = open_ro(&path) {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT color_code_snapshot, color_name_snapshot, tint_system, \
                     shots_per_fl_oz, dispensed_at FROM tint_formulas \
                     ORDER BY dispensed_at DESC LIMIT 60",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    }) {
                        for (code, name, system, shots, when) in rows.flatten() {
                            lines.push((
                                format!("{code} {name} · {system} · {shots} shots/fl oz · {when}"),
                                system,
                                code,
                            ));
                        }
                    }
                }
            }
            if lines.is_empty() {
                lines.push((
                    "No local colour history — sign in (live/copy) for edge formulas.".into(),
                    String::new(),
                    String::new(),
                ));
            }
        }
        self.colour_history_lines = lines;
    }

    pub(crate) fn demo_colour_rows(&mut self) {
        // Labelled DEMO colours/history for layout preview.
        self.screen = Screen::Till;
        self.cart.clear();
        self.selected_line = None;
        for (code, name, rgb) in [
            ("OC-130", "Cloud White (DEMO)", "#F2EFE6"),
            ("HC-172", "Revere Pewter (DEMO)", "#C7C0B2"),
            ("2003", "Cloud White Sansin (DEMO)", "#EDEAE0"),
        ] {
            let sansin = code == "2003";
            self.colours.push(Colour {
                system: if sansin {
                    "Sansin".into()
                } else {
                    "Benjamin Moore · Gennex".into()
                },
                code: code.into(),
                name: name.into(),
                collection: "DEMO".into(),
                rgb_hex: rgb.into(),
                base: String::new(),
                shots_per_fl_oz: if sansin { 48 } else { 32 },
                search_text: format!("{code} {name} cloud").to_lowercase(),
                sansin: None,
            });
        }
        self.pending_colour = self
            .colours
            .iter()
            .find(|c| c.name.contains("Cloud White (DEMO)"))
            .cloned();
        self.till_search = "cloud".into();
        self.colour_history_open = true;
        self.colour_history_lines = vec![
            (
                "OC-130 Cloud White · Gennex · 32 shots/fl oz · 2026-12-20 (DEMO)".into(),
                "Gennex".into(),
                "OC-130".into(),
            ),
            (
                "2003 Cloud White · Sansin · 48 shots/fl oz · 2026-12-21 (DEMO)".into(),
                "Sansin".into(),
                "2003".into(),
            ),
        ];
        self.status_msg = Some((
            false,
            "DEMO colours (seed data) — pending colour parked, pick a base.".into(),
        ));
    }
}
