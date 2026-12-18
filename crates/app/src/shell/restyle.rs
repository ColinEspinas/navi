//! Restyling the site of the page in view, from the panel over its corner:
//! what the user asks of the panel is made here, kept as the site's
//! restyle mod (see [`browser_core::restyle`]), and followed by every page
//! of the site at once, as any mod's styles are.
//!
//! Picking a part to hide runs a script in the page (`restyle_pick.js`)
//! that outlines what is under the pointer and tells what was clicked; it
//! is asked again for each next part, until the user is done or the page
//! goes elsewhere.

use super::{Shell, pages};
use crate::{
    page_area::Floating,
    page_calls,
    pages::Over,
    restyle_panel::{Ask, AskHandler, BoundsHandler, RADIUS, RestylePanel},
};
use browser_core::{
    TabId,
    restyle::{self, Kept, Restyle, Step},
};
use engine::PageEvent;
use gpui::{App, Context, IntoElement as _, WeakEntity, Window, px};
use serde_json::Value;
use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    rc::Rc,
};

/// The picker, in the page: see the file.
const PICK: &str = include_str!("../restyle_pick.js");
/// What ends picking in the page.
const STOP_PICKING: &str = "void globalThis[Symbol.for('navi.restyle.picker')]?.stop()";

/// The restyle panel of a window, while it is open.
#[derive(Default)]
pub(super) struct Restyling {
    open: Option<Open>,
    /// Counts the panels opened: what the page tells a panel that was
    /// closed since is not heard.
    turn: u64,
}

struct Open {
    tab: TabId,
    site: String,
    restyle: Restyle,
    picking: bool,
    /// What was just done, or what is wrong (`true`), said in the panel.
    note: Option<(String, bool)>,
}

impl Shell {
    /// Opens the restyle panel over the page in view, or closes it.
    pub(super) fn toggle_restyle(&mut self, cx: &mut Context<Self>) {
        if self.restyling.open.is_some() {
            return self.close_restyle();
        }
        let Some(tab) = self.session.in_view().filter(|tab| tab.has_working_page()) else {
            return;
        };
        let tab_id = tab.id();
        let Some(site) = restyle::site_for(tab.url()) else {
            return self.tell(tab_id, "Only sites of the web can be restyled", cx);
        };
        if self.browser.read(cx).is_in_safe_mode() {
            return self.tell(tab_id, "Restyles are off in safe mode", cx);
        }
        let (restyle, problem) = match self.mods_folder(cx) {
            Ok(folder) => match restyle::load(&folder, &site) {
                Ok(restyle) => (restyle, None),
                Err(kept) => (Restyle::default(), Some(kept.to_string())),
            },
            Err(error) => (Restyle::default(), Some(error.to_string())),
        };
        self.restyling.turn += 1;
        self.restyling.open = Some(Open {
            tab: tab_id,
            site,
            restyle,
            picking: false,
            note: problem.map(|problem| (problem, true)),
        });
        self.bar = None;
    }

    /// Closes the restyle panel, and ends picking in the page.
    pub(super) fn close_restyle(&mut self) {
        if let Some(open) = self.restyling.open.take() {
            if open.picking {
                self.stop_picking(open.tab);
            }
            self.restyling.turn += 1;
        }
        self.pages.set_overlay(Over::Restyle, None, 1.);
    }

    /// Whether the restyle panel is open: Escape, which the page made
    /// nothing of, closes it.
    pub(super) fn is_restyling(&self) -> bool {
        self.restyling.open.is_some()
    }

    fn stop_picking(&self, tab: TabId) {
        let done = page_calls::evaluate(&self.engine, pages::page_of(tab), STOP_PICKING);
        // Nothing is waited for: what picking told last ends it.
        drop(done);
    }

    fn mods_folder(&self, cx: &App) -> io::Result<PathBuf> {
        self.browser.read(cx).mods().folder().map(Path::to_path_buf)
    }

    /// A page tells what happened in it: one that goes elsewhere is done
    /// with picking.
    pub(super) fn restyle_page_event(&mut self, tab: TabId, event: &PageEvent) {
        if let (Some(open), PageEvent::NewDocument) = (&mut self.restyling.open, event)
            && open.tab == tab
        {
            open.picking = false;
        }
    }

