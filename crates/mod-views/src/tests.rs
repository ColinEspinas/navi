//! The views, run as the browser runs them, on a host that keeps what it is
//! asked.

use crate::{Detail, Event, Host, Node, Space, Tab, View};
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
        ]
        .contains(&name)
    }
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
    let mut view = View::load(
        "focus-timer.js",
        include_str!("../../../mods/focus-timer/focus-timer.js"),
        r#"{"minutes":1}"#,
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
    let mut view = View::load(
        "focus-timer.js",
        include_str!("../../../mods/focus-timer/focus-timer.js"),
        r#"{"minutes":1}"#,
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
}
