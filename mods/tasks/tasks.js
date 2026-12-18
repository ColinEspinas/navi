// A short list of things to do, in the new tab page: type one and press
// Enter to add it, click it to tick it off. The list is kept in the mod's
// store, so every window shows the same one.
//
// It is also an example of a view's parts: a field, a select, a menu, a
// tooltip, tags, a ring, a long list, and a notice with an action.

import { View, stack, row, text, input, select, menu, tooltip, tag, ring, list, item, empty, divider } from "navi";

const SHOWN = ["All", "To do", "Done"];

export default class Tasks extends View {
  init() {
    // What is typed in the field, and which tasks show.
    this.typed = "";
    this.shown = "All";
  }

  render(cx) {
    const tasks = cx.store.get("tasks") ?? [];
    const done = tasks.filter((task) => task.done).length;
    const listed = tasks.filter(
      (task) => this.shown === "All" || (this.shown === "Done") === task.done,
    );

    return stack(
      { gap: 2 },
      row(
        { justify: "between" },
        row(
          { gap: 2 },
          tooltip(
            `${done} of ${tasks.length} done`,
            ring({ value: tasks.length === 0 ? 0 : done / tasks.length, tone: done === tasks.length && done > 0 ? "green" : "orange" }),
          ),
          text("Tasks", { weight: "medium" }),
          tag(`${tasks.length - done} to do`, { tone: tasks.length - done > 0 ? "blue" : "green" }),
        ),
        menu({
          icon: "dots-three",
          variant: "ghost",
          size: "xs",
          items: [
            { label: "Tick off all", icon: "check-square", disabled: done === tasks.length, onSelect: () => this.save(cx, tasks.map((task) => ({ ...task, done: true }))) },
            { label: "Clear done", icon: "minus-circle", disabled: done === 0, onSelect: () => this.clear(cx, tasks) },
            divider(),
            { label: "Clear all", icon: "trash", danger: true, disabled: tasks.length === 0, onSelect: () => this.clear(cx, tasks, true) },
          ],
        }),
      ),
      row(
        { gap: 2 },
        input({
          value: this.typed,
          placeholder: "Add a task",
          icon: "plus",
          onInput: (typed) => {
            this.typed = typed;
          },
          onSubmit: (typed) => {
            const words = typed.trim();
            if (words === "") return;
            this.typed = "";
            this.save(cx, [...tasks, { words, done: false }]);
          },
        }),
        select({ options: SHOWN, value: this.shown, onChange: (shown) => {
          this.shown = shown;
          cx.notify();
        } }),
      ),
      listed.length === 0
        ? empty({ title: tasks.length === 0 ? "Nothing to do" : "None here", hint: tasks.length === 0 ? "Tasks you add show here" : undefined, icon: "list-checks" })
        : list({
            count: listed.length,
            rows: 6,
            key: "tasks",
            row: (at) => {
              const task = listed[at];
              return item({
                icon: task.done ? "check-circle" : "circle",
                label: task.words,
                onClick: () => this.save(cx, tasks.map((one) => (one === task ? { ...one, done: !one.done } : one))),
              });
            },
          }),
    );
  }

  // Keeps the tasks, and has the view drawn again.
  save(cx, tasks) {
    cx.store.set("tasks", tasks);
    cx.notify();
  }

  // Takes away the tasks done, or all of them, and offers them back.
  clear(cx, tasks, all = false) {
    const kept = all ? [] : tasks.filter((task) => !task.done);
    const gone = tasks.length - kept.length;
    this.save(cx, kept);
    cx.toast(gone === 1 ? "1 task cleared" : `${gone} tasks cleared`, {
      action: { label: "Undo", run: () => this.save(cx, tasks) },
    });
  }
}
