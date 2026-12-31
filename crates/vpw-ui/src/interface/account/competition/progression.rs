use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Score {
    day: String,
    score: u64,
    previous: Option<u64>,
    prior_best: Option<u64>,
}

pub(super) fn draw(page: &mut Page, layout: Layout, data: &Competition, table: &Table) {
    let ranked = data.mode == "ranked";
    let best = if ranked { table.score } else { table.personal };
    let record = best.map_or_else(|| "--".into(), points);
    let series = if ranked { "Ranked" } else { "Personal" };
    let summary = format!(
        "{}   /   {series} best {record}",
        table.rank(data.available)
    );
    caption(page, &summary, layout.slot(0., 0.08, 1., 0.07), SUN, 15.);
    if let Some(edition) = &table.edition {
        for (mode, label, x, active) in [
            ("personal", "Personal", 0., !ranked),
            ("ranked", "Ranked", 0.34, ranked),
        ] {
            if mode == "personal" && table.personal.is_none() {
                continue;
            }
            let id = table.history(data.list_page, mode, if active { data.page } else { 0 });
            page.button(&id, label, layout.slot(x, 0.16, 0.32, 0.095), active);
            page.nodes.last_mut().unwrap().checked = Some(active);
        }
        page.button(
            &format!("account:edition:{edition}"),
            "Rankings",
            layout.slot(0.68, 0.16, 0.32, 0.095),
            false,
        );
    } else {
        let label = if data.available {
            "Personal scores only"
        } else {
            "Rankings unavailable"
        };
        caption(page, label, layout.slot(0., 0.16, 1., 0.095), MUTED, 14.);
    }
    if data.scores.is_empty() {
        let hint = if table.pending {
            "Verifying replay..."
        } else {
            "No verified scores yet"
        };
        caption(page, hint, layout.slot(0., 0.47, 1., 0.1), MUTED, 15.);
        return;
    }
    for (label, x, w) in [
        ("Date / UTC", 0., 0.3),
        ("Score", 0.31, 0.35),
        ("Change", 0.67, 0.33),
    ] {
        caption(page, label, layout.slot(x, 0.27, w, 0.062), MUTED, 12.);
    }
    for (i, score) in data.scores.iter().take(5).enumerate() {
        let row = Layout(layout.slot(0., 0.34 + i as f32 * 0.105, 1., 0.095));
        draw_score(page, row, score, best.unwrap_or(1));
    }
}

fn draw_score(page: &mut Page, row: Layout, entry: &Score, best: u64) {
    let (change, ink) = match entry.previous {
        Some(previous) if previous < entry.score => {
            (format!("+{}", points(entry.score - previous)), MINT)
        }
        Some(previous) if previous > entry.score => {
            (format!("-{}", points(previous - entry.score)), CHERRY)
        }
        Some(_) => ("0".into(), MUTED),
        None => ("First".into(), MUTED),
    };
    let record = entry.score > entry.prior_best.unwrap_or(0);
    let score = points(entry.score);
    let color = if record { SUN } else { ICE };
    widgets::plate(&mut page.frame, row.0, 5., PANEL);
    for (label, x, w, ink) in [
        (&entry.day, 0.01, 0.28, MUTED),
        (&score, 0.31, 0.35, color),
        (&change, 0.67, 0.32, ink),
    ] {
        let bounds = row.slot(x, 0.02, w, 0.72);
        page.frame
            .label(label, bounds, fitted(label, bounds, 14.), ink);
    }
    // Use the same scale across history pages, including earlier records.
    let track = row.slot(0.025, 0.76, 0.95, 0.12);
    page.frame.fill(track, 1., KEY);
    let mut bar = track;
    bar.size.x *= (entry.score as f32 / best.max(1) as f32).min(1.);
    bar.size.x = bar.size.x.max(2.);
    page.frame.fill(bar, 1., color);
    let suffix = if record { "  New best" } else { "" };
    page.node(
        "",
        &format!("{}  {score}  {change}{suffix}", entry.day),
        "text",
        row.0,
    );
}
