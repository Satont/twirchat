# Align Add channel confirm button to input edge

The `Add` button inside `AddChannelForm`'s input container previously inherited `paddingRight: 12`
and `paddingTop: 2` / `paddingBottom: 2`, leaving a 12 px gap on the right and 2 px gaps on the top
and bottom between the button and the input border.

Removing the container's right and vertical padding, stretching the row with `overflow: 'hidden'`,
and matching the button's right corner radii (`7px`, matching the `8px` outer radius minus the
`1px` border) makes the confirm button sit flush against the right, top, and bottom inner edges of
the input box.

## Before

The `Add` button floats inside the input container with a gap from the right, top, and bottom
borders:

![Add channel modal before](before.png)

## After

The `Add` button sits flush against the right, top, and bottom edges of the input container:

![Add channel modal after](after.png)

## Checks

- `bun run fix`, `bun run check`, `bun run test`: passed.
- Isolated GUI QA (`qa:gui`) at 420×340 (before/after screenshots) and `qa-popups.tsx`
  `AddChannelModal` bounds check (`assertPlatformButtonsFit`): passed.
