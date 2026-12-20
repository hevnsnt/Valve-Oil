"""Drying one QIDI Box's filament (vo_box_dry) through QIDI's own unload and eject, on every printer.

A spool turning in the Box's heat must have no filament fed out of it, so the dry unloads the slot at the toolhead and
ejects every slot through the same commands the Box card sends, then heats the Box through Valve Oil's timed Box
heat."""
from __future__ import annotations

from installer.runtime.locking import acquire
from installer.tests.gcode_flow import checks
from installer.tests.gcode_flow.printer import FIRMWARE, FlowPrinter
from installer.tests.gcode_flow.qidi import BoxSetup

BOX_COMMANDS = ("UNLOAD_FILAMENT_CONTROL", "EJECT_FILAMENT_CONTROL")


class BoxDryTests(checks.FlowTestCase):
    def printer(self, printer_id):
        """One Box with 1B loaded at the toolhead and filament in 1A, 1B, and 1D, all QIDI PLA, between prints."""
        box = BoxSetup(boxes=1, enable_box=1, loaded_slot="slot1", inlets=frozenset({"slot0", "slot1", "slot3"}))
        printer = FlowPrinter(printer_id, box=box,
                              variables={"filament_slot%d" % slot: "QFA01" for slot in (0, 1, 3)})
        printer.set_filament_detected(True)
        printer.idle()
        printer.toolhead.extruder.heater.targets.clear()
        return printer

    def test_the_box_unloads_and_ejects_cold_then_heats_once_secured(self):
        """The slot at the toolhead has to come out before the Box can eject it, and every eject runs QIDI's own,
        cold between prints as the Box card's are. The heat waits for the operator to secure the filament ends."""
        for printer_id in (*FIRMWARE, "q2"):
            with self.subTest(printer=printer_id):
                printer = self.printer(printer_id)
                printer.operator("VO_BOX_DRY BOX=1")
                self.assertEqual(printer.status("vo_box_dry")["state"], "confirm")
                self.assertEqual([c.line for c in printer.trace if c.name in BOX_COMMANDS], [])
                printer.operator("VO_BOX_DRY_CONFIRM")
                printer.reactor.advance(printer.reactor.monotonic() + 600.)
                status = printer.status("vo_box_dry")
                self.assertEqual(status["state"], "secure", status["error"])
                self.assertEqual([c.line for c in printer.trace if c.name in BOX_COMMANDS],
                                 ["UNLOAD_FILAMENT_CONTROL SLOT=1", "EJECT_FILAMENT_CONTROL SLOT=0",
                                  "EJECT_FILAMENT_CONTROL SLOT=1", "EJECT_FILAMENT_CONTROL SLOT=3"])
                self.assertEqual([t for t in printer.toolhead.extruder.heater.targets if t > 0], [])
                self.assertEqual(printer.status("heater_generic heater_box1")["target"], 0.)
                checks.assert_no_errors(self, printer)
                printer.operator("VO_BOX_DRY_SECURED")
                self.assertEqual(printer.status("vo_box_dry")["state"], "drying")
                self.assertEqual(printer.status("heater_generic heater_box1")["target"], 45.)
                self.assertIsNotNone(printer.status("vo_box_heat")["end_times"][0])
                printer.operator("VO_BOX_DRY_CANCEL")
                self.assertEqual(printer.status("heater_generic heater_box1")["target"], 0.)
                self.assertEqual(printer.status("vo_box_dry")["state"], "idle")

    def test_the_installer_lock_refuses_the_heat_start(self):
        """Box drying doesn't start while Valve Oil's installer runs, which would restart Klipper under it."""
        printer = self.printer("max4")
        printer.operator("VO_BOX_DRY BOX=1")
        printer.operator("VO_BOX_DRY_CONFIRM")
        printer.reactor.advance(printer.reactor.monotonic() + 600.)
        with acquire(printer.root / ".vo_installer.lock"), \
                self.assertRaisesRegex(printer.command_error, "installer is running"):
            printer.run("VO_BOX_DRY_SECURED")
        self.assertEqual(printer.status("vo_box_dry")["state"], "secure")
        self.assertEqual(printer.status("heater_generic heater_box1")["target"], 0.)
