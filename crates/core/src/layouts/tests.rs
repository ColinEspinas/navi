use super::*;

fn read(json: &str) -> Result<WindowLayout, String> {
    WindowLayout::read("mine", "wide.json", json)
}

fn problem(json: &str) -> String {
    read(json).expect_err("a layout that is refused")
}

fn shown(_: &str, _: &str) -> Availability {
    Availability::Shown
}

const FOCUS: &str = r#"{
    "name": "Focus",
    "window": { "sidebar": "right" },
    "sidebar": [
        { "block": "toolbar" },
        { "mod": "focus-timer", "view": "timer" },
        { "block": "tabs" },
        { "slot": "sidebar-bottom" },
        { "block": "spaces", "hidden": true }
    ],
    "options": {
        "spaces": {
            "kind": "switch", "label": "Spaces", "default": false,
            "set": { "on": { "show": ["spaces"] } }
        },
        "timer": {
            "kind": "choice", "label": "Timer", "default": "shown",
            "choices": [
                { "value": "shown", "label": "Shown" },
                { "value": "hidden", "label": "Hidden" }
            ],
            "set": { "hidden": { "hide": ["focus-timer-timer"] } }
        }
    },
    "look": { "theme": "Nord", "font": "Inter", "material": "blur" }
}"#;

#[test]
fn a_layout_is_named_by_its_mod_and_its_file() {
    let layout = read(FOCUS).expect("a layout");
    assert_eq!(layout.id(), "mine/wide");
    assert_eq!(layout.of_mod("theirs").id(), "theirs/wide");
    assert_eq!(layout.name(), "Focus");
    assert_eq!(layout.mods_named(), BTreeSet::from(["focus-timer"]));
}

#[test]
fn a_layout_lays_out_the_sidebar_in_the_order_written() {
    let arranged = read(FOCUS)
        .expect("a layout")
        .arrange(&OptionValues::new(), shown);
    assert_eq!(
        arranged.frame,
        Frame {
            sidebar: Some(Side::Right),
            top: Top::Bare,
            autohide: false
        }
    );
    assert_eq!(
        arranged.sidebar,
        [
            Placed::Native(Native::Toolbar),
            Placed::View {
                id: "focus-timer".into(),
                view: "timer".into()
            },
            Placed::Native(Native::Tabs),
            Placed::Slot(ViewPlace::Sidebar),
        ]
    );
    assert_eq!(
        arranged.named_views(),
        BTreeSet::from([("focus-timer".to_string(), "timer".to_string())])
    );
    assert_eq!(arranged.look.material, Some(Material::Blur));
    assert_eq!(arranged.look.theme.as_deref(), Some("Nord"));
}

#[test]
fn the_options_take_their_defaults_and_change_what_is_shown() {
    let layout = read(FOCUS).expect("a layout");
    let defaults = layout.arrange(&OptionValues::new(), shown);
    assert_eq!(
        defaults.options,
        OptionValues::from([
            ("spaces".to_string(), OptionValue::Switch(false)),
            ("timer".to_string(), OptionValue::Choice("shown".into())),
        ])
    );
    let values = OptionValues::from([
        ("spaces".to_string(), OptionValue::Switch(true)),
        ("timer".to_string(), OptionValue::Choice("hidden".into())),
    ]);
    let changed = layout.arrange(&values, shown);
    assert!(changed.has(Native::Spaces));
    assert!(changed.named_views().is_empty());

    // A value the option cannot take is its default.
    let odd = OptionValues::from([
        ("spaces".to_string(), OptionValue::Choice("yes".into())),
        ("timer".to_string(), OptionValue::Choice("sideways".into())),
        ("gone".to_string(), OptionValue::Switch(true)),
    ]);
    assert_eq!(layout.arrange(&odd, shown).options, defaults.options);
}

#[test]
fn an_option_moves_the_sidebar_and_what_runs_along_the_top() {
    let layout = read(
        r#"{
        "name": "Either side",
        "sidebar": [{ "block": "address" }, { "block": "tabs" }],
        "options": {
            "side": {
                "kind": "choice", "label": "Side", "default": "left",
                "choices": [
                    { "value": "left", "label": "Left" },
                    { "value": "right", "label": "Right" },
                    { "value": "top", "label": "Top" }
                ],
                "set": {
                    "right": { "window": { "sidebar": "right", "top": "address" } },
                    "top": { "window": { "sidebar": "none", "top": "one-row" } }
                }
            }
        }
    }"#,
    )
    .expect("a layout");
    let at = |side: &str| {
        let values = OptionValues::from([("side".to_string(), OptionValue::Choice(side.into()))]);
        layout.arrange(&values, shown)
    };
    assert_eq!(at("left").frame.sidebar, Some(Side::Left));
    assert!(at("left").has(Native::Address));
    // The address is in one place: the top's.
    let right = at("right");
    assert_eq!(
        (right.frame.sidebar, right.frame.top),
        (Some(Side::Right), Top::Address)
    );
    assert!(!right.has(Native::Address) && right.has(Native::Tabs));
    let top = at("top");
    assert_eq!(top.frame.sidebar, None);
    assert!(top.sidebar.is_empty());
}

