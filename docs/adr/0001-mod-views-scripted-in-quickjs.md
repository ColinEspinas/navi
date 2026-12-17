# Mod views are scripted in QuickJS, and drawn by the browser with fndn

A mod can add a view to the browser's own interface: first a block in the
sidebar. As in herdr, the mod's script describes the view and the browser
draws it: the script is JavaScript, run by QuickJS (through `rquickjs`)
inside the browser's own process, and what it returns is a tree of fndn's
components named for what they are (a row, a button, a switch, a line of
text in the second ink), never colours, sizes or HTML. The browser draws
that tree with the same components as its own views, so a mod looks and
moves like the rest of the browser, and follows the theme.

What a view's script can reach is what the browser hands it: the tabs and
spaces of its window, the commands, a store of its own, and timers. No
network, no programs, no files: those are added later only as permissions
the manifest names and the user sees.

## Considered options

- **A page of its own, in Chromium**: the script would run sandboxed in a
  page process and talk to the browser through messages. Refused for views:
  each mod would cost a renderer process, every render would cross
  processes, and a web page drawing the interface is what the browser was
  made not to be.
- **Lua, or another language**: a smaller runtime, but a second language
  for people who already write the mods' site scripts in JavaScript.
- **The raw UI toolkit, as herdr exposes GPUI**: everything is possible,
  and every mod picks its own colours and spacing. Refused: Navi's look is
  fndn's, and a mod that cannot draw outside it cannot clash with it.

## Consequences

A mod's view runs in the browser's process, unsandboxed: QuickJS keeps it
from the system only as far as the browser exposes nothing more, and a
fault in QuickJS is a fault in the browser. The vocabulary of components
has to grow with what mods ask for, and each addition is a decision.