    /// Does what the user asked of the panel.
    pub(super) fn restyle_asked(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.restyling.open else {
            return;
        };
        let tab = open.tab;
        let mut changed = true;
        match ask {
            Ask::Close => {
                self.close_restyle();
                changed = false;
            }
            Ask::Pick => {
                if !open.picking {
                    open.picking = true;
                    self.pick_next(cx);
                }
                changed = false;
            }
            Ask::StopPicking => {
                if std::mem::take(&mut open.picking) {
                    self.stop_picking(tab);
                }
                changed = false;
            }
            Ask::Unhide(at) => {
                if at < open.restyle.hidden.len() {
                    open.restyle.hidden.remove(at);
                }
            }
            Ask::Colors(colors) => open.restyle.colors = colors,
            Ask::Tint(hue) => open.restyle.tint = hue,
            Ask::Font(font) => open.restyle.font = font,
            Ask::Size { larger } => open.restyle.size = open.restyle.size_stepped(larger),
            Ask::EditCss => {
                if open.restyle.css.trim().is_empty() {
                    open.restyle.css = format!("/* CSS for {} */\n", open.site);
                }
                if self.keep_restyle(cx) {
                    self.edit_restyle_css(cx);
                }
                changed = false;
            }
            Ask::Share => {
                self.share_restyle(cx);
                changed = false;
            }
            Ask::TurnOn(on) => {
                let id = restyle::mod_id(&open.site);
                let mut settings = self.browser.read(cx).settings().clone();
                settings.set_mod_on(&id, on);
                self.change_settings(settings, cx);
                changed = false;
            }
            Ask::Delete => {
                let site = open.site.clone();
                open.restyle = Restyle::default();
                match self
                    .mods_folder(cx)
                    .map_err(Kept::Io)
                    .and_then(|folder| restyle::remove(&folder, &site))
                {
                    Ok(()) => {
                        self.browser
                            .update(cx, |browser, cx| browser.reload_mods(cx));
                        self.restyle_note(Some(("Restyle deleted".to_string(), false)));
                    }
                    Err(kept) => self.restyle_note(Some((kept.to_string(), true))),
                }
                changed = false;
            }
        }
        if changed {
            self.keep_restyle(cx);
        }
        self.settle(window, cx);
        cx.notify();
    }

    fn restyle_note(&mut self, note: Option<(String, bool)>) {
        if let Some(open) = &mut self.restyling.open {
            open.note = note;
        }
    }

    /// Keeps the restyle as it is now, as its site's mod, and has the pages
    /// follow it. Whether it was kept.
    fn keep_restyle(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = &self.restyling.open else {
            return false;
        };
        let (site, restyle) = (open.site.clone(), open.restyle.clone());
        let kept = self
            .mods_folder(cx)
            .map_err(Kept::Io)
            .and_then(|folder| restyle::save(&folder, &site, &restyle));
        if let Err(kept) = kept {
            log::error!("the restyle of {site} could not be kept: {kept}");
            self.restyle_note(Some((kept.to_string(), true)));
            return false;
        }
        self.restyle_note(None);
        // A change made to a restyle that was off is meant to be seen.
        let id = restyle::mod_id(&site);
        let settings = self.browser.read(cx).settings();
        if !restyle.is_empty() && settings.mods_switched().off.contains(&id) {
            let mut settings = settings.clone();
            settings.set_mod_on(&id, true);
            self.change_settings(settings, cx);
        }
        self.browser
            .update(cx, |browser, cx| browser.reload_mods(cx));
        true
    }

    /// Opens the restyle's stylesheet in the program the system has for
    /// CSS: what is saved there is followed within a second.
    fn edit_restyle_css(&self, cx: &mut Context<Self>) {
        let Some(open) = &self.restyling.open else {
            return;
        };
        if let Ok(folder) = self.mods_folder(cx) {
            let stylesheet = restyle::folder(&folder, &open.site).join(restyle::STYLESHEET);
            cx.open_with_system(&stylesheet);
        }
    }

    /// Puts the restyle's mod in a `.zip` file in the downloads, as a mod
    /// is added from a link, and shows it there.
    fn share_restyle(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.restyling.open else {
            return;
        };
        let id = restyle::mod_id(&open.site);
        let zipped = self.mods_folder(cx).and_then(|folder| {
            let downloads = self.browser.read(cx).profile().downloads_directory();
            fs::create_dir_all(&downloads)?;
            let into = free_path(&downloads, &id, "zip");
            zip_mod(&folder.join(&id), &into)?;
            Ok(into)
        });
        match zipped {
            Ok(into) => {
                cx.reveal_path(&into);
                let name = into
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.restyle_note(Some((format!("Saved {name} in Downloads"), false)));
            }
            Err(error) => {
                log::error!("the restyle {id} could not be zipped: {error}");
                self.restyle_note(Some((format!("Couldn't save the file: {error}"), true)));
            }
        }
    }

    /// Has the page tell the next part the user picks.
    fn pick_next(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.restyling.open else {
            return;
        };
        let turn = self.restyling.turn;
        let picked = page_calls::evaluate(&self.engine, pages::page_of(open.tab), PICK);
        cx.spawn(async move |shell, cx| {
            let picked = picked.await;
            let _ = shell.update(cx, |shell, cx| shell.picked(turn, picked, cx));
        })
        .detach();
    }

