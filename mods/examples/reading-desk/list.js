// The reading list: the tabs of the window that are asleep, the ones put
// aside for later. A click goes to one and closes the list.

import { View, stack, item, empty } from "navi";

export default class List extends View {
  render(cx) {
    const later = cx.tabs().filter((tab) => tab.asleep && !tab.pinned);
    if (later.length === 0) {
      return empty({ title: "Nothing put aside", hint: "Tabs that fall asleep show here.", icon: "moon" });
    }
    return stack(
      { gap: 0 },
      ...later.slice(0, 8).map((tab) =>
        item({
          icon: "moon",
          label: tab.title,
          onClick: () => {
            cx.open(tab.address);
            cx.closeOverlay();
          },
        }),
      ),
    );
  }
}
