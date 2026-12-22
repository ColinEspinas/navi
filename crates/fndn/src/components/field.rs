//! fndn's field: the name of a control above it, and a line of help under
//! it.

use crate::{ActiveTheme as _, tokens};
use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

/// Between the label, the control and the help.
const GAP: f32 = 6.;

#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    label: SharedString,
    control: AnyElement,
    focus: Option<FocusHandle>,
    helper: Option<SharedString>,
    problem: Option<SharedString>,
}

impl Field {
    /// `label` names `control`: an input group, a password input.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            control: control.into_any_element(),
            focus: None,
            helper: None,
            problem: None,
        }
    }

    /// What has the keys of the control: a press on the label gives them to
    /// it.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Help under the control, read for its meaning.
    pub fn helper(mut self, helper: impl Into<SharedString>) -> Self {
        self.helper = Some(helper.into());
        self
    }

    /// What is wrong with what the control has, in red in place of the
    /// help.
    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(GAP))
            .child(
                // Only as wide as its text: the empty end of the row is not
                // something to press.
                div()
                    .id(self.id)
                    .flex()
                    .self_start()
                    .max_w_full()
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(self.label),
                    )
                    .when_some(self.focus, |label, focus| {
                        label.on_click(move |_, window, cx| window.focus(&focus, cx))
                    }),
            )
            .child(self.control)
            .when_some(
                match self.problem {
                    Some(problem) => Some((problem, colors.red)),
                    None => self.helper.map(|helper| (helper, colors.ink_2)),
                },
                |field, (said, color)| {
                    field.child(
                        div()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(color)
                            .child(said),
                    )
                },
            )
    }
}
