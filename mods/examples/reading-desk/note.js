// A line at the top of the sidebar: what the user is reading for. A click
// on it opens the shelf, a page of its own.

import { View, item } from "navi";

export default class Note extends View {
  render(cx) {
    const { side } = cx.layoutOptions();
    return item({
      icon: "notepad",
      label: side === "left" ? "Reading, tabs on the left" : "Reading",
      onClick: () => cx.open("about:mod/reading-desk/shelf"),
    });
  }
}
