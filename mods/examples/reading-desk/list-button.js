// A button among those of the address: it opens the reading list over the
// window.

import { View, button } from "navi";

export default class ListButton extends View {
  render(cx) {
    return button({
      icon: "bookmark-simple",
      variant: "ghost",
      size: "sm",
      onClick: () => cx.openOverlay("list"),
    });
  }
}
