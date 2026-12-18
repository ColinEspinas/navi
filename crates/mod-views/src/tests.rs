//! The views, run as the browser runs them, on a host that keeps what it is
//! asked.

use crate::{Detail, Event, Host, Node, Request, Response, Space, Tab, View};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

/// What the host was asked, and what it holds, for a test to look at.
#[derive(Default)]
struct Asked {
    ran: Vec<String>,
    opened: Vec<String>,
    logged: Vec<String>,
    store: Option<String>,
    tabs: Vec<Tab>,
    toasts: Vec<(String, Option<String>)>,
    fetched: Vec<(u32, Request)>,
    /// The views opened over the window, and how often it was closed.
    overlays: Vec<String>,
    closed: usize,
    /// The values of the mod's options, as JSON: none when empty.
    options: String,
}

#[derive(Clone, Default)]
struct TestHost(Rc<RefCell<Asked>>);

impl Host for TestHost {
    fn tabs(&self) -> Vec<Tab> {
        self.0.borrow().tabs.clone()
    }

    fn spaces(&self) -> Vec<Space> {
        vec![Space {
            id: 1,
            name: "Home".into(),
            shown: true,
        }]
    }

    fn run(&mut self, command: &str) -> Result<(), String> {
        if command != "new-tab" {
            return Err(format!("no command is named {command:?}"));
        }
        self.0.borrow_mut().ran.push(command.to_string());
        Ok(())
    }

    fn open(&mut self, address: &str) -> Result<(), String> {
        self.0.borrow_mut().opened.push(address.to_string());
        Ok(())
    }

    fn read_store(&self) -> Option<String> {
        self.0.borrow().store.clone()
    }

    fn write_store(&mut self, json: String) {
        self.0.borrow_mut().store = Some(json);
    }

    fn log(&self, message: &str) {
        self.0.borrow_mut().logged.push(message.to_string());
    }

    fn layout_options(&self) -> String {
        r#"{ "compact": true, "density": "tight" }"#.to_string()
    }

    fn open_overlay(&mut self, view: &str) -> Result<(), String> {
        if view != "notes" {
            return Err(format!("the mod has no popover or dialog {view:?}"));
        }
        self.0.borrow_mut().overlays.push(view.to_string());
        Ok(())
    }

    fn close_overlay(&mut self) {
        self.0.borrow_mut().closed += 1;
    }

    fn knows_icon(&self, name: &str) -> bool {
        [
            "clock",
            "moon",
            "plus",
            "hourglass",
            "play",
            "pause",
            "check-circle",
            "arrow-counter-clockwise",
            "dots-three",
            "check-square",
            "minus-circle",
            "trash",
            "list-checks",
            "square",
        ]
        .contains(&name)
    }

    fn toast(&mut self, text: &str, action: Option<&str>) {
        self.0
            .borrow_mut()
            .toasts
            .push((text.to_string(), action.map(str::to_string)));
    }

    fn fetch(&mut self, id: u32, request: Request) -> Result<(), String> {
        if !request.url.starts_with("https://api.example.com/") {
            return Err(format!("{:?} is not a host the mod declares", request.url));
        }
        self.0.borrow_mut().fetched.push((id, request));
        Ok(())
    }

    fn options(&self) -> String {
        match self.0.borrow().options.as_str() {
            "" => "{}".to_string(),
            options => options.to_string(),
        }
    }
}

#[test]
fn a_view_reads_its_mod_s_options_as_they_are_now() {
    let (mut view, host) = load(
        r#"
import { View, text } from "navi";

export default class extends View {
  render(cx) {
    const options = cx.options();
    let frozen = false;
    try { options.warnAt = 1; } catch (error) { frozen = true; }
    return text(`${options.warnAt ?? "none"} ${frozen}`);
  }
}
"#,
    );
    let said = |tree: Node| match tree {
        Node::Text { text, .. } => text,
        other => panic!("not a text: {other:?}"),
    };
    assert_eq!(said(rendered(&mut view)), "none true");
    host.0.borrow_mut().options = r#"{"warnAt":40}"#.to_string();
    view.refresh();
    assert_eq!(said(rendered(&mut view)), "40 true");
}

fn load(source: &str) -> (View, TestHost) {
    let host = TestHost::default();
    let view = View::load("view.js", source, "{}", Box::new(host.clone()))
        .unwrap_or_else(|problem| panic!("the view did not load: {problem}"));
    (view, host)
}

fn problem_of(source: &str) -> crate::Problem {
    let host = TestHost::default();
    match View::load("view.js", source, "{}", Box::new(host)) {
        Ok(mut view) => view.render().expect_err("a problem"),
        Err(problem) => problem,
    }
}

fn rendered(view: &mut View) -> Node {
    view.render()
        .unwrap_or_else(|problem| panic!("the view did not render: {problem}"))
        .expect("a tree")
}

