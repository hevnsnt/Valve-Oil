## Why

A Box slot ran out mid-print on a Max 4, and the end of its filament never reached the toolhead (issue #463). The tail was still in the Box and tube, and the extruder had chewed the filament, so the toolhead sensor kept reading filament. The print ran 84 minutes with nothing coming out and reported itself finished. The toolhead sensor is the only runout signal Valve Oil acts on, so nothing stopped it.

The path from a slot's inlet to the toolhead sensor is known: about 285 mm to the hub and 845 mm on to the sensor on a Plus 5, and about 1010 mm from the hub on a Max 4 (`docs/qidi-box.md`, `openspec/observations/qidi-box/hardware-and-protocols.md`). Once the printing slot's inlet has cleared, a tail that hasn't reached the toolhead after the extruder has pulled well past that length is stuck.

## What Changes

- While a print runs from a Box slot whose inlet sensor is clear and the toolhead sensor, switched on, still sees filament, Valve Oil counts how far the extruder moves on that tool and slot. At 2000 mm the print pauses, and the pause is a tangle of that slot: the slot is marked Tangled, the console says why, and the backup order or the runout setting continues the print once the slot unloads, as after QIDI's own tangle pause.
- Filament back at the inlet, a toolhead sensor that clears or is switched off, another tool or slot, and the print's end start the count over.

Not part of this change: a per-printer length (2000 mm clears the longest known path, the Max 4's, with room for an extruder that slips), using the Box buffer switch, which Valve Oil can't read reliably yet, and detecting a spool that stops feeding with filament still at the inlet, which QIDI's wrap check covers.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `pause-cancel-and-resume`: a new requirement, A stuck Box tail pauses the print, and the tangle requirements cover its pause.

## Impact

- `installer/klipper/extras/box_runout_continue.py` and `installer/tests/gcode_flow/test_runout_continue.py`.
- `docs/qidi-box.md` and `CHANGELOG.md`.
