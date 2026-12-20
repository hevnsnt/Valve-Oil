## ADDED Requirements

### Requirement: A stuck Box tail pauses the print
When the extruder has moved 2000 mm on the same tool and slot since the printing Box slot's inlet sensor cleared, and the toolhead sensor, switched on, still sees filament, Valve Oil SHALL pause the print as for a tangled spool of that slot. Filament back at the inlet, a toolhead sensor that clears or is switched off, another tool or slot, and the print's end SHALL start the count over.

#### Scenario: The tail stops short of the toolhead
- **WHEN** the printing Box slot's inlet clears and the extruder then moves 2000 mm on that tool and slot while the toolhead sensor still sees filament
- **THEN** the print pauses as for a tangled spool of that slot, and the console says the slot ran out and its last filament stopped short of the toolhead

#### Scenario: A tail still on its way
- **WHEN** the printing slot's inlet clears and the extruder moves 1500 mm, or the slot is refilled at its inlet partway
- **THEN** the print carries on

#### Scenario: The toolhead sensor is off
- **WHEN** the same happens with the toolhead filament sensor switched off
- **THEN** the print carries on without pausing

## MODIFIED Requirements

### Requirement: Continue after a tangled Box spool
When QIDI's USB Box code pauses a print because the Box can't feed the printing slot (`QDE_004_013`), or Valve Oil pauses it because the printing slot's tail stopped short of the toolhead, Valve Oil SHALL treat the pause as a runout of the tool's slot, reported as tangled, with the same automatic continue and choices except the external spool. Continuing SHALL first unload the tangled slot and SHALL load the chosen slot only when the toolhead and hub sensors then read clear.

#### Scenario: Same type takes over
- **WHEN** 1A's PETG spool stops turning with `type`, QIDI's Box code pauses the print, and 1B holds PETG
- **THEN** 1A unloads, 1B loads, the print carries on from 1B at its temperature, and no pause alert plays

#### Scenario: Pause
- **WHEN** the same happens with `pause` and no backups
- **THEN** the print stays paused, the pause alert plays with the reason `tangled`, and 1B is offered but not 1A or the external spool

#### Scenario: The tangled slot doesn't unload
- **WHEN** 1A's filament stays at the toolhead after its unload
- **THEN** nothing else loads, the tool keeps 1A, and the runout card says 1A didn't unload

### Requirement: Tangled Box slots
A Box slot a print paused for as tangled SHALL be saved as Tangled in `vo_box_tangled`, across restarts, until `VO_BOX_TANGLE_CLEAR SLOT=<n>` clears it or the print resumes from it. A Tangled slot SHALL NOT be offered or picked after a runout, offered as a backup, or loaded with `LOAD_FILAMENT_CONTROL`, and SHALL eject as before.

#### Scenario: Freed by hand
- **WHEN** the operator frees 1A's filament during the pause and resumes
- **THEN** the print carries on from 1A, and 1A is no longer Tangled

#### Scenario: Loading a Tangled slot
- **WHEN** an operator loads a Tangled slot
- **THEN** the load is refused with how to clear the mark, and the slot loads once it's cleared

#### Scenario: Between prints
- **WHEN** QIDI's Box code reports a tangle with no print running
- **THEN** nothing pauses and no slot is marked
