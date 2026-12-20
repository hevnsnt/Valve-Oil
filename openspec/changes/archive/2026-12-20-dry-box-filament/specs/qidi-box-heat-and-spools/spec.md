## ADDED Requirements

### Requirement: Drying a QIDI Box's filament
Between prints, Valve Oil configuration SHALL dry one USB QIDI Box's filament only once the touchscreen confirms it. It SHALL unload the Box's slot loaded at the toolhead, eject each slot with filament in turn, wait for the operator to secure the filament ends, then heat the Box as timed heat at the lowest drying temperature of those slots' filaments, for at most their longest drying time. After 2 hours it SHALL stop once the Box air has held no more water than the room's air did when drying started for 30 minutes.

#### Scenario: Asked for from either UI
- **WHEN** Valve Oil UI or the VO screen asks to dry Box 1 between prints
- **THEN** nothing moves or heats, and the touchscreen asks to confirm

#### Scenario: Confirmed with a slot loaded
- **WHEN** the dry is confirmed with 1B loaded at the toolhead and filament in 1A, 1B, and 1D
- **THEN** 1B unloads, then 1A, 1B, and 1D eject one at a time, as the Box card's unload and eject run between prints
- **AND** the Box doesn't heat until the operator confirms the filament ends are secured

#### Scenario: Refused
- **WHEN** a dry is asked for or confirmed while a print is printing or paused, or confirmed when none of the slots' filaments has a drying temperature in the filament library
- **THEN** nothing moves or heats, and the reason is shown

#### Scenario: A slot doesn't eject
- **WHEN** a slot's eject fails or leaves filament at its inlet
- **THEN** the dry stops with the slot and the reason, no later slot moves, and the Box doesn't heat

#### Scenario: The filament stops giving off moisture
- **WHEN** the Box has dried 2 hours and, over the last 30 minutes, its air has held no more water per cubic metre than the room's air did when drying started, from the Box sensor's humidity and temperature
- **THEN** its heat turns off, and the printer reports how long it dried, the humidity at the start and the end, and the slots to feed back
- **AND** each slot counts as fed once its inlet sensor sees filament, and the dry ends when all are fed or the operator dismisses it

#### Scenario: The time cap
- **WHEN** the Box air holds more water than the room's did, or can't be read, until the longest drying time has passed
- **THEN** the heat turns off at that time

#### Scenario: Cancelled
- **WHEN** the operator cancels at any step
- **THEN** the heat turns off and no further slot moves, once a slot's unload or eject under way has finished

#### Scenario: Klipper restart, power loss, or a lost connection
- **WHEN** Klipper restarts or the power is lost during a dry
- **THEN** the dry ends, and the Box doesn't heat until an operator starts it again
- **AND** while Moonraker's connection is lost the dry carries on, and both screens show its state once they reconnect
