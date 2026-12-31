//! Only verified public records belong here. The viewer keeps their own account.
use super::*;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::interface::account) struct PublicProfile {
    nickname: String,
    total: usize,
    page: usize,
    pages: usize,
    source_edition: String,
    source_period: String,
    records: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    edition: String,
    title: String,
    place: usize,
    score: u64,
}

impl PublicProfile {
    pub(in crate::interface::account) fn return_board(&self) -> String {
        format!("edition:{}:{}", self.source_edition, self.source_period)
    }

    pub(in crate::interface::account) fn draw(&self, page: &mut Page, error: &str) {
        let layout = Layout::new(page);
        page.button(
            &format!("account:{}", self.return_board()),
            "Rankings",
            layout.slot(0., 0.88, 0.30, 0.11),
            false,
        );
        if !error.is_empty() {
            caption(page, error, layout.slot(0., 0.4, 1., 0.1), MUTED, 16.);
            return;
        }
        let heading = layout.slot(0., 0., 1., 0.09);
        page.frame.label(
            &self.nickname,
            heading,
            fitted(&self.nickname, heading, 24.),
            ICE,
        );
        page.node("", &self.nickname, "heading", heading);
        let summary = format!("All-time records   /   Ranked tables  {}", self.total);
        caption(page, &summary, layout.slot(0., 0.09, 1., 0.067), PAPER, 14.);
        for (index, record) in self.records.iter().take(4).enumerate() {
            let bounds = layout.slot(0., 0.18 + 0.171 * index as f32, 1., 0.155);
            record.draw(page, Layout(bounds));
        }
        pager(page, layout, self.page, self.pages, false, |i| {
            format!(
                "account:public:{}:{i}:{}:{}",
                self.nickname, self.source_edition, self.source_period
            )
        });
    }
}

impl Record {
    fn draw(&self, page: &mut Page, row: Layout) {
        let id = format!("account:edition:{}", self.edition);
        page.setting_row(&id, row.0, false);
        let rank = format!("World #{}", self.place);
        let score = format!("Verified best {}", points(self.score));
        let size = (row.0.size.y * 0.31).min(17.);
        page.frame
            .line(&self.title, row.slot(0.035, 0.04, 0.87, 0.46), size, PAPER);
        let rank_area = row.slot(0.035, 0.5, 0.29, 0.45);
        let score_area = row.slot(0.345, 0.5, 0.57, 0.45);
        page.frame
            .line(&rank, rank_area, fitted(&rank, rank_area, size), ICE);
        page.frame
            .line(&score, score_area, fitted(&score, score_area, size), SUN);
        page.frame
            .icon(Icon::Next, row.slot(0.95, 0.5, 0., 0.).origin, 15., ICE);
        page.node(
            &id,
            &format!("{}  {rank}  {score}", self.title),
            "button",
            row.0,
        );
    }
}
