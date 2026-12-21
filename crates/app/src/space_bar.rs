//! The spaces of a window as its lists of tabs show them: the row of their
//! marks at the foot of the sidebar, which goes from one to another, and
//! the way a list of tabs turns to the space shown.
//!
//! A mark is the space's icon, tinted with its colour when it has one. The
//! mark of the space shown is pressed; each is named by its tooltip. The
//! row ends with the button that makes a space. A tab carried over the mark
//! of another space lights it, and let go there goes to that space. When
//! the marks and that
//! button do not all fit, the row keeps the first marks, the one of the
//! space shown among them, and ends with a button that opens the menu of
//! all the spaces instead, where a space is made too. Folded to a rail, the
//! sidebar keeps the mark of the space shown alone, where the first mark
//! is: the others fade as the texts of the sidebar do.
//!
//! Where there is no sidebar, the tab strip starts with the mark of the
//! space shown alone, which opens the menu of the spaces: see [`menu`].
//!
//! The other button on a mark, wherever it is, opens the menu of that
//! space, which edits or deletes it without going to it: see [`mark_menu`].
//!
//! When another space is shown, the tabs of a list come in from the side
//! that space is on, a short way, as they fade in: those of the space left
//! are gone at once. Under reduced motion they only fade. Two fingers
//! swiped sideways on the sidebar go to the space beside: see
//! [`space_swipe`](crate::space_swipe).

use crate::{
    context_menu::{self, Action, Item},
    shell::{Intent, IntentHandler},
    space_swipe::GoTo,
    tab_drag,
};
use browser_core::{Command, Session, SpaceColor, SpaceIcon, SpaceId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Shape, Theme,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, Bounds, Div, ElementId, Global, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, RenderOnce, Rgba, SharedString, Styled as _, Window, WindowId, div,
    prelude::FluentBuilder as _, px,
};
use std::collections::HashMap;

/// The side of a mark: as large as the sidebar's other buttons.
pub const MARK: f32 = 28.;
/// Between two marks, as between the toggles of a group.
const MARK_GAP: f32 = 2.;
/// From the start of one mark to the start of the next.
const MARK_PITCH: f32 = MARK + MARK_GAP;

/// What the row of marks shows in its room.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    /// The places of the spaces whose marks show, in their order.
    marks: Vec<usize>,
    /// The row ends with the button that opens the menu of all the spaces,
    /// rather than the one that makes a space.
    more: bool,
}

/// What a row with room for `slots` buttons shows of `count` spaces, the
/// one at `shown` being shown: all of them and the button that makes one
/// when they fit, or else as many of the first as leave the last slot to
/// the menu's button, the mark of the space shown taking the last of their
/// places when it is not among them.
fn row_of(count: usize, shown: usize, slots: usize) -> Row {
    if count < slots {
        return Row {
            marks: (0..count).collect(),
            more: false,
        };
    }
    let room = slots.saturating_sub(1).max(1);
    let mut marks: Vec<usize> = (0..room).collect();
    if shown >= room {
        marks[room - 1] = shown;
    }
    Row { marks, more: true }
}

/// The picture of a space's icon among fndn's.
pub fn icon_of(icon: SpaceIcon) -> IconName {
    match icon {
        SpaceIcon::House => IconName::House,
        SpaceIcon::Folder => IconName::Folder,
        SpaceIcon::Users => IconName::Users,
        SpaceIcon::Code => IconName::Code,
        SpaceIcon::Article => IconName::Article,
        SpaceIcon::ChatCircle => IconName::ChatCircle,
        SpaceIcon::Palette => IconName::Palette,
        SpaceIcon::Lightbulb => IconName::Lightbulb,
        SpaceIcon::RocketLaunch => IconName::RocketLaunch,
        SpaceIcon::Star => IconName::Star,
        SpaceIcon::Heart => IconName::Heart,
        SpaceIcon::Sun => IconName::Sun,
        SpaceIcon::Moon => IconName::Moon,
    }
}