#[test]
fn a_block_whose_mod_is_missing_is_left_out_and_said_to_be() {
    let layout = read(FOCUS).expect("a layout");
    for why in [
        Availability::NotInstalled,
        Availability::Off,
        Availability::NoView,
    ] {
        let arranged = layout.arrange(&OptionValues::new(), |id, _| {
            if id == "focus-timer" {
                why
            } else {
                Availability::Shown
            }
        });
        assert!(arranged.named_views().is_empty());
        assert_eq!(
            arranged.missing,
            [Missing {
                block: "focus-timer-timer".into(),
                id: "focus-timer".into(),
                view: "timer".into(),
                why,
            }]
        );
    }
    // Hidden by an option, it is not missing: it would not show anyway.
    let hidden = OptionValues::from([("timer".to_string(), OptionValue::Choice("hidden".into()))]);
    let arranged = layout.arrange(&hidden, |_, _| Availability::NotInstalled);
    assert!(arranged.missing.is_empty());
}

#[test]
fn the_tabs_are_always_somewhere() {
    // A layout that leaves them nowhere is refused.
    let none = problem(r#"{ "name": "Lost", "sidebar": [{ "block": "toolbar" }] }"#);
    assert!(none.contains("tabs are nowhere"), "{none}");
    // An option that hides them has them at the end of the sidebar.
    let layout = read(
        r#"{
        "name": "Hiding",
        "sidebar": [{ "block": "tabs" }, { "block": "spaces" }],
        "options": { "bare": { "kind": "switch", "label": "Bare", "default": false,
            "set": { "on": { "hide": ["tabs"] } } } }
    }"#,
    )
    .expect("a layout");
    let values = OptionValues::from([("bare".to_string(), OptionValue::Switch(true))]);
    let arranged = layout.arrange(&values, shown);
    assert!(arranged.tabs_added);
    assert_eq!(arranged.sidebar.last(), Some(&Placed::Native(Native::Tabs)));
    // A layout with the tabs at the top keeps none in its sidebar.
    let strip = read(
        r#"{ "name": "Strip and views", "window": { "sidebar": "right", "top": "tabs-over-address" },
             "sidebar": [{ "block": "tabs" }, { "slot": "sidebar-bottom" }] }"#,
    )
    .expect("a layout");
    let arranged = strip.arrange(&OptionValues::new(), shown);
    assert_eq!(arranged.sidebar, [Placed::Slot(ViewPlace::Sidebar)]);
}

#[test]
fn a_layout_says_what_is_wrong_with_it() {
    for (json, words) in [
        (r#"{ "name": "" }"#, "the name"),
        (r#"{ "name": "A", "sidbar": [] }"#, "sidbar"),
        (
            r#"{ "name": "A", "window": { "sidebar": "middle" } }"#,
            "\"middle\"",
        ),
        (
            r#"{ "name": "A", "window": { "top": "tabs" } }"#,
            "\"tabs\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }, { "block": "clock" }] }"#,
            "block 2: there is no block \"clock\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }, { "block": "tabs", "id": "more" }] }"#,
            "\"tabs\" is there twice",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }, { "block": "spacer" }, { "block": "spacer" }] }"#,
            "two blocks have the id \"spacer\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }, { "slot": "new-tab" }] }"#,
            "no slot \"new-tab\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs", "slot": "sidebar-top" }] }"#,
            "only one",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs", "view": "x" }] }"#,
            "names a \"view\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }, { "mod": "Not An Id" }] }"#,
            "not the id of a mod",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "Bad-Key": { "kind": "switch", "label": "X", "default": true } } }"#,
            "a key is",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "slider", "label": "X", "default": 1 } } }"#,
            "\"slider\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "switch", "label": "X", "default": "yes" } } }"#,
            "true or false",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "choice", "label": "X", "default": "a",
                   "choices": [{ "value": "a", "label": "A" }] } } }"#,
            "2 to 6 choices",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "choice", "label": "X", "default": "c",
                   "choices": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] } } }"#,
            "the default is",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "choice", "label": "X", "default": "a",
                   "choices": [{ "value": "a", "label": "A" }, { "value": "a", "label": "B" }] } } }"#,
            "\"a\" is there twice",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "switch", "label": "X", "default": true,
                   "set": { "on": { "hide": ["clock"] } } } } }"#,
            "no block of the sidebar has the id \"clock\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }],
                 "options": { "x": { "kind": "switch", "label": "X", "default": true,
                   "set": { "maybe": {} } } } }"#,
            "\"maybe\"",
        ),
        (
            r#"{ "name": "A", "sidebar": [{ "block": "tabs" }], "look": { "material": "glass" } }"#,
            "\"glass\"",
        ),
    ] {
        let said = problem(json);
        assert!(said.contains(words), "{json}: {said}");
    }
}

