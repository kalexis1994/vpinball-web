//! Keep all selection, review and cancellation state in the portable interface.
use super::{Interface, Page, Screen, model::bytes};
use crate::{Rect, theme::*, widgets};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Plan {
    filename: String,
    files: Vec<(String, u64)>,
    problem: String,
    download: bool,
}

#[derive(Default)]
enum Phase {
    #[default]
    Inspecting,
    Review,
    Saving(u64, u64),
    Saved(String, u64),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Export {
    plan: Plan,
    phase: Phase,
    return_page: usize,
    row: usize,
}

impl Interface {
    pub(super) fn prepare_export(&mut self, row: usize) -> Value {
        let Some(table) = self.model.catalog.tables.get(row) else {
            return Value::Null;
        };
        let effect = json!(["prepare-bundle", table.id]);
        self.export = Export {
            row,
            return_page: self.index,
            ..Default::default()
        };
        self.show(Screen::Export);
        effect
    }

    pub(super) fn save_export(&mut self) -> Value {
        if !matches!(self.export.phase, Phase::Review) || !self.export.plan.problem.is_empty() {
            return Value::Null;
        }
        self.export.phase = Phase::Saving(0, 0);
        self.focus("cancel");
        json!(["save-bundle"])
    }

    pub(super) fn close_export(&mut self) -> Value {
        let export = std::mem::take(&mut self.export);
        self.show(Screen::Content);
        self.index = export.return_page;
        self.focus(&format!("export:{}", export.row));
        json!(["close-bundle"])
    }

    pub(super) fn export_event(&mut self, data: Value) -> Result<(), String> {
        let value = &data[1];
        self.export.phase = match data[0].as_str() {
            Some("review") => {
                self.export.plan =
                    serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                self.focus(if self.export.plan.problem.is_empty() {
                    "save-bundle"
                } else {
                    "cancel"
                });
                Phase::Review
            }
            Some("progress") => {
                Phase::Saving(value.as_u64().unwrap_or(0), data[2].as_u64().unwrap_or(0))
            }
            Some("saved") => {
                self.focus("cancel");
                Phase::Saved(
                    value.as_str().unwrap_or_default().into(),
                    data[2].as_u64().unwrap_or(0),
                )
            }
            _ => Phase::Failed(value.as_str().unwrap_or("Export failed").into()),
        };
        Ok(())
    }
}

pub(super) fn draw(p: &mut Page, export: &Export, index: usize) {
    p.modal = true;
    p.header();
    p.nodes.last_mut().unwrap().label = "Back to content".into();
    let col = p.column();
    let x = col.origin.x;
    let w = col.size.x;
    let bottom = p.frame.size.y - 62.;
    let plan = &export.plan;
    let mut close = "Cancel";
    let mut save = false;
    let total: u64 = plan.files.iter().map(|(_, size)| size).sum();
    p.text(&plan.filename, Rect::new(x, 92., w, 25.), PAPER);
    let line = Rect::new(x, 121., w, 25.);
    match &export.phase {
        Phase::Inspecting => p.text("Checking files…", line, ICE),
        Phase::Review => {
            if plan.problem.is_empty() {
                save = true;
                p.text(
                    &format!(
                        "{} files · {} before compression",
                        plan.files.len(),
                        bytes(total)
                    ),
                    line,
                    MINT,
                );
            } else {
                close = "Close";
                p.text(&plan.problem, line, SUN);
            }
            p.start_body();
            let capacity = ((bottom - 192.) / 40.).max(1.) as usize;
            let visible = p.page_range(index, plan.files.len(), capacity);
            for (row, i) in visible.enumerate() {
                let (name, size) = &plan.files[i];
                let y = 152. + row as f32 * 40.;
                widgets::plate(&mut p.frame, Rect::new(x, y, w, 36.), 6., PANEL);
                p.text(name, Rect::new(x + 10., y, w - 108., 36.), PAPER);
                p.text(&bytes(*size), Rect::new(x + w - 94., y, 90., 36.), ICE);
            }
            p.pager(Rect::new(x, bottom - 42., w, 36.));
        }
        Phase::Saving(read, written) => {
            let progress = (*read as f32 / total.max(1) as f32).min(1.);
            p.text(
                &format!(
                    "Saving · {:.0}% · {} written",
                    progress * 100.,
                    bytes(*written)
                ),
                line,
                ICE,
            );
            widgets::meter(&mut p.frame, Rect::new(x, 164., w, 14.), progress);
        }
        Phase::Saved(name, size) => {
            close = "Done";
            let status = if plan.download {
                "Download started"
            } else {
                "Bundle saved"
            };
            p.text(&format!("{status} · {}", bytes(*size)), line, MINT);
            p.text(name, Rect::new(x, 151., w, 26.), PAPER);
            if plan.download {
                p.text(
                    "Wait for the download before closing.",
                    Rect::new(x, 184., w, 30.),
                    SUN,
                );
            }
        }
        Phase::Failed(reason) => {
            close = "Close";
            p.text("Export failed", line, SUN);
            p.text(reason, Rect::new(x, 151., w, 40.), PAPER);
        }
    }
    p.button(
        "cancel",
        close,
        Rect::new(x, bottom, if save { w * 0.36 } else { w }, 44.),
        false,
    );
    if save {
        p.button(
            "save-bundle",
            if plan.download {
                "Download"
            } else {
                "Save Bundle"
            },
            Rect::new(x + w * 0.39, bottom, w * 0.61, 44.),
            true,
        );
    }
}