/// What an icon is called where it is offered.
pub fn icon_label(icon: SpaceIcon) -> &'static str {
    match icon {
        SpaceIcon::House => "House",
        SpaceIcon::Folder => "Folder",
        SpaceIcon::Users => "People",
        SpaceIcon::Code => "Code",
        SpaceIcon::Article => "Article",
        SpaceIcon::ChatCircle => "Chat",
        SpaceIcon::Palette => "Palette",
        SpaceIcon::Lightbulb => "Light bulb",
        SpaceIcon::RocketLaunch => "Rocket",
        SpaceIcon::Star => "Star",
        SpaceIcon::Heart => "Heart",
        SpaceIcon::Sun => "Sun",
        SpaceIcon::Moon => "Moon",
    }
}

/// The colour of fndn's palette a space's mark is tinted with: the hue of
/// its tags, which reads on the sidebar in either mode.
pub fn color_of(color: SpaceColor, theme: &Theme) -> Rgba {
    let colors = theme.colors();
    match color {
        SpaceColor::Blue => colors.tag_blue,
        SpaceColor::Cyan => colors.tag_cyan,
        SpaceColor::Green => colors.tag_green,
        SpaceColor::Yellow => colors.tag_yellow,
        SpaceColor::Orange => colors.tag_orange,
        SpaceColor::Red => colors.tag_red,
        SpaceColor::Pink => colors.tag_pink,
        SpaceColor::Purple => colors.tag_purple,
    }
}

/// What a list shows of a space.
#[derive(Clone, Debug, PartialEq)]
pub struct SpaceFace {
    pub id: SpaceId,
    pub name: SharedString,
    pub icon: SpaceIcon,
    pub color: Option<SpaceColor>,
}

/// The spaces of a window, and which of them is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Spaces {
    pub faces: Vec<SpaceFace>,
    /// The place of the space shown among them.
    pub shown: usize,
    /// The window has a row of marks: a private window has no spaces to go
    /// between, its tabs being one set.
    pub switcher: bool,
    /// A menu is open: a mark asks for its own through it, and shows no
    /// tooltip under it.
    pub under_menu: bool,
}

impl Spaces {
    pub fn of(session: &Session) -> Self {
        let faces: Vec<SpaceFace> = session
            .spaces()
            .iter()
            .map(|space| SpaceFace {
                id: space.id(),
                name: space.name().to_string().into(),
                icon: space.icon(),
                color: space.color(),
            })
            .collect();
        let shown_id = session.shown_space_id();
        Self {
            shown: faces
                .iter()
                .position(|face| face.id == shown_id)
                .unwrap_or(0),
            faces,
            switcher: !session.is_private(),
            under_menu: false,
        }
    }

    pub fn shown_id(&self) -> Option<SpaceId> {
        self.faces.get(self.shown).map(|face| face.id)
    }
}

/// A button that the card naming a space can stand by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// The button that makes a space, at the end of the row of marks.
    NewSpace,
    /// The button that opens the menu of all the spaces, in its place when
    /// the marks do not all fit.
    AllSpaces,
    /// The mark of this space: in the row, or alone at the start of the tab
    /// strip for the space shown.
    Space(SpaceId),
}

/// Where the triggers of each window are drawn: in the frame being drawn,
/// and in the last whole frame. And the one whose card is open.
#[derive(Default)]
struct Triggers {
    drawing: HashMap<WindowId, HashMap<Trigger, Bounds<Pixels>>>,
    drawn: HashMap<WindowId, HashMap<Trigger, Bounds<Pixels>>>,
    open: HashMap<WindowId, Trigger>,
}

impl Global for Triggers {}

/// Has `place`, which holds the button of `trigger` alone, say where the
/// button is each time it is drawn.
fn noted(place: Div, trigger: Trigger) -> Div {
    place.on_children_prepainted(move |bounds, window, cx| {
        if let Some(bounds) = bounds.first() {
            let window = window.window_handle().window_id();
            cx.default_global::<Triggers>()
                .drawing
                .entry(window)
                .or_default()
                .insert(trigger, *bounds);
        }
    })
}

/// Starts a frame of the window: what was drawn in the last is kept as
/// where the triggers are, and only what is drawn again in this one will
/// be. Called once a frame, before anything is drawn.
pub fn start_frame(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let open: Vec<WindowId> = cx
        .windows()
        .iter()
        .map(|window| window.window_id())
        .collect();
    let triggers = cx.default_global::<Triggers>();
    let drawn = triggers.drawing.remove(&id).unwrap_or_default();
    triggers.drawn.insert(id, drawn);
    // A window that closed has nothing more to say.
    triggers.drawing.retain(|window, _| open.contains(window));
    triggers.drawn.retain(|window, _| open.contains(window));
    triggers.open.retain(|window, _| open.contains(window));
}

