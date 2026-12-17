// A timer at the foot of the sidebar: click to start it, click again to
// pause. While it runs, a bar shows how far it has come. What it is doing
// is kept in its store: every window shows the same timer, and it goes on
// after the browser starts again.
//
// How long it runs is the "minutes" of the manifest's props: copy the mod
// to change it.

import { View, stack, item, progress } from "navi";

const SECOND = 1000;

export default class FocusTimer extends View {
  init(props) {
    this.length = (props.minutes ?? 25) * 60 * SECOND;
    // The timer that draws the time left, while there is one.
    this.ticking = null;
  }

  render(cx) {
    // Running: { endsAt }. Paused: { left }. Neither: not started.
    const { endsAt, left } = cx.store.get("state") ?? {};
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
      return stack(
        { gap: 1 },
        item({
          icon: "pause",
          label: "Focus",
          detail: clock(remaining),
          active: true,
          onClick: () => this.change(cx, { left: remaining }),
        }),
        progress({ value: 1 - remaining / this.length }),
      );
    }
    if (left !== undefined) {
      return stack(
        { gap: 0 },
        item({
          icon: "play",
          label: "Paused",
          detail: clock(left),
          onClick: () => this.change(cx, { endsAt: Date.now() + left }),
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
      detail: clock(this.length),
      onClick: () => this.change(cx, { endsAt: Date.now() + this.length }),
    });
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

// A length of time as a clock shows it: 25:00.
function clock(milliseconds) {
  const seconds = Math.ceil(milliseconds / SECOND);
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}
