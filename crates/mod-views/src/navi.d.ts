// The module a Navi mod's view imports from: `import { View, stack, item } from "navi"`.
// It is the API of navi.js, as the browser gives it to each view's script.
// For completion in an editor, start a view's script with:
//   // @ts-check
//   /// <reference path="../navi.d.ts" />
// A method's parameters are not typed by the class it extends: write
//   /** @param {import("navi").Cx} cx */
// above `render(cx)` for `cx` to be checked too.

declare module "navi" {
  /** The name of a command, as a mod's `keys` names them. */
  export type CommandName = string;

  /** The name of one of fndn's icons, as "clock". */
  export type IconName = string;

  /** A step of space between parts, from 0 to 4. */
  export type Gap = 0 | 1 | 2 | 3 | 4;

  /** A part of a view, made by one of this module's functions. */
  export interface Part {
    readonly kind: string;
  }

  /**
   * What a layout holds: parts, strings (each a `text`), and `null`,
   * `undefined` or `false`, which are left out. Arrays are laid flat.
   */
  export type Child = Part | string | null | undefined | false | Child[];

  /** A tab of the window, of any space, as `cx.tabs()` gives it. */
  export interface Tab {
    /** Stays the tab's while the window is open. */
    readonly id: number;
    readonly title: string;
    readonly address: string;
    readonly pinned: boolean;
    /** The tab the window shows. */
    readonly active: boolean;
    /** Put to sleep: it has no page until it is shown again. */
    readonly asleep: boolean;
    /** The id of the space it is in. */
    readonly space: number;
  }

  /** A space of the window, as `cx.spaces()` gives it. */
  export interface Space {
    readonly id: number;
    readonly name: string;
    /** The space whose tabs the window shows. */
    readonly shown: boolean;
  }

  /** What JSON can write: what the store keeps. */
  export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

  /** What the browser lends a view. It reaches nothing else. */
  export interface Cx {
    /** The tabs of the window, those of every space, in their order. Reading them has the view drawn again when they change. */
    tabs(): Tab[];
    /** The spaces of the window, in their order. */
    spaces(): Space[];
    /** Draws the view again once what runs now has returned. */
    notify(): void;
    /** Runs a command, named as in `keys`: one of the browser's, or a mod's as `"focus-timer.start"`. Throws for a name that is no command. */
    run(command: CommandName | `${string}.${string}`): void;
    /**
     * Listens for the mod's own commands, those of its `commands`: `run` is given the
     * command's id and its arguments, an empty object when it was given none. Call it
     * once, in `init`; a later call replaces `run`. The view is drawn again after it runs.
     */
    onCommand(run: (id: string, args: { [key: string]: Json }) => void): void;
    /** Opens an `http` or `https` address in a new tab. */
    open(address: string): void;
    /** Writes to the browser's log, under the mod's id. */
    log(...values: unknown[]): void;
    /** What the view keeps, 64 KiB at most in all, shared by the mod's views in every window. */
    readonly store: {
      get(key: string): Json | undefined;
      /** `undefined` takes the key away. */
      set(key: string, value: Json | undefined): void;
    };
    readonly timer: {
      /** Runs `run` every `milliseconds`, 250 at the shortest. A view keeps at most 16 timers. Gives the timer's id. */
      every(milliseconds: number, run: () => void): number;
      stop(id: number): void;
    };
  }

  /**
   * The class a view's default export extends.
   *
   * `init(props, cx)` runs once, as the view starts. `render(cx)` gives
   * what the view shows: one part, or `null` for nothing.
   */
  export class View {
    init?(props: { [key: string]: Json }, cx: Cx): void;
    render(cx: Cx): Part | null | undefined | false;
  }

  /** Parts one under the other. Items one after the other are the rows of one list. */
  export function stack(props: { gap?: Gap }, ...parts: Child[]): Part;
  export function stack(...parts: Child[]): Part;

  /** Parts side by side, in the middle of the row's height. */
  export function row(
    props: { gap?: Gap; justify?: "start" | "between" | "end" },
    ...parts: Child[]
  ): Part;
  export function row(...parts: Child[]): Part;

  /** Words, at most 500 characters. */
  export function text(
    words: string,
    props?: {
      tone?: "default" | "muted" | "faint";
      size?: "sm" | "xs";
      weight?: "regular" | "medium";
    },
  ): Part;

  /** A row of the sidebar, as a tab's. An `active` item is filled. */
  export function item(props: {
    label: string;
    icon?: IconName;
    /** A whole number, drawn as a count, or a few words. */
    detail?: string | number;
    active?: boolean;
    onClick?: () => void;
  }): Part;

  /** A button, with a label, an icon, or both. */
  export function button(props: {
    label?: string;
    icon?: IconName;
    variant?: "outline" | "ghost" | "secondary";
    size?: "sm" | "xs";
    onClick?: () => void;
  }): Part;

  /** A switch, with its label before it. `onChange` is given what it is to become. */
  export function setting(props: {
    label: string;
    on?: boolean;
    onChange?: (on: boolean) => void;
  }): Part;

  /** One of fndn's icons. */
  export function icon(name: IconName): Part;

  /** Keys to press, as "Ctrl+T". */
  export function kbd(keys: string): Part;

  /** A whole number, as a badge. */
  export function count(value: number): Part;

  /** A hairline between parts. */
  export function divider(): Part;

  /** A bar from 0 to 1, or one that sweeps when `value` is left out. */
  export function progress(props?: { value?: number }): Part;

  /** What shows where there is nothing to show. */
  export function empty(props: { title: string; hint?: string; icon?: IconName }): Part;
}
