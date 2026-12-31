//! Background jobs own only transferable resources. The game remains on
//! the render thread for script initialization and the final scene binding.
use super::{Application, Session};
use crate::session::PreparedTable;
use serde_json::Value;
use std::{
    io::{self, Error},
    path::PathBuf,
    thread::{Builder, JoinHandle},
};
use vpw_render::table_renderer::UploadedTable;

pub(super) enum Loading {
    Reading(JoinHandle<Result<PreparedTable, String>>),
    Uploading(Box<Session>, JoinHandle<UploadedTable>),
}

fn worker(name: &str) -> Builder {
    Builder::new().name(name.to_owned()).stack_size(16 << 20)
}

impl Application {
    pub(super) fn begin_loading(&mut self, path: PathBuf) -> io::Result<()> {
        let root = self.root.clone();
        self.loading = Some(Loading::Reading(
            worker("Read table").spawn(move || PreparedTable::read(&path, Some(&root)))?,
        ));
        Ok(())
    }

    pub(super) fn poll_loading(&mut self) -> io::Result<()> {
        let ready = match &self.loading {
            Some(Loading::Reading(job)) => job.is_finished(),
            Some(Loading::Uploading(_, job)) => job.is_finished(),
            None => false,
        };
        if !ready {
            return Ok(());
        }
        match self.loading.take().unwrap() {
            Loading::Reading(job) => {
                let prepared = job
                    .join()
                    .map_err(|_| Error::other("Table reader stopped"))?
                    .map_err(Error::other)?;
                let (session, scene) =
                    Session::open(prepared, &self.root.join("scripts")).map_err(Error::other)?;
                let upload = self.renderer.prepare_upload(scene, session.game.parts());
                self.loading = Some(Loading::Uploading(
                    Box::new(session),
                    worker("Upload table").spawn(upload)?,
                ));
                self.ui.state.model.progress = "Preparing graphics".into();
                self.ui
                    .dispatch("blur", Value::Null)
                    .map_err(Error::other)?;
            }
            Loading::Uploading(mut session, job) => {
                let uploaded = job
                    .join()
                    .map_err(|_| Error::other("Table upload stopped"))?;
                self.ui.state.model.integrated_score = session.integrated_score();
                self.ui.state.model.backglass_aspect =
                    self.renderer.install_game(uploaded, session.game.parts());
                session.paint(&mut self.renderer, 0, true);
                self.session = Some(*session);
                self.resolution = Default::default();
                self.bar_environment = false;
                self.settings();
                self.ui
                    .dispatch("game", Value::Null)
                    .map_err(Error::other)?;
                self.last_ms = None;
            }
        }
        Ok(())
    }
}