/// What clicking the part at `at` of a layout does.
fn click(tree: &Node, at: usize) -> Event {
    match &tree.children()[at] {
        Node::Item {
            on_click: Some(handler),
            ..
        } => Event::Click(*handler),
        other => panic!("not an item that is clicked: {other:?}"),
    }
}

const COUNTER: &str = r#"
import { View, stack, item, text } from "navi";

export default class extends View {
  init(props, cx) {
    this.clicks = 0;
  }
  render(cx) {
    return stack(
      item({ icon: "plus", label: "Add one", detail: this.clicks, onClick: () => {
        this.clicks += 1;
        cx.notify();
      } }),
      text("Clicked " + this.clicks + " times", { tone: "muted", size: "xs" }),
    );
  }
}
"#;

#[test]
fn a_script_describes_its_view_as_a_tree() {
    let (mut view, _) = load(COUNTER);
    assert!(view.wants_render());
    let tree = rendered(&mut view);
    assert!(!view.wants_render());
    let Node::Stack { gap, children } = &tree else {
        panic!("not a stack: {tree:?}");
    };
    assert_eq!(gap.step(), 1);
    assert!(matches!(
        &children[0],
        Node::Item { icon: Some(icon), label, detail: Some(Detail::Count(0)), active: false, .. }
            if icon == "plus" && label == "Add one"
    ));
    assert!(matches!(
        &children[1],
        Node::Text { text, tone: crate::Tone::Muted, size: crate::TextSize::Xs, .. }
            if text == "Clicked 0 times"
    ));
}

#[test]
fn a_view_reads_the_options_of_the_layout_and_opens_another_over_the_window() {
    let (mut view, host) = load(
        r#"
        import { View, stack, item } from "navi";

        export default class extends View {
          render(cx) {
            const { compact, density } = cx.layoutOptions();
            return stack(
              item({ label: compact ? "Compact, " + density : "Roomy", onClick: () => cx.openOverlay("notes") }),
              item({ label: "Close", onClick: () => cx.closeOverlay() }),
              item({ label: "Wrong", onClick: () => cx.openOverlay("nothing") }),
            );
          }
        }
        "#,
    );
    let tree = rendered(&mut view);
    assert!(matches!(
        &tree.children()[0],
        Node::Item { label, .. } if label == "Compact, tight"
    ));
    view.handle(click(&tree, 0)).expect("handled");
    view.handle(click(&tree, 1)).expect("handled");
    let refused = view.handle(click(&tree, 2)).expect_err("refused");
    assert!(refused.to_string().contains("cx.openOverlay"), "{refused}");
    assert_eq!(host.0.borrow().overlays, ["notes"]);
    assert_eq!(host.0.borrow().closed, 1);
}

#[test]
fn a_click_reaches_its_function_and_changes_what_is_drawn_next() {
    let (mut view, _) = load(COUNTER);
    let tree = rendered(&mut view);
    view.handle(click(&tree, 0)).expect("handled");
    assert!(view.wants_render());
    let tree = rendered(&mut view);
    assert!(matches!(
        &tree.children()[0],
        Node::Item {
            detail: Some(Detail::Count(1)),
            ..
        }
    ));
}

#[test]
fn a_switch_is_told_what_it_becomes() {
    let (mut view, _) = load(
        r#"
        import { View, setting } from "navi";
        export default class extends View {
          init() { this.on = false; }
          render(cx) {
            return setting({ label: "Quiet", on: this.on, onChange: (on) => { this.on = on; cx.notify(); } });
          }
        }"#,
    );
    let Some(Node::Switch {
        on: false,
        on_change: Some(handler),
        ..
    }) = view.render().expect("rendered")
    else {
        panic!("not a switch that is off");
    };
    view.handle(Event::Switch(handler, true)).expect("handled");
    assert!(matches!(
        view.render().expect("rendered"),
        Some(Node::Switch { on: true, .. })
    ));
}

#[test]
fn a_script_that_throws_says_what_and_on_which_line() {
    let problem = problem_of(
        "import { View } from \"navi\";\n\
         export default class extends View {\n\
         \x20 render(cx) {\n\
         \x20   const tabs = cx.tabs();\n\
         \x20   return tabs.first.title;\n\
         \x20 }\n\
         }\n",
    );
    assert_eq!(problem.line(), Some(5), "{problem}");
    assert!(problem.message().starts_with("TypeError"), "{problem}");
}

#[test]
fn a_script_that_cannot_be_read_says_where() {
    let problem = problem_of(
        "import { View } from \"navi\";\nexport default class extends View {\n  render( {\n}\n",
    );
    assert!(problem.message().starts_with("SyntaxError"), "{problem}");
    assert!(problem.line().is_some(), "{problem}");
}