/// Where `trigger` was in the last frame of the window, if it was drawn.
pub fn drawn(trigger: Trigger, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    cx.try_global::<Triggers>()?
        .drawn
        .get(&window.window_handle().window_id())?
        .get(&trigger)
        .copied()
}

/// Says which trigger the card stands by while it is open, or that it is
/// closed: that button stays pressed meanwhile, as an open popover's
/// trigger does.
pub fn set_open(trigger: Option<Trigger>, window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let open = &mut cx.default_global::<Triggers>().open;
    match trigger {
        Some(trigger) => open.insert(id, trigger),
        None => open.remove(&id),
    };
}

/// The trigger whose card is open in the window.
fn open_in(window: &Window, cx: &App) -> Option<Trigger> {
    cx.try_global::<Triggers>()?
        .open
        .get(&window.window_handle().window_id())
        .copied()
}

/// What a list keeps of the space it last showed.
#[derive(Default)]
struct Shown {
    space: Option<SpaceId>,
    place: usize,
    /// How many times the space shown changed, which names the motion of
    /// each change.
    turns: u64,
    /// Which side the tabs of the last space came from: 1 from the end, -1
    /// from the start.
    side: f32,
}

/// How far a list of tabs is through turning to the space shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// How much of the tabs shows, from 0 to 1.
    pub fade: f32,
    /// How far from their place along the list's cross axis the tabs are.
    pub shift: f32,
}

impl Turn {
    /// A list at rest on its space.
    pub const STILL: Turn = Turn {
        fade: 1.,
        shift: 0.,
    };
}

/// Where the list named `key` is in turning to the space it shows,
/// `spaces.shown`. The first space a list shows is there at once, and so
/// is one a swipe went to, `quiet`: the swipe moves the list itself.
pub fn turning(
    key: &'static str,
    spaces: &Spaces,
    quiet: bool,
    window: &mut Window,
    cx: &mut App,
) -> Turn {
    let Some(space) = spaces.shown_id() else {
        return Turn::STILL;
    };
    let place = spaces.shown;
    let shown = window.use_keyed_state(key, cx, |_, _| Shown::default());
    let turns = shown.update(cx, |shown, _| {
        if shown.space.is_some_and(|before| before != space) && !quiet {
            shown.turns += 1;
            shown.side = if place >= shown.place { 1. } else { -1. };
        }
        shown.space = Some(space);
        shown.place = place;
        shown.turns
    });
    if turns == 0 {
        return Turn::STILL;
    }
    let side = shown.read(cx).side;
    let named = |what: &'static str| ElementId::NamedInteger(format!("{key}-{what}").into(), turns);
    Turn {
        fade: motion::follow_from(named("fade"), 0., 1., Timing::BASE, window, cx),
        shift: motion::follow_from(
            named("shift"),
            side * tokens::MOTION_ENTER_SHIFT,
            0.,
            Timing::MOVE,
            window,
            cx,
        ),
    }
}

/// The key of what a list keeps of the tabs of the space it shows: each
/// space has its own, so that the tabs of another space are not taken for
/// tabs that open, nor those left for tabs that close.
pub fn keyed(key: &'static str, spaces: &Spaces) -> ElementId {
    let space = spaces.shown_id().map_or(0, SpaceId::as_u64);
    ElementId::NamedInteger(key.into(), space)
}

/// The menu of the spaces of a window, where no row of marks shows them:
/// each space to go to, as a radio option chosen for the space shown, then
/// the commands that make and change them.
pub fn menu(spaces: &Spaces) -> Vec<Vec<Item>> {
    let go = spaces
        .faces
        .iter()
        .enumerate()
        .map(|(place, face)| {
            Item::new(face.name.clone(), Action::ShowSpace(face.id)).radio(place == spaces.shown)
        })
        .collect();
    let change = [
        Command::NewSpace,
        Command::RenameSpace,
        Command::DeleteSpace,
    ]
    .into_iter()
    .map(|command| {
        // The last space stays.
        let can = command != Command::DeleteSpace || spaces.faces.len() > 1;
        Item::new(command.label(), Action::Run(command)).enabled(can)
    })
    .collect();
    // What the space holds that the user makes from here.
    let make = [Command::NewFolder, Command::NewLiveFolder]
        .into_iter()
        .map(|command| Item::new(command.label(), Action::Run(command)))
        .collect();
    vec![go, change, make]
}

