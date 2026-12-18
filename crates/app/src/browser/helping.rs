//! What the Claude helpers change in what the browser keeps: the name of a
//! download's file, when the user takes the one offered.

use super::Browser;
use browser_core::downloads::{DownloadId, DownloadState};
use gpui::Context;

impl Browser {
    /// Renames the file of a saved download `name`, in its folder, under a
    /// name no other file there has: the name it was given, or why it was
    /// not renamed.
    pub fn rename_download(
        &mut self,
        id: DownloadId,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let from = self
            .downloads
            .iter()
            .find(|download| {
                download.id() == id
                    && download.state() == DownloadState::Saved
                    && download.has_file()
            })
            .map(|download| download.path().to_path_buf())
            .ok_or("The file isn't there any more.")?;
        let folder = from.parent().ok_or("The file has no folder.")?;
        let to = self.downloads.place(folder, name, |path| path.exists());
        std::fs::rename(&from, &to).map_err(|error| {
            log::warn!("helpers: a download couldn't be renamed: {error}");
            "The file couldn't be renamed.".to_string()
        })?;
        self.downloads.renamed(id, to);
        self.profile.save_downloads(&self.downloads);
        cx.notify();
        Ok(self
            .downloads
            .iter()
            .find(|download| download.id() == id)
            .map(|download| download.name())
            .unwrap_or_else(|| name.to_string()))
    }
}