    /// The page told what the user picked, or that picking ended.
    fn picked(&mut self, turn: u64, picked: Result<Value, String>, cx: &mut Context<Self>) {
        if self.restyling.turn != turn {
            return;
        }
        let Some(open) = &mut self.restyling.open else {
            return;
        };
        if !open.picking {
            return;
        }
        let part = match picked {
            Ok(value) => value.get("picked").cloned(),
            Err(error) => {
                log::debug!("picking ended: {error}");
                None
            }
        };
        let Some(part) = part else {
            open.picking = false;
            cx.notify();
            return;
        };
        let steps: Vec<Step> = part
            .get("steps")
            .cloned()
            .and_then(|steps| serde_json::from_value(steps).ok())
            .unwrap_or_default();
        let label = part
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if let Some(selector) = restyle::selector(&steps)
            && open.restyle.hide(selector, label)
        {
            self.keep_restyle(cx);
        }
        self.pick_next(cx);
        cx.notify();
    }

    /// The panel, over the page of `tab` when it is open for it. A panel
    /// open for a tab no longer in view is closed.
    pub(super) fn restyle_floating(
        &mut self,
        shell: WeakEntity<Shell>,
        cx: &App,
    ) -> Option<(TabId, Floating)> {
        let open = self.restyling.open.as_ref()?;
        let in_view = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())
            .map(|tab| tab.id());
        if in_view != Some(open.tab) || self.find == Some(open.tab) {
            self.close_restyle();
            return None;
        }
        let mods = self.browser.read(cx).mods().mods();
        let id = restyle::mod_id(&open.site);
        let kept = mods.list().iter().find(|one| one.id() == id);
        let on_ask: AskHandler = Rc::new({
            let shell = shell.clone();
            move |ask, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.restyle_asked(ask, window, cx));
            }
        });
        let on_bounds: BoundsHandler = Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell: &mut Shell, _| {
                if shell.restyling.open.is_some() {
                    shell
                        .pages
                        .set_overlay(Over::Restyle, Some((bounds, px(RADIUS))), scale);
                }
            });
        });
        let panel = RestylePanel::new(open.site.clone(), open.restyle.clone(), on_ask, on_bounds)
            .kept(kept.is_some(), kept.is_some_and(|one| one.is_on()))
            .picking(open.picking)
            .note(open.note.clone());
        Some((
            open.tab,
            Floating {
                element: panel.into_any_element(),
                // It comes at once, as what a key opens does.
                shown: 1.,
            },
        ))
    }
}

/// A path in `folder` for a file named `name` with `extension` that is not
/// taken: `name-2`, `name-3`... after the first.
fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut count = 2;
    while path.exists() {
        path = folder.join(format!("{name}-{count}.{extension}"));
        count += 1;
    }
    path
}

/// Puts the files of the mod in `folder` into the `.zip` file `into`, at
/// its root, as a mod added from a link has them: not what the browser
/// writes beside a mod, its problem and where it came from.
fn zip_mod(folder: &Path, into: &Path) -> io::Result<()> {
    let mut names: Vec<String> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| !name.starts_with('.') && name != "mod.error" && !name.ends_with(".writing"))
        .collect();
    names.sort();
    let mut archive = zip::ZipWriter::new(fs::File::create(into)?);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for name in names {
        let bytes = fs::read(folder.join(&name))?;
        archive
            .start_file(name, options)
            .map_err(io::Error::other)?;
        archive.write_all(&bytes)?;
    }
    archive.finish().map_err(io::Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn a_restyle_is_shared_as_a_zip_of_its_mod() {
        let mods = tempfile::tempdir().expect("a folder");
        let mut restyle = Restyle::default();
        restyle.hide("#promo".to_string(), "Promo");
        restyle::save(mods.path(), "example.com", &restyle).expect("kept");
        let folder = restyle::folder(mods.path(), "example.com");
        fs::write(folder.join("mod.error"), "old").expect("a problem");

        let into = free_path(mods.path(), "restyle-example-com", "zip");
        zip_mod(&folder, &into).expect("zipped");
        assert_eq!(
            free_path(mods.path(), "restyle-example-com", "zip"),
            mods.path().join("restyle-example-com-2.zip")
        );

        let mut archive =
            zip::ZipArchive::new(fs::File::open(&into).expect("the zip")).expect("readable");
        let mut names: Vec<String> = archive
            .file_names()
            .map(|name| name.expect("a name").to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["mod.json", "restyle.css"]);
        let mut stylesheet = String::new();
        archive
            .by_name("restyle.css")
            .expect("the stylesheet")
            .read_to_string(&mut stylesheet)
            .expect("read");
        assert_eq!(Restyle::read(&stylesheet), Some(restyle));
    }
}