/// The menu of one space, asked for on its mark: what changes that space,
/// whichever is shown. The last space stays.
pub fn mark_menu(spaces: &Spaces) -> Vec<Vec<Item>> {
    vec![
        vec![Item::new("Edit space…", Action::EditSpace)],
        vec![Item::new("Delete space", Action::DeleteSpace).enabled(spaces.faces.len() > 1)],
    ]
}

/// Has the place of the mark of `space` ask for the menu of that space
/// with the pointer's other button.
fn asking_menu(place: Div, space: SpaceId, under_menu: bool, on_intent: IntentHandler) -> Div {
    context_menu::asking(place, under_menu, move |at, window, cx| {
        on_intent(Intent::OpenSpaceMenu(space, at), window, cx)
    })
}

/// The mark of the space shown, as a button that opens the menu of the
/// spaces, under itself when the keys pressed it, where the pointer is
/// otherwise. `None` in a window without spaces to go between. It stays
/// pressed while the card of its space is open by it.
pub fn switcher(
    spaces: &Spaces,
    window: &Window,
    cx: &App,
    on_intent: IntentHandler,
) -> Option<Div> {
    if !spaces.switcher {
        return None;
    }
    let face = spaces.faces.get(spaces.shown)?;
    let pressed = open_in(window, cx) == Some(Trigger::Space(face.id));
    let mark = Button::new("space-switcher")
        .icon(icon_of(face.icon))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
        .muted()
        .open(pressed)
        .when(!pressed && !spaces.under_menu, |mark| {
            mark.tooltip(face.name.clone(), None::<SharedString>)
        });
    let mark = match face.color {
        Some(color) => mark.icon_color(color_of(color, cx.theme())),
        None => mark,
    };
    let mark = mark.on_click({
        let on_intent = on_intent.clone();
        move |event, window, cx| on_intent(Intent::OpenSpacesMenu(event.position()), window, cx)
    });
    // The other button asks for the menu of the space shown alone.
    let place = asking_menu(div().child(mark), face.id, spaces.under_menu, on_intent);
    Some(noted(place, Trigger::Space(face.id)))
}

/// The row of the marks of the spaces, at the foot of the sidebar.
#[derive(IntoElement)]
pub struct SpaceBar {
    spaces: Spaces,
    /// How open the sidebar is: 0 is the rail, 1 is open.
    openness: f32,
    /// How much its texts show, which the marks of the spaces not shown
    /// follow.
    copy: f32,
    /// From the sidebar's edge to the first mark.
    inset: f32,
    /// The width the row has, open, from the sidebar's edge.
    room: f32,
    /// The space a swipe heads to, and how far it has got there, from 0 to 1.
    aimed: Option<(SpaceId, f32)>,
    /// How a mark clicked goes to its space, when not by asking for it.
    go: Option<GoTo>,
    new_space: Option<SharedString>,
    on_intent: IntentHandler,
}

impl SpaceBar {
    pub fn new(spaces: Spaces, new_space: Option<SharedString>, on_intent: IntentHandler) -> Self {
        Self {
            spaces,
            openness: 1.,
            copy: 1.,
            inset: 0.,
            room: f32::INFINITY,
            aimed: None,
            go: None,
            new_space,
            on_intent,
        }
    }

    /// Lays the row out for a sidebar `openness` open, whose texts show by
    /// `copy`, with the first mark `inset` from its edge.
    pub fn folding(mut self, openness: f32, copy: f32, inset: f32) -> Self {
        self.openness = openness;
        self.copy = copy;
        self.inset = inset;
        self
    }

    /// The row is `room` wide when the sidebar is open, from its edge.
    pub fn room(mut self, room: f32) -> Self {
        self.room = room;
        self
    }

    /// A swipe heads to the space `aimed`, and has got this far there: its
    /// mark lights up as it would under a tab carried there.
    pub fn aimed(mut self, aimed: Option<(SpaceId, f32)>) -> Self {
        self.aimed = aimed;
        self
    }