#[test]
fn a_view_that_throws_stops_and_says_why_from_then_on() {
    let (mut view, _) = load(
        r#"
        import { View, stack, item } from "navi";
        export default class extends View {
          render(cx) {
            return stack(item({ label: "Break", onClick: () => { throw new Error("broken"); } }));
          }
        }"#,
    );
    let tree = rendered(&mut view);
    let problem = view.handle(click(&tree, 0)).expect_err("thrown");
    assert_eq!(problem.message(), "broken");
    assert_eq!(view.problem(), Some(&problem));
    assert!(!view.wants_render());
    assert_eq!(view.render().expect_err("stopped"), problem);
}

#[test]
fn a_script_that_runs_on_and_on_is_stopped() {
    let started = Instant::now();
    let problem = problem_of(
        r#"
        import { View } from "navi";
        export default class extends View {
          render(cx) { for (;;) {} }
        }"#,
    );
    assert!(problem.message().contains("longer than 50 ms"), "{problem}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_script_that_takes_too_much_memory_is_stopped() {
    let problem = problem_of(
        r#"
        import { View } from "navi";
        export default class extends View {
          render(cx) {
            // At once, so that it is the memory that stops it, never the
            // time it takes.
            const all = "part ".repeat(8 * 1024 * 1024);
            return null;
          }
        }"#,
    );
    assert!(problem.message().contains("more than 16 MiB"), "{problem}");
}

#[test]
fn a_script_that_takes_memory_bit_by_bit_is_stopped_for_it() {
    // Refused at last, QuickJS may have nothing left to make an error of,
    // and the script throws null: the problem is still the memory.
    let problem = problem_of(
        r#"
        import { View } from "navi";
        export default class extends View {
          render(cx) {
            const all = [];
            for (;;) all.push("bit".repeat(16 * 1024));
          }
        }"#,
    );
    assert!(problem.message().contains("more than 16 MiB"), "{problem}");
}

#[test]
fn a_timer_runs_when_it_is_due() {
    let (mut view, _) = load(
        r#"
        import { View, text } from "navi";
        export default class extends View {
          init(props, cx) {
            this.ticks = 0;
            this.timer = cx.timer.every(1000, () => {
              this.ticks += 1;
              if (this.ticks === 2) cx.timer.stop(this.timer);
              cx.notify();
            });
          }
          render(cx) { return text(String(this.ticks)); }
        }"#,
    );
    rendered(&mut view);
    let due = view.next_tick().expect("a timer");
    assert!(due > Instant::now());
    // Not yet due: nothing runs.
    view.tick(Instant::now()).expect("ticked");
    assert!(!view.wants_render());
    view.tick(due).expect("ticked");
    assert!(view.wants_render());
    assert!(matches!(rendered(&mut view), Node::Text { text, .. } if text == "1"));
    let due = view.next_tick().expect("still a timer");
    view.tick(due).expect("ticked");
    assert!(matches!(rendered(&mut view), Node::Text { text, .. } if text == "2"));
    // It stopped itself.
    assert_eq!(view.next_tick(), None);
}

#[test]
fn a_timer_runs_no_more_often_than_four_times_a_second() {
    let problem = problem_of(
        r#"
        import { View } from "navi";
        export default class extends View {
          init(props, cx) { cx.timer.every(10, () => {}); }
          render(cx) { return null; }
        }"#,
    );
    assert!(problem.message().contains("250 milliseconds"), "{problem}");
}

#[test]
fn the_store_keeps_what_the_view_put_in_it_for_its_next_start() {
    let source = r#"
        import { View, text } from "navi";
        export default class extends View {
          init(props, cx) {
            const seen = cx.store.get("seen") ?? { times: 0 };
            this.times = seen.times + 1;
            cx.store.set("seen", { times: this.times });
          }
          render(cx) { return text(String(this.times)); }
        }"#;
    let (mut view, host) = load(source);
    assert!(matches!(rendered(&mut view), Node::Text { text, .. } if text == "1"));
    drop(view);
    let mut again =
        View::load("view.js", source, "{}", Box::new(host.clone())).expect("loaded again");
    assert!(matches!(rendered(&mut again), Node::Text { text, .. } if text == "2"));
    assert_eq!(
        host.0.borrow().store.as_deref(),
        Some(r#"{"seen":{"times":2}}"#)
    );
}

#[test]
fn a_view_that_read_the_tabs_is_drawn_again_when_they_change() {
    let (mut view, host) = load(
        r#"
        import { View, count } from "navi";
        export default class extends View {
          render(cx) { return count(cx.tabs().filter((tab) => tab.asleep).length); }
        }"#,
    );
    host.0.borrow_mut().tabs = vec![Tab {
        id: 1,
        asleep: true,
        ..Tab::default()
    }];
    assert_eq!(rendered(&mut view), Node::Count { value: 1 });
    view.window_changed();
    assert!(view.wants_render());

    // One that did not read them is not.
    let (mut view, _) = load(COUNTER);
    rendered(&mut view);
    view.window_changed();
    assert!(!view.wants_render());
}

#[test]
fn a_view_asks_for_commands_and_addresses() {
    let (mut view, host) = load(
        r#"
        import { View, stack, item } from "navi";
        export default class extends View {
          render(cx) {
            return stack(
              item({ label: "New tab", onClick: () => cx.run("new-tab") }),
              item({ label: "Docs", onClick: () => { cx.open("https://example.org/"); cx.log("opened", 1); } }),
              item({ label: "Nothing", onClick: () => cx.run("fly") }),
            );
          }
        }"#,
    );
    let tree = rendered(&mut view);
    view.handle(click(&tree, 0)).expect("ran");
    view.handle(click(&tree, 1)).expect("opened");
    assert_eq!(host.0.borrow().ran, ["new-tab"]);
    assert_eq!(host.0.borrow().opened, ["https://example.org/"]);
    assert_eq!(host.0.borrow().logged, ["opened 1"]);
    let problem = view.handle(click(&tree, 2)).expect_err("no such command");
    assert!(problem.message().contains("\"fly\""), "{problem}");
}

#[test]
fn a_part_that_is_not_navi_s_or_a_prop_it_does_not_take_is_a_problem() {
    let unknown_part = problem_of(
        "import { View, sparkles } from \"navi\";\nexport default class extends View { render() { return null; } }\n",
    );
    assert!(
        unknown_part.message().contains("sparkles"),
        "{unknown_part}"
    );

    let unknown_prop = problem_of(
        "import { View, item } from \"navi\";\n\
         export default class extends View {\n\
         \x20 render() {\n\
         \x20   return item({ lable: \"Typo\" });\n\
         \x20 }\n\
         }\n",
    );
    assert_eq!(unknown_prop.line(), Some(4), "{unknown_prop}");
    assert!(
        unknown_prop
            .message()
            .contains("item: there is no prop \"lable\": item takes icon, label"),
        "{unknown_prop}"
    );

    let wrong_kind = problem_of(
        "import { View, item } from \"navi\";\nexport default class extends View { render() { return item({ label: 3 }); } }\n",
    );
    assert!(
        wrong_kind
            .message()
            .contains("\"label\" is a string, not number 3"),
        "{wrong_kind}"
    );

    let unknown_icon = problem_of(
        "import { View, icon } from \"navi\";\nexport default class extends View { render() { return icon(\"rocket\"); } }\n",
    );
    assert!(
        unknown_icon.message().contains("fndn's icons"),
        "{unknown_icon}"
    );

    let not_a_part = problem_of(
        "import { View } from \"navi\";\nexport default class extends View { render() { return { kind: \"stack\" }; } }\n",
    );
    assert!(
        not_a_part.message().contains("render(cx) returns"),
        "{not_a_part}"
    );
}

#[test]
fn a_script_is_a_class_that_extends_view() {
    let problem = problem_of("export default function render() {}\n");
    assert!(problem.message().contains("extends View"), "{problem}");
    let problem =
        problem_of("import { View } from \"navi\";\nexport default class extends View {}\n");
    assert!(problem.message().contains("render(cx)"), "{problem}");
}

#[test]
fn a_script_imports_from_navi_alone() {
    let problem = problem_of(
        "import { View } from \"navi\";\nimport { other } from \"./other.js\";\nexport default class extends View { render() { return null; } }\n",
    );
    assert!(
        problem.message().contains("imports from \"navi\" only"),
        "{problem}"
    );
}

#[test]
fn a_view_reaches_no_eval() {
    let problem = problem_of(
        "import { View } from \"navi\";\nexport default class extends View { render() { return eval(\"1\"); } }\n",
    );
    assert!(problem.message().contains("eval"), "{problem}");
}

#[test]
fn the_shipped_focus_timer_starts_pauses_and_starts_over() {
    let host = TestHost::default();
    host.0.borrow_mut().options = r#"{"minutes":1,"bar":true}"#.to_string();
    let mut view = View::load(
        "focus-timer.js",
        include_str!("../../../mods/focus-timer/focus-timer.js"),
        "{}",
        Box::new(host.clone()),
    )
    .expect("loaded");
    let label = |node: &Node| match node {
        Node::Item { label, detail, .. } => (label.clone(), detail.clone()),
        other => panic!("not an item: {other:?}"),
    };
    let idle = rendered(&mut view);
    assert_eq!(
        label(&idle),
        ("Focus".into(), Some(Detail::Text("1:00".into())))
    );
    assert_eq!(view.next_tick(), None);
    let Node::Item {
        on_click: Some(start),
        ..
    } = idle
    else {
        panic!("not clicked");
    };

    view.handle(Event::Click(start)).expect("started");
    let running = rendered(&mut view);
    assert_eq!(label(&running.children()[0]).0, "Focus");
    assert!(matches!(
        running.children()[1],
        Node::Progress { value: Some(_) }
    ));
    assert!(view.next_tick().is_some());
    assert!(
        host.0
            .borrow()
            .store
            .as_deref()
            .is_some_and(|kept| kept.contains("endsAt"))
    );

    view.handle(click(&running, 0)).expect("paused");
    let paused = rendered(&mut view);
    assert_eq!(label(&paused.children()[0]).0, "Paused");
    assert_eq!(view.next_tick(), None);

    view.handle(click(&paused, 1)).expect("started over");
    assert_eq!(label(&rendered(&mut view)).0, "Focus");
}

#[test]
fn a_view_runs_its_mod_s_commands_once_it_listens() {
    let (mut view, _) = load(
        r#"
import { View, text } from "navi";

export default class extends View {
  init(props, cx) {
    this.said = "nothing yet";
    cx.onCommand((id, args) => {
      this.said = `${id} for ${args.minutes ?? "no"} minutes`;
      cx.notify();
    });
  }
  render(cx) {
    return text(this.said);
  }
}
"#,
    );
    assert!(view.takes_commands());
    rendered(&mut view);
    view.command("start", r#"{"minutes":50}"#).expect("ran");
    assert!(view.wants_render());
    assert!(
        matches!(rendered(&mut view), Node::Text { text, .. } if text == "start for 50 minutes")
    );
    view.command("start", "{}").expect("ran");
    assert!(
        matches!(rendered(&mut view), Node::Text { text, .. } if text == "start for no minutes")
    );
}

#[test]
fn a_view_that_does_not_listen_takes_no_command() {
    let (mut view, _) = load(COUNTER);
    assert!(!view.takes_commands());
    view.command("start", "{}").expect("nothing to run");
    let problem = problem_of(
        r#"
import { View } from "navi";
export default class extends View {
  init(props, cx) { cx.onCommand("start"); }
  render() { return null; }
}
"#,
    );
    assert!(problem.message().contains("cx.onCommand"), "{problem}");
}

#[test]
fn a_command_that_throws_stops_the_view() {
    let (mut view, _) = load(
        r#"
import { View } from "navi";
export default class extends View {
  init(props, cx) { cx.onCommand(() => { throw new Error("no"); }); }
  render() { return null; }
}
"#,
    );
    assert!(view.command("start", "{}").is_err());
    assert!(view.problem().is_some());
    assert!(!view.takes_commands());
}

#[test]
fn the_shipped_focus_timer_runs_its_commands() {
    let host = TestHost::default();
    host.0.borrow_mut().options = r#"{"minutes":1,"bar":true}"#.to_string();
    let mut view = View::load(
        "focus-timer.js",
        include_str!("../../../mods/focus-timer/focus-timer.js"),
        "{}",
        Box::new(host.clone()),
    )
    .expect("loaded");
    assert!(view.takes_commands());
    let kept = || host.0.borrow().store.clone().unwrap_or_default();
    let first = |view: &mut View| match rendered(view) {
        Node::Item { label, .. } => label,
        Node::Stack { children, .. } => match &children[0] {
            Node::Item { label, .. } => label.clone(),
            other => panic!("not an item: {other:?}"),
        },
        other => panic!("not an item: {other:?}"),
    };
    assert_eq!(first(&mut view), "Focus");

    view.command("start", "{}").expect("started");
    assert!(kept().contains("endsAt"), "{}", kept());
    view.command("pause", "{}").expect("paused");
    assert_eq!(first(&mut view), "Paused");
    view.command("start", "{}").expect("going on");
    assert!(kept().contains("endsAt"));
    view.command("reset", "{}").expect("reset");
    assert_eq!(first(&mut view), "Focus");
    // Started for so many minutes, it counts them down.
    view.command("start", r#"{"minutes":10}"#).expect("started");
    assert!(kept().contains("600000"), "{}", kept());
    assert!(matches!(
        rendered(&mut view),
        Node::Stack { children, .. }
            if matches!(&children[0], Node::Item { detail: Some(Detail::Text(left)), .. } if left.starts_with("10:") || left.starts_with("9:"))
    ));
    // With its bar turned off in its options, it is the row alone.
    host.0.borrow_mut().options = r#"{"minutes":1,"bar":false}"#.to_string();
    view.refresh();
    assert!(matches!(rendered(&mut view), Node::Item { .. }));
}

/// The problem of a view whose render is `body`, with every part imported.
fn problem_rendering(body: &str) -> crate::Problem {
    problem_of(&format!(
        "import {{ View, stack, text, input, select, menu, tooltip, tag, ring, list, divider, count }} from \"navi\";\n\
         export default class extends View {{\n\
         \x20 render(cx) {{\n\
         \x20   return {body};\n\
         \x20 }}\n\
         }}\n"
    ))
}

#[test]
fn a_field_tells_what_is_typed_and_what_is_submitted() {
    let (mut view, _) = load(
        r#"
        import { View, input, text, stack } from "navi";
        export default class extends View {
          init() { this.typed = ""; this.sent = []; }
          render(cx) {
            return stack(
              input({ value: this.typed, placeholder: "Add a task", icon: "plus",
                onInput: (text) => { this.typed = text; },
                onSubmit: (text) => { this.sent.push(text); this.typed = ""; } }),
              text(this.sent.join(",") || "none"),
            );
          }
        }"#,
    );
    let tree = rendered(&mut view);
    let Node::Input {
        key,
        value,
        placeholder,
        icon,
        on_input: Some(typed),
        on_submit: Some(submitted),
    } = &tree.children()[0]
    else {
        panic!("not a field: {tree:?}");
    };
    assert_eq!(key, "input-1");
    assert_eq!(value, "");
    assert_eq!(placeholder.as_deref(), Some("Add a task"));
    assert_eq!(icon.as_deref(), Some("plus"));
    view.handle(Event::Text(*typed, "Buy bread".into()))
        .expect("typed");
    view.handle(Event::Text(*submitted, "Buy bread".into()))
        .expect("submitted");
    let tree = rendered(&mut view);
    assert!(matches!(&tree.children()[0], Node::Input { value, .. } if value.is_empty()));
    assert!(matches!(&tree.children()[1], Node::Text { text, .. } if text == "Buy bread"));
}

#[test]
fn a_select_is_told_the_option_chosen_by_its_words() {
    let (mut view, _) = load(
        r#"
        import { View, select } from "navi";
        export default class extends View {
          init() { this.range = "Week"; }
          render(cx) {
            return select({ options: ["Day", "Week", "Month"], value: this.range,
              onChange: (range) => { this.range = range; } });
          }
        }"#,
    );
    let Node::Select {
        selected: Some(1),
        on_change: Some(handler),
        ..
    } = rendered(&mut view)
    else {
        panic!("not a select on its second option");
    };
    view.handle(Event::Choose(handler, 2)).expect("chosen");
    assert!(matches!(
        rendered(&mut view),
        Node::Select {
            selected: Some(2),
            ..
        }
    ));
    let problem = problem_rendering(r#"select({ options: ["A"], value: "B" })"#);
    assert!(
        problem.message().contains("one of its options"),
        "{problem}"
    );
    let problem = problem_rendering(r#"select({ options: [] })"#);
    assert!(problem.message().contains("1 to 100 strings"), "{problem}");
}

#[test]
fn a_menu_runs_the_action_chosen() {
    let (mut view, host) = load(
        r#"
        import { View, menu, divider } from "navi";
        export default class extends View {
          render(cx) {
            return menu({ icon: "plus", items: [
              { label: "New tab", icon: "plus", onSelect: () => cx.run("new-tab") },
              divider(),
              { label: "Gone", danger: true, disabled: true },
            ] });
          }
        }"#,
    );
    let Node::Menu {
        label: None,
        children,
        ..
    } = rendered(&mut view)
    else {
        panic!("not a menu");
    };
    assert_eq!(children.len(), 3);
    assert!(matches!(children[1], Node::Divider));
    assert!(matches!(
        &children[2],
        Node::MenuItem {
            danger: true,
            disabled: true,
            on_select: None,
            ..
        }
    ));
    let Node::MenuItem {
        on_select: Some(handler),
        ..
    } = &children[0]
    else {
        panic!("not an action");
    };
    view.handle(Event::Click(*handler)).expect("chosen");
    assert_eq!(host.0.borrow().ran, ["new-tab"]);

    let problem = problem_rendering(r#"menu({ label: "M", items: [{ lable: "x" }] })"#);
    assert!(problem.message().contains("no prop \"lable\""), "{problem}");
    let problem = problem_rendering(r#"menu({ label: "M", items: [divider()] })"#);
    assert!(problem.message().contains("at least one item"), "{problem}");
}

#[test]
fn a_tooltip_a_tag_and_a_ring_are_checked_where_they_are_made() {
    let (mut view, _) = load(
        r#"
        import { View, tooltip, tag, ring, row } from "navi";
        export default class extends View {
          render(cx) {
            return row(tooltip("Three of five", ring({ value: 0.6, tone: "green", label: "3" })),
              tag("Beta", { tone: "purple", variant: "outline" }));
          }
        }"#,
    );
    let tree = rendered(&mut view);
    assert!(matches!(
        &tree.children()[0],
        Node::Tooltip { text, children } if text == "Three of five"
            && matches!(children[0], Node::Ring { tone: crate::RingTone::Green, .. })
    ));
    assert!(matches!(
        &tree.children()[1],
        Node::Tag { label, tone: crate::TagTone::Purple, variant: crate::TagVariant::Outline, .. }
            if label == "Beta"
    ));
    for (body, says) in [
        (r#"tooltip("Hi", "not a part")"#, "made by navi"),
        (r#"tag("x", { tone: "teal" })"#, "\"neutral\""),
        (r#"ring({ value: 2 })"#, "from 0 to 1"),
        (r#"ring({ value: 0.5, label: "12345" })"#, "at most 4"),
        (r#"ring({})"#, "needs a value"),
    ] {
        let problem = problem_rendering(body);
        assert!(problem.message().contains(says), "{body}: {problem}");
    }
}

#[test]
fn a_list_draws_the_rows_in_view_and_those_around_them() {
    let (mut view, _) = load(
        r#"
        import { View, list, item } from "navi";
        export default class extends View {
          render(cx) {
            return list({ count: 1000, rows: 5, key: "all",
              row: (at) => item({ label: `Row ${at}`, onClick: () => cx.log(`clicked ${at}`) }) });
          }
        }"#,
    );
    let Node::List {
        key,
        count: 1000,
        rows: 5,
        first: 0,
        children,
    } = rendered(&mut view)
    else {
        panic!("not a list from its start");
    };
    assert_eq!(key, "all");
    // The five in view, and five more after them.
    assert_eq!(children.len(), 10);

    // Scrolled, it is drawn again around the rows in view.
    view.show_rows("all", 500, 5);
    assert!(view.wants_render());
    let Node::List {
        first, children, ..
    } = rendered(&mut view)
    else {
        panic!("not a list");
    };
    assert_eq!(first, 495);
    assert_eq!(children.len(), 15);
    assert!(matches!(&children[5], Node::Item { label, .. } if label == "Row 500"));
    // Told the same rows again, it is not.
    view.show_rows("all", 500, 5);
    assert!(!view.wants_render());

    let problem = problem_rendering(r#"list({ count: 3, row: (at) => 3 })"#);
    assert!(problem.message().contains("row(0) returns"), "{problem}");
    let problem = problem_rendering(r#"list({ count: 3, rows: 50, row: (at) => "x" })"#);
    assert!(problem.message().contains("from 1 to 20"), "{problem}");
}

#[test]
fn a_notice_is_told_at_most_every_two_seconds_and_its_action_runs() {
    let (mut view, host) = load(
        r#"
        import { View, stack, item } from "navi";
        export default class extends View {
          render(cx) {
            return stack(
              item({ label: "Tell", onClick: () => {
                this.first = cx.toast("Saved", { action: { label: "Undo", run: () => cx.log("undone") } });
                this.second = cx.toast("Saved again");
                cx.log(String(this.first), String(this.second));
              } }),
            );
          }
        }"#,
    );
    let tree = rendered(&mut view);
    view.handle(click(&tree, 0)).expect("told");
    assert_eq!(
        host.0.borrow().toasts,
        [("Saved".to_string(), Some("Undo".to_string()))]
    );
    assert!(
        host.0
            .borrow()
            .logged
            .iter()
            .any(|said| said == "true false")
    );
    view.toast_action().expect("ran");
    assert!(host.0.borrow().logged.iter().any(|said| said == "undone"));

    let problem = problem_rendering(r#"(cx.toast("Hi", { action: { label: "Go" } }), null)"#);
    assert!(
        problem.message().contains("needs a label and run"),
        "{problem}"
    );
}

const FETCHING: &str = r#"
    import { View, text } from "navi";
    export default class extends View {
      init(props, cx) {
        this.said = "waiting";
        this.ask = async (address) => {
          const answer = await cx.fetch(address, { method: "post", headers: { "Content-Type": "application/json" }, body: "{}" });
          const json = await answer.json();
          this.said = `${answer.status} ${answer.ok} ${json.temperature} ${answer.headers["content-type"]}`;
          cx.notify();
        };
        this.ask("https://api.example.com/weather");
      }
      render(cx) { return text(this.said); }
    }"#;

#[test]
fn a_request_is_answered_on_a_later_turn() {
    let (mut view, host) = load(FETCHING);
    assert!(matches!(rendered(&mut view), Node::Text { text, .. } if text == "waiting"));
    let (id, request) = host.0.borrow().fetched[0].clone();
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, "https://api.example.com/weather");
    assert_eq!(
        request.headers,
        [("Content-Type".to_string(), "application/json".to_string())]
    );
    assert_eq!(request.body.as_deref(), Some("{}"));

    view.fetched(
        id,
        Ok(Response {
            status: 200,
            headers: [("content-type".to_string(), "application/json".to_string())].into(),
            body: r#"{"temperature":21}"#.into(),
        }),
    )
    .expect("settled");
    assert!(view.wants_render());
    assert!(matches!(
        rendered(&mut view),
        Node::Text { text, .. } if text == "200 true 21 application/json"
    ));
}

#[test]
fn a_request_that_fails_with_nothing_to_catch_it_stops_the_view() {
    let (mut view, host) = load(FETCHING);
    rendered(&mut view);
    let id = host.0.borrow().fetched[0].0;
    let problem = view
        .fetched(id, Err("the server was not reached".into()))
        .expect_err("stopped");
    assert_eq!(problem.message(), "cx.fetch: the server was not reached");
    assert_eq!(view.problem(), Some(&problem));
}

#[test]
fn a_request_to_a_host_the_mod_does_not_declare_is_refused_on_its_line() {
    let problem = problem_of(
        "import { View } from \"navi\";\n\
         export default class extends View {\n\
         \x20 init(props, cx) {\n\
         \x20   cx.fetch(\"https://elsewhere.example.org/\");\n\
         \x20 }\n\
         \x20 render() { return null; }\n\
         }\n",
    );
    assert!(
        problem.message().contains("is not a host the mod declares"),
        "{problem}"
    );
    assert_eq!(problem.line(), Some(4), "{problem}");
}

#[test]
fn a_request_caught_by_the_script_leaves_the_view_running() {
    let (mut view, _) = load(
        r#"
        import { View, text } from "navi";
        export default class extends View {
          init(props, cx) {
            this.said = "";
            cx.fetch("https://elsewhere.example.org/").catch((error) => { this.said = error.message; });
          }
          render(cx) { return text(this.said); }
        }"#,
    );
    assert!(matches!(
        rendered(&mut view),
        Node::Text { text, .. } if text.contains("not a host the mod declares")
    ));
}

#[test]
fn a_view_has_at_most_eight_requests_under_way() {
    let problem = problem_of(
        r#"
        import { View } from "navi";
        export default class extends View {
          init(props, cx) {
            for (let at = 0; at < 9; at++) cx.fetch("https://api.example.com/" + at);
          }
          render() { return null; }
        }"#,
    );
    assert!(
        problem.message().contains("at most 8 requests"),
        "{problem}"
    );
}

#[test]
fn the_shipped_tasks_add_tick_off_and_clear_with_an_undo() {
    let host = TestHost::default();
    let mut view = View::load(
        "tasks.js",
        include_str!("../../../mods/tasks/tasks.js"),
        "{}",
        Box::new(host.clone()),
    )
    .expect("loaded");
    // The field is the first part of the second row.
    let field = |tree: &Node| match &tree.children()[1].children()[0] {
        Node::Input {
            on_input: Some(typed),
            on_submit: Some(submitted),
            ..
        } => (*typed, *submitted),
        other => panic!("not a field: {other:?}"),
    };
    let tree = rendered(&mut view);
    assert!(matches!(tree.children()[2], Node::Empty { .. }));
    let (typed, submitted) = field(&tree);
    view.handle(Event::Text(typed, "Write the docs".into()))
        .expect("typed");
    view.handle(Event::Text(submitted, "Write the docs".into()))
        .expect("added");

    let tree = rendered(&mut view);
    let Node::List {
        count: 1, children, ..
    } = &tree.children()[2]
    else {
        panic!("not a list of one: {tree:?}");
    };
    assert!(matches!(&children[0], Node::Item { label, .. } if label == "Write the docs"));
    view.handle(click(&tree.children()[2], 0))
        .expect("ticked off");
    assert!(
        host.0
            .borrow()
            .store
            .as_deref()
            .is_some_and(|kept| kept.contains(r#""done":true"#))
    );

    // Its menu clears what is done, and the notice puts it back.
    let tree = rendered(&mut view);
    let Node::Menu { children, .. } = &tree.children()[0].children()[1] else {
        panic!("not a menu");
    };
    let Node::MenuItem {
        on_select: Some(clear),
        ..
    } = &children[1]
    else {
        panic!("not an action");
    };
    view.handle(Event::Click(*clear)).expect("cleared");
    assert_eq!(
        host.0.borrow().toasts,
        [("1 task cleared".to_string(), Some("Undo".to_string()))]
    );
    assert!(matches!(
        rendered(&mut view).children()[2],
        Node::Empty { .. }
    ));
    view.toast_action().expect("undone");
    assert!(matches!(
        rendered(&mut view).children()[2],
        Node::List { count: 1, .. }
    ));
}
