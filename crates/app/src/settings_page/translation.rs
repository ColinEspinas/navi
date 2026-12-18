//! The card of the settings about translating pages: whether pages in
//! other languages offer it, the languages downloaded for it and where they
//! are kept, and what the user said about languages on sites.

use super::{SettingsPage, card, group::Group};
use crate::{
    setting_row::SettingRow, shell::Intent, translate_button::Act, translation::Translations,
};
use browser_core::translation::{Pair, SiteChoice, name_of};
use fndn::{Button, ButtonSize, ButtonVariant, Shape, Switch};
use gpui::{AnyElement, ElementId, IntoElement as _, div};

/// What the card says of the models kept.
#[derive(Clone, Debug, Default)]
pub struct TranslationReport {
    /// Each pair kept, with how many bytes its model takes.
    kept: Vec<(Pair, u64)>,
}

impl TranslationReport {
    pub fn of(translations: &Translations) -> Self {
        Self {
            kept: translations
                .kept()
                .iter()
                .filter_map(|model| Some((model.pair.clone()?, model.size())))
                .collect(),
        }
    }
}

/// A size in megabytes, as the settings say it.
fn megabytes(bytes: u64) -> String {
    let megabytes = (bytes as f64 / (1024. * 1024.)).round().max(1.);
    format!("{megabytes} MB")
}

impl SettingsPage {
    /// Says which models are kept for translating.
    pub fn translations(mut self, report: TranslationReport) -> Self {
        self.translations = report;
        self
    }

    pub(super) fn translation_card(&self) -> AnyElement {
        let offer = {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            Switch::new("offer-translation", self.settings.translation.offer).on_change(
                move |on, window, cx| {
                    let mut changed = settings.clone();
                    changed.translation.offer = on;
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                },
            )
        };
        let mut rows = vec![SettingRow::new(
            "Offer to translate",
            "Pages in other languages get a translate button in the address field. They're \
             translated on this computer, into your first preferred language.",
            offer,
        )];
        let report = &self.translations;
        if report.kept.is_empty() {
            rows.push(SettingRow::new(
                "Downloaded languages",
                "None yet. A language downloads from Mozilla the first time you translate \
                 from it, then works offline.",
                div(),
            ));
        } else {
            let on_intent = self.on_intent.clone();
            rows.push(SettingRow::new(
                "Downloaded languages",
                "In the translations folder of your profile. They work offline.",
                Button::new("open-translations-folder")
                    .label("Open folder")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Translation(Act::OpenFolder), window, cx)
                    }),
            ));
            for (pair, size) in &report.kept {
                let on_intent = self.on_intent.clone();
                let deleted = pair.clone();
                rows.push(
                    SettingRow::new(
                        pair.named(),
                        megabytes(*size),
                        Button::new(ElementId::Name(
                            format!("delete-model-{}", pair.key()).into(),
                        ))
                        .label("Delete")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(
                                Intent::Translation(Act::DeleteModel(deleted.clone())),
                                window,
                                cx,
                            )
                        }),
                    )
                    .dense(),
                );
            }
        }
        let choices: Vec<(String, String, SiteChoice)> = self
            .settings
            .translation
            .choices()
            .map(|(site, language, choice)| (site.to_string(), language.to_string(), choice))
            .collect();
        if !choices.is_empty() {
            rows.push(SettingRow::new(
                "Sites",
                "What you chose in the translate panel.",
                div(),
            ));
        }
        for (site, language, choice) in choices {
            let named = name_of(&language).unwrap_or(&language).to_string();
            let said = match choice {
                SiteChoice::Always => format!("Always translate {named}"),
                SiteChoice::Never => format!("Never translate {named}"),
            };
            let forget = {
                let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                let (site, language) = (site.clone(), language.clone());
                move |_: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
                    let mut changed = settings.clone();
                    changed.translation.forget(&site, &language);
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            };
            rows.push(
                SettingRow::new(
                    site.clone(),
                    said,
                    Button::new(ElementId::Name(
                        format!("forget-translation-{site}-{language}").into(),
                    ))
                    .label("Forget")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(forget),
                )
                .dense(),
            );
        }
        card(
            Group::new()
                .title("Translation")
                .description("Page text never leaves this computer."),
            rows,
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_said_in_megabytes() {
        assert_eq!(megabytes(38_200_311), "36 MB");
        assert_eq!(megabytes(10), "1 MB");
    }
}