    /// A mark clicked with the pointer goes to its space by `go`: the
    /// tabs move to it as a swipe would take them. Keys still go there at
    /// once.
    pub fn going(mut self, go: Option<GoTo>) -> Self {
        self.go = go;
        self
    }
}

impl RenderOnce for SpaceBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            spaces,
            openness,
            copy,
            inset,
            room,
            aimed,
            go,
            new_space,
            on_intent,
        } = self;
        let open = open_in(window, cx);
        let theme = cx.theme();
        let shown = spaces.shown;
        // Each button takes its pitch, but the last has no gap after it.
        let slots = ((room - inset + MARK_GAP) / MARK_PITCH).floor().max(1.) as usize;
        let Row { marks, more } = row_of(spaces.faces.len(), shown, slots);
        let count = marks.len();
        let mut row = div().id("space-bar").relative().flex_none().h(px(MARK));
        for (place, &at) in marks.iter().enumerate() {
            let Some(face) = spaces.faces.get(at).cloned() else {
                continue;
            };
            let is_shown = at == shown;
            // The mark of the space shown goes to the first place as the
            // sidebar folds; the others fade where they are.
            let (left, opacity) = if is_shown {
                (place as f32 * MARK_PITCH * openness, 1.)
            } else {
                (place as f32 * MARK_PITCH, copy)
            };
            if opacity <= 0. {
                continue;
            }
            let id = face.id;
            // Pressed for the space shown, and while the card of its space
            // stands by it.
            let pressed = is_shown || open == Some(Trigger::Space(id));
            let mark = Button::new(ElementId::NamedInteger("space-mark".into(), id.as_u64()))
                .icon(icon_of(face.icon))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .muted()
                .open(pressed)
                .when(!spaces.under_menu, |mark| {
                    mark.tooltip(face.name, None::<SharedString>)
                });
            let mark = match face.color {
                Some(color) => mark.icon_color(color_of(color, theme)),
                None => mark,
            };
            let mark = mark.on_click({
                let (on_intent, go) = (on_intent.clone(), go.clone().filter(|_| !is_shown));
                move |event, window, cx| match &go {
                    Some(go) if !event.is_keyboard() => go(id, window, cx),
                    _ => on_intent(Intent::ShowSpace(id), window, cx),
                }
            });
            let place = div()
                .absolute()
                .top_0()
                .left(px(inset + left))
                .rounded(px(tokens::RADIUS_CHIP))
                .opacity(opacity)
                .when_some(
                    aimed.filter(|(aimed, _)| *aimed == id && !is_shown),
                    |place, (_, amount)| place.bg(motion::faded(theme.colors().hover_2, amount)),
                )
                .child(mark);
            // The other button asks for the menu of its space.
            let place = asking_menu(place, id, spaces.under_menu, on_intent.clone());
            let place = noted(place, Trigger::Space(id));
            // A tab goes to another space by being let go on its mark.
            let place = if is_shown {
                place
            } else {
                let lit = theme.colors().hover_2;
                let on_intent = on_intent.clone();
                tab_drag::taking(
                    place,
                    id.as_u64(),
                    move |style| style.bg(lit),
                    move |tab, window, cx| on_intent(Intent::MoveToSpace(tab, id), window, cx),
                )
            };
            row = row.child(place);
        }
        if copy > 0. {
            let on_intent = on_intent.clone();
            let trigger = if more {
                Trigger::AllSpaces
            } else {
                Trigger::NewSpace
            };
            let pressed = open == Some(trigger);
            let end = if more {
                Button::new("all-spaces")
                    .icon(IconName::DotsThree)
                    .when(!pressed, |button| {
                        button.tooltip("All spaces", None::<SharedString>)
                    })
                    .on_click(move |event, window, cx| {
                        on_intent(Intent::OpenSpacesMenu(event.position()), window, cx);
                    })
            } else {
                Button::new("new-space")
                    .icon(IconName::Plus)
                    .when(!pressed, |button| button.tooltip("New space", new_space))
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Run(Command::NewSpace), window, cx);
                    })
            };
            let place = div()
                .absolute()
                .top_0()
                .left(px(inset + count as f32 * MARK_PITCH))
                .opacity(copy)
                .child(
                    end.variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .muted()
                        .open(pressed),
                );
            row = row.child(noted(place, trigger));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{Placement, TabIds};

    #[test]
    fn every_icon_of_a_space_has_its_own_picture_and_name() {
        let pictures: std::collections::HashSet<_> =
            SpaceIcon::ALL.into_iter().map(icon_of).collect();
        let names: std::collections::HashSet<_> =
            SpaceIcon::ALL.into_iter().map(icon_label).collect();
        assert_eq!(pictures.len(), SpaceIcon::ALL.len());
        assert_eq!(names.len(), SpaceIcon::ALL.len());
    }

    #[test]
    fn the_spaces_of_a_window_say_which_is_shown() {
        let mut session = Session::new();
        let work = session
            .add_space("Work", SpaceIcon::Code, Some(SpaceColor::Blue))
            .expect("a session that is kept has spaces");
        session.show_space(work);
        let spaces = Spaces::of(&session);
        assert_eq!(spaces.shown, 1);
        assert_eq!(spaces.shown_id(), Some(work));
        assert_eq!(spaces.faces[1].name, "Work");
        assert!(spaces.switcher);
    }

    #[test]
    fn the_menu_of_the_spaces_goes_to_the_others_and_changes_them() {
        let mut session = Session::new();
        let home = session.shown_space_id();
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.show_space(work);
        let groups = menu(&Spaces::of(&session));
        let go: Vec<_> = groups[0]
            .iter()
            .map(|item| (item.action.clone(), item.radio))
            .collect();
        // The space shown is the one chosen.
        assert_eq!(
            go,
            [
                (Action::ShowSpace(home), Some(false)),
                (Action::ShowSpace(work), Some(true))
            ]
        );
        assert_eq!(groups[0][1].label, "Work");
        assert!(groups[1].iter().all(|item| item.enabled));

        let alone = Session::new();
        let delete = menu(&Spaces::of(&alone))[1]
            .iter()
            .find(|item| item.action == Action::Run(Command::DeleteSpace))
            .map(|item| item.enabled);
        assert_eq!(delete, Some(false), "the last space stays");
    }

    #[test]
    fn the_menu_of_a_mark_edits_or_deletes_its_space_but_the_last() {
        let mut session = Session::new();
        session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let actions: Vec<_> = mark_menu(&Spaces::of(&session))
            .into_iter()
            .flatten()
            .map(|item| (item.label, item.action, item.enabled))
            .collect();
        assert_eq!(
            actions,
            [
                ("Edit space…".into(), Action::EditSpace, true),
                ("Delete space".into(), Action::DeleteSpace, true),
            ]
        );

        let alone = mark_menu(&Spaces::of(&Session::new()));
        let delete = alone
            .iter()
            .flatten()
            .find(|item| item.action == Action::DeleteSpace)
            .map(|item| item.enabled);
        assert_eq!(delete, Some(false), "the last space stays");
    }

    #[test]
    fn a_row_shows_every_mark_while_they_fit_and_keeps_the_one_shown() {
        let all = |marks: &[usize]| Row {
            marks: marks.to_vec(),
            more: false,
        };
        let some = |marks: &[usize]| Row {
            marks: marks.to_vec(),
            more: true,
        };
        // The button that makes a space takes the last slot.
        assert_eq!(row_of(5, 0, 6), all(&[0, 1, 2, 3, 4]));
        // One more and the last slot opens the menu of them all.
        assert_eq!(row_of(6, 0, 6), some(&[0, 1, 2, 3, 4]));
        assert_eq!(row_of(9, 2, 6), some(&[0, 1, 2, 3, 4]));
        // The space shown keeps its mark, at the last of the places.
        assert_eq!(row_of(9, 7, 6), some(&[0, 1, 2, 3, 7]));
        // However little the room, the mark of the space shown stays.
        assert_eq!(row_of(3, 2, 1), some(&[2]));
    }

    #[test]
    fn a_private_window_has_no_row_of_spaces() {
        let mut session = Session::private(TabIds::new());
        session.open("https://a.example", Placement::End, true);
        let spaces = Spaces::of(&session);
        assert_eq!(spaces.faces.len(), 1);
        assert!(!spaces.switcher);
    }
}