#[test]
fn the_options_are_offered_in_the_order_written() {
    let layout = read(
        r#"{ "name": "A", "sidebar": [{ "block": "tabs" }], "options": {
            "zeta": { "kind": "switch", "label": "Z", "default": true },
            "alpha": { "kind": "switch", "label": "A", "default": false }
        } }"#,
    )
    .expect("a layout");
    let keys: Vec<&str> = layout
        .options()
        .iter()
        .map(|option| option.key.as_str())
        .collect();
    assert_eq!(keys, ["zeta", "alpha"]);
}

#[test]
fn the_shipped_layouts_read_well_and_the_default_is_the_left_sidebar() {
    let mods = crate::mods::Mods::shipped();
    let ids: Vec<String> = mods
        .layouts()
        .iter()
        .map(|layout| layout.id().to_string())
        .collect();
    assert_eq!(
        ids,
        [
            "layouts/sidebar-left",
            "layouts/sidebar-right",
            "layouts/tab-strip",
            "layouts/compact"
        ]
    );
    let arranged = mods.arrange("gone/away", &OptionValues::new());
    assert_eq!(arranged.id, DEFAULT);
    assert_eq!(
        arranged.sidebar,
        [
            Placed::Native(Native::Toolbar),
            Placed::Native(Native::Address),
            Placed::Slot(ViewPlace::SidebarTop),
            Placed::Native(Native::Tabs),
            Placed::Native(Native::NewTab),
            Placed::Slot(ViewPlace::Sidebar),
            Placed::Native(Native::Spaces),
        ]
    );
}

#[test]
fn an_option_hides_the_sidebar_or_the_top_until_the_pointer_reaches_the_edge() {
    let mods = crate::mods::Mods::shipped();
    let hidden = |id: &str, on: bool| {
        let values = OptionValues::from([("autohide".to_string(), OptionValue::Switch(on))]);
        mods.arrange(id, &values).frame.hidden()
    };
    // Off as they come.
    for id in [
        "layouts/sidebar-left",
        "layouts/sidebar-right",
        "layouts/tab-strip",
        "layouts/compact",
    ] {
        assert_eq!(hidden(id, false), None, "{id}");
        assert_eq!(
            mods.arrange(id, &OptionValues::new()).frame.hidden(),
            None,
            "{id}"
        );
    }
    assert_eq!(
        hidden("layouts/sidebar-left", true),
        Some(Hidden::Sidebar(Side::Left))
    );
    assert_eq!(
        hidden("layouts/sidebar-right", true),
        Some(Hidden::Sidebar(Side::Right))
    );
    // Without a sidebar, the bar at the top hides.
    assert_eq!(hidden("layouts/tab-strip", true), Some(Hidden::Top));
    assert_eq!(hidden("layouts/compact", true), Some(Hidden::Top));
}

#[test]
fn a_layout_may_hide_its_sidebar_as_it_comes() {
    let layout = read(
        r#"{
            "name": "Quiet",
            "window": { "sidebar": "left", "autohide": true },
            "sidebar": [{ "block": "tabs" }],
            "options": {
                "shown": {
                    "kind": "switch",
                    "label": "Keep the sidebar",
                    "default": false,
                    "set": { "on": { "window": { "autohide": false } } }
                }
            }
        }"#,
    )
    .expect("a layout");
    let frame = |on: bool| {
        let values = OptionValues::from([("shown".to_string(), OptionValue::Switch(on))]);
        layout.arrange(&values, shown).frame
    };
    assert_eq!(frame(false).hidden(), Some(Hidden::Sidebar(Side::Left)));
    assert_eq!(frame(true).hidden(), None);
    let odd =
        r#"{ "name": "Odd", "window": { "autohide": "yes" }, "sidebar": [{ "block": "tabs" }] }"#;
    assert!(problem(odd).contains("a boolean"), "{}", problem(odd));
}
