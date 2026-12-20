# Proposal

## Why

Valve Oil warns when a Box is too humid for its filament and says to dry it, but drying a Box with its filament fed leaves the spools still. Valve Oil turns only empty slots' spools while a Box heats, so an operator who wants every spool dried evenly has to unload and eject each slot by hand, then pick a temperature and a time that suit every filament in the Box, and guess when the filament is dry. The maintainer asked for one action that does all of it.

## What Changes

- A dry of one USB Box's filament, asked for from Valve Oil UI or the VO screen, with every step on the touchscreen.
- On confirm, refused during a print, the Box's slot loaded at the toolhead unloads and every slot with filament ejects, one at a time, through the Box's own unload and eject. A failed step stops the dry with the slot and the reason, and nothing heats.
- The touchscreen asks the operator to secure each filament end, then the Box heats through Valve Oil's timed Box heat, so every screen shows it drying and its empty slots turn their spools.
- The temperature is the lowest Box drying temperature of the slots' filaments in the filament library, and the time cap the longest Box drying time. The dry lasts at least 2 hours, then stops once the Box air has held no more water than the room's air did when drying started for 30 minutes. Relative humidity alone falls as the Box warms, and a stop on it flattening ended a Plus 5 dry at 2 hours while the spools still gave off water.
- When it ends, the touchscreen lists the slots to feed back in and ticks each off as its inlet sees filament.
- A cancel at any step turns the heat off. A Klipper restart ends the dry with the heat off.

## Capabilities

### Modified Capabilities

- `qidi-box-heat-and-spools`: drying one Box's filament, from the request through feeding the slots back in.

## Impact

This adds a Klipper module with its status and commands, gives Box heat a stop that the module calls, and holds the heat start to Valve Oil's installer lock as other drying starts are. Valve Oil UI and the VO screen get the request and the touchscreen walk-through in later tasks.

The dry refuses to start during a print but doesn't refuse print starts once its ejects are done, as timed Box heat lets a print run. Several Boxes can't dry at once, since the touchscreen walks one operator through one Box. The dry isn't saved across a Klipper restart, since nothing heats after a restart and the operator can ask again.
