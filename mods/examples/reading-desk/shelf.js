// The shelf, a page of the mod: every tab of the window, by space.

import { View, stack, item, text } from "navi";

export default class Shelf extends View {
  render(cx) {
    const tabs = cx.tabs();
    const parts = [];
    for (const space of cx.spaces()) {
      const here = tabs.filter((tab) => tab.space === space.id);
      if (here.length === 0) continue;
      parts.push(text(space.name, { tone: "muted", size: "xs" }));
      for (const tab of here) {
        parts.push(item({ icon: tab.asleep ? "moon" : "globe", label: tab.title, active: tab.active }));
      }
    }
    return stack({ gap: 1 }, ...parts);
  }
}
