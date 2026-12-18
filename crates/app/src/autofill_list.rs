//! The list of saved addresses or cards under a field of a form: the user
//! went into a field that asks for one, and the browser offers what it has,
//! to fill the form with the one they choose.
//!
//! It is the login list's panel (see [`crate::login_list`]): an option row
//! for each address or card, what it is known by and a line of where or
//! when, then, after a rule, a row that opens the page where they are kept.
//! A card shows its last four digits only. It keeps nothing: the shell says
//! what is in it and hears what is chosen.

use crate::login_list::{BoundsHandler, MAX_WIDTH, MIN_WIDTH, PressHandler, RADIUS, RowHandler};
use browser_core::autofill::Kind;
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, OptionRow, elevation, tokens,
};
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, canvas, div, prelude::FluentBuilder as _, px,
};

/// One saved address or card, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub title: SharedString,
    pub description: SharedString,
}

#[derive(IntoElement)]
pub struct AutofillList {
    kind: Kind,
    suggestions: Vec<Suggestion>,
    width: f32,
    highlighted: Option<usize>,
    on_choose: RowHandler,
    on_point: RowHandler,
    on_press: PressHandler,
    on_bounds: BoundsHandler,
}

impl AutofillList {
    /// `on_choose` is told the row chosen: a suggestion's place, or the
    /// number of suggestions for the row that opens their page.
    /// `on_press` is told as soon as the pointer goes down in the list,
    /// before the page hears its field was left.
    pub fn new(
        kind: Kind,
        suggestions: Vec<Suggestion>,
        field_width: f32,
        on_choose: RowHandler,
        on_point: RowHandler,
        on_press: PressHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            kind,
            suggestions,
            width: field_width.clamp(MIN_WIDTH, MAX_WIDTH),
            highlighted: None,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        }
    }

    pub fn highlighted(mut self, row: Option<usize>) -> Self {
        self.highlighted = row;
        self
    }
}

/// What the last row says: where the user manages what is listed.
pub fn manage_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Address => "Manage addresses",
        Kind::Card => "Manage cards",
    }
}

impl RenderOnce for AutofillList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let on_point = self.on_point.clone();
        let glyph = match self.kind {
            Kind::Address => IconName::MapPin,
            Kind::Card => IconName::CreditCard,
        };
        let mut list = GlideList::new("autofill-list-rows", px(OptionRow::HEIGHT_MD))
            .radius(px(OptionRow::RADIUS))
            .rule_bleed(px(tokens::SPACE_1))
            .highlighted(self.highlighted)
            .on_point(move |row, window, cx| on_point(row, window, cx));
        for (at, suggestion) in self.suggestions.iter().enumerate() {
            let on_choose = self.on_choose.clone();
            let row = OptionRow::new(("autofill", at), suggestion.title.clone())
                .height(OptionRow::HEIGHT_MD)
                .leading(Icon::new(glyph).size(px(14.)))
                .when(!suggestion.description.is_empty(), |row| {
                    row.description(suggestion.description.clone())
                })
                .on_click(move |_, window, cx| on_choose(at, window, cx));
            list = list.row(("autofill-slot", at), row);
        }
        let manage = self.suggestions.len();
        let on_choose = self.on_choose.clone();
        list = list.rule().row(
            "autofill-manage-slot",
            OptionRow::new("autofill-manage", manage_label(self.kind))
                .height(OptionRow::HEIGHT_MD)
                .leading(Icon::new(IconName::SlidersHorizontal).size(px(14.)))
                .on_click(move |_, window, cx| on_choose(manage, window, cx)),
        );
        let on_bounds = self.on_bounds;
        let on_press = self.on_press;
        div()
            .id("autofill-list")
            .occlude()
            .relative()
            .w(px(self.width))
            .p(px(tokens::SPACE_1))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated_around(px(RADIUS), elevation(shadows.raised))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| on_press(window, cx))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_row_names_what_is_listed() {
        assert_eq!(manage_label(Kind::Address), "Manage addresses");
        assert_eq!(manage_label(Kind::Card), "Manage cards");
    }
}
