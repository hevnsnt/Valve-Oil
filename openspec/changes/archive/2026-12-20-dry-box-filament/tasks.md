# Tasks

## 1. Klipper

- [x] 1.1 Add `vo_box_dry` with `VO_BOX_DRY`, `VO_BOX_DRY_CONFIRM`, `VO_BOX_DRY_SECURED`, `VO_BOX_DRY_CANCEL`, and `VO_BOX_DRY_DONE`, its status, the unload and ejects one slot at a time, the temperature and time cap from the filament library, the humidity stop rule, and the feed-back tracking. Test the whole flow with fakes and through QIDI's stand-ins on every printer.
- [x] 1.2 Give `vo_box_heat` a stop the dry calls, and hold `VO_BOX_DRY_SECURED` to the installer lock in `print_guard.py`.
- [x] 1.3 Register the module in `installer/package.yaml` and `vo-macros`.
- [x] 1.4 Stop on the Box air's water against the room's, from the Box sensor's humidity and temperature, rather than on the humidity flattening.

## 2. Valve Oil UI

- [x] 2.1 Add Dry filament to the Box card, sending `VO_BOX_DRY BOX=<n>`, shown only between prints where `vo_box_dry` reports Boxes. Show the dry's state while it runs, with Cancel. Translate it and test it.

## 3. VO screen

- [x] 3.1 Add Dry filament to the Box tab, and the walk-through from `vo_box_dry`'s status: confirm, unload and eject progress per slot, the secure prompt, drying with its time and humidity, the slots to feed back, and errors, with Cancel at every step. Add fixtures in English and Russian, and rebuild the packaged vo-services.

## 4. Delivery

- [x] 4.1 Add a CHANGELOG.md line, and describe the dry in `docs/qidi-box.md` and its commands in `docs/settings.md`.
- [x] 4.2 Describe Dry filament in `docs/valve-oil-ui.md` and `docs/vo-screen.md` once both screens have it.
- [ ] 4.3 Dry a Box with a loaded slot on a Max 4 and a Plus 5, and check the unload, the ejects, the heat, the stop, and feeding the slots back.
- [x] 4.4 Run the checks, sync the change's specs, and archive the change.
