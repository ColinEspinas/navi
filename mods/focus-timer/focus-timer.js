// A timer at the foot of the sidebar: click to start it, click again to
// pause. While it runs, a bar shows how far it has come. What it is doing
// is kept in its store: every window shows the same timer, and it goes on
// after the browser starts again.
//
// How long it runs, and whether its bar shows, are its options: the Mods
// page changes them, and the view is drawn again. Its commands (see "commands" in mod.json) start, pause and
// reset it from a key or the command bar; "start" takes "minutes" too.

import { View, stack, item, progress } from "navi";

const SECOND = 1000;
const MINUTE = 60 * SECOND;

export default class FocusTimer extends View {
  init(props, cx) {
    // The timer that draws the time left, while there is one.
    this.ticking = null;
    cx.onCommand((id, args) => this.command(cx, id, args));
  }

  render(cx) {
    const { bar = true } = cx.options();
    // Running: { endsAt, length }. Paused: { left, length }. Neither: not
    // started. `length` is how long it was started for.
    const { endsAt, left, length = chosen(cx) } = cx.store.get("state") ?? {};
    const remaining = endsAt === undefined ? undefined : Math.max(0, endsAt - Date.now());
    this.tick(cx, remaining > 0);

    if (remaining === 0) {
      return item({
        icon: "check-circle",
        label: "Time for a break",
        active: true,
        onClick: () => this.change(cx, {}),
      });
    }
    if (remaining !== undefined) {
      const running = item({
        icon: "pause",
        label: "Focus",
        detail: clock(remaining),
        active: true,
        onClick: () => this.change(cx, { left: remaining, length }),
      });
      if (!bar) return running;
      return stack({ gap: 1 }, running, progress({ value: 1 - remaining / length }));
    }
    if (left !== undefined) {
      return stack(
        { gap: 0 },
        item({
          icon: "play",
          label: "Paused",
          detail: clock(left),
          onClick: () => this.change(cx, { endsAt: Date.now() + left, length }),
        }),
        item({
          icon: "arrow-counter-clockwise",
          label: "Start over",
          onClick: () => this.change(cx, {}),
        }),
      );
    }
    return item({
      icon: "hourglass",
      label: "Focus",
      detail: clock(chosen(cx)),
      onClick: () => this.change(cx, { endsAt: Date.now() + chosen(cx), length: chosen(cx) }),
    });
  }

  // Runs one of the mod's commands. "start" goes on from a pause, or
  // starts the timer; given "minutes", it starts over for that long.
  command(cx, id, args) {
    const { endsAt, left, length = chosen(cx) } = cx.store.get("state") ?? {};
    const running = endsAt !== undefined && endsAt > Date.now();
    if (id === "start") {
      if (Number.isFinite(args.minutes) && args.minutes > 0) {
        const asked = args.minutes * MINUTE;
        this.change(cx, { endsAt: Date.now() + asked, length: asked });
      } else if (left !== undefined) {
        this.change(cx, { endsAt: Date.now() + left, length });
      } else if (!running) {
        this.change(cx, { endsAt: Date.now() + chosen(cx), length: chosen(cx) });
      }
    } else if (id === "pause" && running) {
      this.change(cx, { left: endsAt - Date.now(), length });
    } else if (id === "reset") {
      this.change(cx, {});
    }
  }

  // Keeps what the timer does now, and has it drawn again.
  change(cx, state) {
    cx.store.set("state", state);
    cx.notify();
  }

  // Draws the view again once a second while the timer runs, and not
  // otherwise.
  tick(cx, running) {
    if (running && this.ticking === null) {
      this.ticking = cx.timer.every(SECOND, () => cx.notify());
    } else if (!running && this.ticking !== null) {
      cx.timer.stop(this.ticking);
      this.ticking = null;
    }
  }
}

// How long the timer runs when started, as its options say.
function chosen(cx) {
  return (cx.options().minutes ?? 25) * MINUTE;
}

// A length of time as a clock shows it: 25:00.
function clock(milliseconds) {
  const seconds = Math.ceil(milliseconds / SECOND);
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}
