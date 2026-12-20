"""vo_box_dry: drying one QIDI Box's filament, from the request through the unload, the ejects, the heat, and feeding
the slots back in, against a Box whose sensors follow QIDI's unloads and ejects and Valve Oil's own timed Box heat."""
from __future__ import annotations

import types
import unittest

from installer.tests.klipper.test_box_heat import Heaters
from installer.tests.klipper.test_box_slots import Config, GCmd, GCode, Printer, SaveVariables
from installer.tests.klipper_fakes import CommandError, load_extra

HOUR = 3600.
MINUTE = 60.
PLA = {"type": "PLA", "filament_dev_ams_drying_temperature": ["45", "45"], "filament_dev_ams_drying_time": ["12", "12"]}
PETG = {"type": "PETG", "filament_dev_ams_drying_temperature": ["65", "65"], "filament_dev_ams_drying_time": ["8", "8"]}
QUICK = {"type": "PETG", "filament_dev_ams_drying_temperature": ["50"], "filament_dev_ams_drying_time": ["4"]}
NO_DRYING = {"type": "PLA"}
# The library while it can't be read.
UNREADABLE = "unreadable"


class QidiGCode(GCode):
    """Klipper's gcode, where a command run inside another runs too."""

    def run_script_from_command(self, script):
        self.scripts.append(script)
        self.run_script(script)


class Library:
    """vo_filament_library: by_id and entries."""

    def __init__(self, filaments):
        self.filaments = filaments

    def entries(self):
        return None if self.filaments is None else {name: entry for name, entry in self.filaments.values()}

    def by_id(self, filament_id):
        if self.filaments is None or filament_id not in self.filaments:
            return None
        name, entry = self.filaments[filament_id]
        return {"id": filament_id, "name": name, "entry": entry}


class Tracker:
    """vo_box_loaded_slot's sensor readings, from the Box."""

    def __init__(self, box):
        self.box = box
        self.slots = {"slot%d" % number: object() for number in range(4 * box.count)}

    def inlets(self):
        return {slot: self.box.inlet.get(slot) for slot in self.slots}

    def toolhead_filament(self):
        return self.box.toolhead

    def hub_occupied(self):
        return self.box.hub


class Box:
    """A printer with USB QIDI Boxes: QIDI's unload and eject move the sensors, a failing eject leaves its slot as
    `fail` says, Valve Oil's timed Box heat (vo_box_heat) heats them, and each Box's humidity sensor reads `humidity(t)`
    % at `air(t)` °C, t in seconds since the test started."""

    def __init__(self, *, count=1, inlets=(), loaded=None, filaments=None, library=None, humidity=None, air=None):
        self.count = count
        self.inlet = {"slot%d" % n: n in inlets for n in range(4 * count)}
        self.toolhead = self.hub = loaded is not None
        self.fail = {}
        self.ran = []
        self.task = None
        self.print_state = "standby"
        self.gcode = QidiGCode()
        for name in ("UNLOAD_FILAMENT_CONTROL", "EJECT_FILAMENT_CONTROL", "BOX_START_DRYING", "BOX_STOP_DRYING"):
            self.gcode.register_command(name, lambda gcmd, name=name: self._qidi(name, gcmd))
        self.heaters = Heaters(count)
        variables = {"last_load_slot": "slot%d" % loaded if loaded is not None else "slot16"}
        for slot, filament_id in (filaments or {}).items():
            variables["filament_slot%d" % slot] = filament_id
        self.save_variables = SaveVariables(variables)
        self.manager = types.SimpleNamespace(current_task=None)
        self.humidity = humidity or (lambda t: 40.)
        self.air = air or (lambda t: 25.)
        objects = {"gcode": self.gcode, "heaters": self.heaters, "save_variables": self.save_variables,
                   "box_extras": types.SimpleNamespace(get_status=lambda eventtime: {}),
                   "multi_color_controller": types.SimpleNamespace(task_queue_manager=self.manager),
                   "print_stats": types.SimpleNamespace(get_status=lambda eventtime: {"state": self.print_state}),
                   "vo_filament_library": Library(None if library == UNREADABLE else library if library is not None
                                                  else {"QFA01": ("QIDI PLA Basic", PLA), "QFA02": ("QIDI PETG", PETG),
                                                        "QFA03": ("Quick PETG", QUICK),
                                                        "QFA04": ("Mystery", NO_DRYING)})}
        for number in range(1, count + 1):
            objects["aht20_f heater_box%d" % number] = types.SimpleNamespace(
                get_status=lambda eventtime: {"humidity": self.humidity(eventtime - self.t0),
                                              "temperature": self.air(eventtime - self.t0)})
        self.printer = Printer(objects)
        self.reactor = self.printer.reactor
        self.t0 = self.reactor.now
        self.heat = load_extra("box_heat").load_config(Config(self.printer))
        objects["vo_box_heat"] = self.heat
        objects["vo_box_loaded_slot"] = Tracker(self)
        self.dry = load_extra("box_dry").load_config(Config(self.printer))
        objects["vo_box_dry"] = self.dry
        self.printer.send_event("klippy:ready")

    def _qidi(self, name, gcmd):
        self.ran.append("%s SLOT=%s" % (name, gcmd.get("SLOT")) if "SLOT" in gcmd.params else name)
        slot = "slot%s" % gcmd.get("SLOT")
        failure = self.fail.get((name, slot))
        if failure == "raise":
            raise CommandError("Communication timeout during homing")
        if failure == "pause":
            self.manager.current_task = types.SimpleNamespace(current_step="BOX_EJECT", is_paused=True)
            return
        if failure == "stays":
            return
        if name == "UNLOAD_FILAMENT_CONTROL":
            self.toolhead = self.hub = False
        elif name == "EJECT_FILAMENT_CONTROL":
            self.inlet[slot] = False

    def status(self):
        return self.dry.get_status(self.reactor.now)

    def state(self):
        return self.status()["state"]

    def slot_states(self):
        return {entry["label"]: entry["state"] for entry in self.status()["slots"]}

    def target(self, box=1):
        return self.heaters.heaters["heater_box%d" % box].target

    def run(self, script):
        self.gcode.run_script(script)

    def advance(self, seconds):
        """Moves the clock on, running the modules' timers whenever they're due, a second at a time."""
        until = self.reactor.now + seconds
        while self.reactor.now < until:
            self.reactor.now = min(until, self.reactor.now + 1.)
            for timer in self.reactor.timers:
                if timer.waketime <= self.reactor.now:
                    timer.waketime = timer.callback(self.reactor.now)

    def to_secure(self):
        self.run("VO_BOX_DRY BOX=1")
        self.run("VO_BOX_DRY_CONFIRM")
        self.advance(10)
        assert self.state() == "secure", self.status()

    def to_drying(self):
        self.to_secure()
        self.run("VO_BOX_DRY_SECURED")
        assert self.state() == "drying", self.status()


class BoxDryTests(unittest.TestCase):
    def test_a_request_only_asks_the_touchscreen_and_a_print_refuses_it(self):
        """The request comes from Valve Oil UI or the VO screen and must move nothing until the touchscreen
        confirms; a dry would eject slots a running or paused print feeds from."""
        box = Box(inlets=(0, 2), filaments={0: "QFA01", 2: "QFA02"})
        for state in ("printing", "paused"):
            with self.subTest(state):
                box.print_state = state
                with self.assertRaises(CommandError):
                    box.run("VO_BOX_DRY BOX=1")
                self.assertEqual(box.state(), "idle")
        box.print_state = "standby"
        box.run("VO_BOX_DRY BOX=1")
        status = box.status()
        self.assertEqual((status["state"], status["box"], status["boxes"]), ("confirm", 1, 1))
        self.assertEqual([(entry["label"], entry["filament"], entry["state"]) for entry in status["slots"]],
                         [("1A", "QIDI PLA Basic", "waiting"), ("1C", "QIDI PETG", "waiting")])
        box.advance(60)
        self.assertEqual((box.ran, box.target()), ([], 0.))
        # A print started while the touchscreen asks: the confirm is refused and nothing moves or heats.
        box.print_state = "printing"
        with self.assertRaises(CommandError):
            box.run("VO_BOX_DRY_CONFIRM")
        self.assertEqual(box.state(), "error")
        self.assertIn("A print is printing", box.status()["error"])
        box.advance(60)
        self.assertEqual((box.ran, box.target()), ([], 0.))
        box.run("VO_BOX_DRY_DONE")
        self.assertEqual(box.state(), "idle")

    def test_the_loaded_slot_unloads_then_each_slot_ejects_in_turn(self):
        """A slot loaded at the toolhead can't eject until it's unloaded, and every slot with filament must be out
        before the spools turn in the heat."""
        box = Box(inlets=(0, 2, 3), loaded=2, filaments={0: "QFA01", 2: "QFA02", 3: "QFA01"})
        box.run("VO_BOX_DRY BOX=1")
        box.run("VO_BOX_DRY_CONFIRM")
        self.assertEqual(box.state(), "unloading")
        box.advance(1)
        self.assertEqual(box.ran, ["UNLOAD_FILAMENT_CONTROL SLOT=2"])
        self.assertEqual(box.state(), "ejecting")
        box.advance(1)
        self.assertEqual(box.slot_states(), {"1A": "ejected", "1C": "waiting", "1D": "waiting"})
        box.advance(10)
        self.assertEqual(box.ran, ["UNLOAD_FILAMENT_CONTROL SLOT=2", "EJECT_FILAMENT_CONTROL SLOT=0",
                                   "EJECT_FILAMENT_CONTROL SLOT=2", "EJECT_FILAMENT_CONTROL SLOT=3"])
        self.assertEqual(box.state(), "secure")
        self.assertEqual(set(box.slot_states().values()), {"ejected"})
        # Nothing heats until the operator says the filament ends are secured.
        box.advance(HOUR)
        self.assertEqual(box.target(), 0.)
        box.run("VO_BOX_DRY_SECURED")
        self.assertEqual((box.state(), box.target()), ("drying", 45.))
        self.assertIsNotNone(box.heat.get_status(box.reactor.now)["end_times"][0])

    def test_a_failed_eject_stops_in_error_naming_the_slot_and_heats_nothing(self):
        """A slot that still holds filament can't dry with its spool turning, so the flow stops at the first
        failure and says which slot and why."""
        for failure, reason in (("raise", "Communication timeout during homing"),
                                ("pause", "QIDI's Box stopped on its BOX_EJECT step"),
                                ("stays", "its inlet sensor still sees filament")):
            with self.subTest(failure):
                box = Box(inlets=(0, 1, 2), filaments={0: "QFA01", 1: "QFA01", 2: "QFA01"})
                box.fail[("EJECT_FILAMENT_CONTROL", "slot1")] = failure
                box.run("VO_BOX_DRY BOX=1")
                box.run("VO_BOX_DRY_CONFIRM")
                box.advance(30)
                self.assertEqual(box.state(), "error")
                self.assertEqual(box.slot_states(), {"1A": "ejected", "1B": "failed", "1C": "waiting"})
                error = box.status()["error"]
                self.assertIn("1B didn't eject", error)
                self.assertIn(reason, error)
                self.assertIn("Feed 1A back in.", error)
                self.assertNotIn("EJECT_FILAMENT_CONTROL SLOT=2", box.ran)
                with self.assertRaises(CommandError):
                    box.run("VO_BOX_DRY_SECURED")
                self.assertEqual(box.target(), 0.)

    def test_the_temperature_is_the_lowest_and_the_cap_the_longest_of_the_slots_filaments(self):
        """A Box holds one temperature for every spool in it, so the coolest filament sets it, and the filament
        that needs longest sets the cap."""
        box = Box(inlets=(0, 1, 3), filaments={0: "QFA02", 1: "QFA03", 3: "QFA04"})
        box.run("VO_BOX_DRY BOX=1")
        self.assertEqual((box.status()["temperature"], box.status()["max_hours"]), (50., 8.))
        self.assertEqual([entry["filament"] for entry in box.status()["slots"]], ["QIDI PETG", "Quick PETG", "Mystery"])

    def test_no_drying_temperature_refuses_at_the_confirm(self):
        """Without a drying temperature the Box would heat to a guess; nothing moves before the refusal."""
        for library, expected in (({"QFA04": ("Mystery", NO_DRYING)}, "None of the filaments in Box 1 has a drying"),
                                  ({}, "None of the filaments in Box 1 has a drying"),
                                  (UNREADABLE, "filament library can't be read")):
            with self.subTest(expected):
                box = Box(inlets=(0,), filaments={0: "QFA04"}, library=library)
                box.run("VO_BOX_DRY BOX=1")
                self.assertEqual((box.state(), box.status()["temperature"]), ("confirm", None))
                with self.assertRaises(CommandError):
                    box.run("VO_BOX_DRY_CONFIRM")
                self.assertEqual(box.state(), "error")
                self.assertIn(expected, box.status()["error"])
                box.advance(30)
                self.assertEqual((box.ran, box.target()), ([], 0.))

    def test_a_dry_runs_on_while_the_box_air_holds_more_water_than_the_room_did(self):
        """A Plus 5 dry of three PLA spools, one of them three years old, on 2026-12-20: the room's air was 23 % at
        24 °C, then the Box air reached 45 °C in 16 minutes and its humidity rose to 32 % and fell to 15 %, where it
        held. Stopping there ended the dry at 2 hours, though 15 % at 45 °C holds 1.6 times the water the room's air
        did: the spools were still giving it off."""
        start = None

        def since(t):
            return t - start if start is not None else 0.

        def air(t):
            return 24. + 21. * min(max(since(t), 0.) / (16 * MINUTE), 1.)

        def humidity(t):
            d = since(t)
            if d <= 5 * MINUTE:
                return 23. + 9. * max(d, 0.) / (5 * MINUTE)
            return max(15., 32. - 17. * (d - 5 * MINUTE) / (95 * MINUTE))

        box = Box(inlets=(0, 1, 3), filaments={0: "QFA01", 1: "QFA01", 3: "QFA01"}, humidity=humidity, air=air)
        box.to_secure()
        start = box.reactor.now - box.t0
        box.run("VO_BOX_DRY_SECURED")
        box.advance(2 * HOUR + 30 * MINUTE)
        self.assertEqual((box.state(), box.target()), ("drying", 45.))
        box.advance(9 * HOUR + 29 * MINUTE)
        self.assertEqual(box.state(), "drying")
        box.advance(2 * MINUTE)
        status = box.status()
        self.assertEqual((status["state"], status["ended"], box.target()), ("done", "time", 0.))
        self.assertEqual((status["humidity_start"], status["humidity"]), (23., 15.))

    def test_a_dry_stops_once_the_box_air_is_back_to_the_rooms_water(self):
        """Once the Box air at drying heat holds no more water than the room's air did for 30 minutes, the spools give
        off almost nothing more, and heating on only wears the filament and the Box."""
        start = None

        def since(t):
            return t - start if start is not None else 0.

        def humidity(t):
            d = since(t)
            return 40. if d <= 0 else max(12., 30. - 18. * d / (3 * HOUR))

        box = Box(inlets=(0,), filaments={0: "QFA01"}, humidity=humidity,
                  air=lambda t: 25. if since(t) <= 0 else 45.)
        box.to_secure()
        start = box.reactor.now - box.t0
        box.run("VO_BOX_DRY_SECURED")
        # 40 % at 25 °C is the water of 14 % at 45 °C, reached 2 h 40 m in.
        box.advance(3 * HOUR + 8 * MINUTE)
        self.assertEqual((box.state(), box.target()), ("drying", 45.))
        box.advance(5 * MINUTE)
        status = box.status()
        self.assertEqual((status["state"], status["ended"], box.target()), ("done", "humidity", 0.))
        self.assertIsNone(box.heat.get_status(box.reactor.now)["end_times"][0])
        self.assertTrue(any("Humidity went from 40 % to" in line for line in box.gcode.responses))

    def test_a_dry_lasts_at_least_2_hours(self):
        """Box air no wetter than the room's from the start, as with a Box that doesn't warm, still dries 2 hours, so
        the heat reaches the spools' cores."""
        box = Box(inlets=(0,), filaments={0: "QFA01"}, humidity=lambda t: 30.)
        box.to_drying()
        box.advance(2 * HOUR - 2 * MINUTE)
        self.assertEqual((box.state(), box.target()), ("drying", 45.))
        box.advance(3 * MINUTE)
        status = box.status()
        self.assertEqual((status["state"], status["ended"]), ("done", "humidity"))
        self.assertGreaterEqual(status["elapsed"], 2 * HOUR)

    def test_without_the_rooms_humidity_a_dry_runs_to_its_time_cap(self):
        """With no reading when drying starts there's no room level to dry back to, and without readings for 30
        minutes the Box air can't be shown back to it."""
        late = Box(inlets=(0,), filaments={0: "QFA03"}, humidity=lambda t: None if t < HOUR else 30.)
        late.to_drying()
        late.advance(4 * HOUR - 10)
        self.assertEqual(late.state(), "drying")
        late.advance(20)
        self.assertEqual((late.state(), late.status()["ended"]), ("done", "time"))

        gaps = Box(inlets=(0,), filaments={0: "QFA03"}, humidity=lambda t: 30. if t < 60 or t > 3 * HOUR else None)
        gaps.to_drying()
        gaps.advance(3 * HOUR + 20 * MINUTE)
        self.assertEqual(gaps.state(), "drying")

        unread = Box(inlets=(0,), filaments={0: "QFA03"}, humidity=lambda t: None)
        unread.to_drying()
        unread.advance(4 * HOUR - 10)
        self.assertEqual(unread.state(), "drying")
        unread.advance(20)
        status = unread.status()
        self.assertEqual((status["state"], status["ended"], status["humidity"]), ("done", "time", None))

    def test_drying_never_runs_past_the_longest_drying_time(self):
        """Box air that never gets back to the room's water, as when the Box can't let it out, must not heat the Box
        for ever."""
        box = Box(inlets=(0,), filaments={0: "QFA03"}, humidity=lambda t: 30.,
                  air=lambda t: 25. if t < 60 else 45.)
        box.to_drying()
        box.advance(4 * HOUR - 10)
        self.assertEqual(box.state(), "drying")
        box.advance(20)
        status = box.status()
        self.assertEqual((status["state"], status["ended"], box.target()), ("done", "time", 0.))

    def test_the_box_heater_turned_off_elsewhere_ends_the_drying(self):
        box = Box(inlets=(0,), filaments={0: "QFA01"})
        box.to_drying()
        box.advance(HOUR)
        box.run("BOX_STOP_DRYING BOX=1")
        box.advance(5)
        self.assertEqual((box.state(), box.status()["ended"]), ("done", "heater"))

    def test_cancel_stops_at_any_step_and_turns_the_heat_off(self):
        """The operator can walk away from a dry at any point, and a cancelled dry must leave no heat on."""
        box = Box(inlets=(0, 1), filaments={0: "QFA01", 1: "QFA01"})
        box.run("VO_BOX_DRY BOX=1")
        box.run("VO_BOX_DRY_CANCEL")
        self.assertEqual(box.state(), "idle")
        self.assertEqual(box.ran, [])

        # Between two ejects: the second slot never moves.
        box.run("VO_BOX_DRY BOX=1")
        box.run("VO_BOX_DRY_CONFIRM")
        box.advance(1)
        self.assertEqual(box.slot_states(), {"1A": "ejected", "1B": "waiting"})
        box.run("VO_BOX_DRY_CANCEL")
        box.advance(30)
        self.assertEqual(box.ran, ["EJECT_FILAMENT_CONTROL SLOT=0"])
        self.assertEqual(box.state(), "idle")
        self.assertIn("Feed 1A back in.", box.gcode.responses[-1])

        # While drying.
        box = Box(inlets=(0,), filaments={0: "QFA01"})
        box.to_drying()
        box.advance(HOUR)
        box.run("VO_BOX_DRY_CANCEL")
        self.assertEqual((box.state(), box.target()), ("idle", 0.))
        self.assertIsNone(box.heat.get_status(box.reactor.now)["end_times"][0])
        box.advance(3 * HOUR)
        self.assertEqual(box.target(), 0.)

    def test_each_slot_is_marked_fed_as_its_filament_goes_back_in(self):
        """QIDI grabs filament pushed into a slot by itself, so its inlet sensor is how the dry knows the operator
        has fed it back; the flow ends once all are back."""
        box = Box(inlets=(0, 2), filaments={0: "QFA03", 2: "QFA03"})
        box.to_drying()
        box.advance(4 * HOUR + 5)
        self.assertEqual(box.state(), "done")
        self.assertEqual(box.slot_states(), {"1A": "ejected", "1C": "ejected"})
        box.inlet["slot2"] = True
        box.advance(2)
        self.assertEqual(box.slot_states(), {"1A": "ejected", "1C": "fed"})
        box.inlet["slot0"] = True
        box.advance(2)
        self.assertEqual(box.state(), "idle")
        # Dismissed before every slot is back, it ends too.
        box = Box(inlets=(0, 2), filaments={0: "QFA03", 2: "QFA03"})
        box.to_drying()
        box.advance(4 * HOUR + 5)
        box.run("VO_BOX_DRY_DONE")
        self.assertEqual(box.state(), "idle")

    def test_a_second_request_and_a_bad_box_are_refused_while_one_runs(self):
        box = Box(count=2, inlets=(0, 4), filaments={0: "QFA01", 4: "QFA01"})
        self.assertEqual(box.status()["boxes"], 2)
        with self.assertRaises(CommandError):
            box.run("VO_BOX_DRY BOX=3")
        box.run("VO_BOX_DRY BOX=2")
        self.assertEqual([entry["label"] for entry in box.status()["slots"]], ["2A"])
        with self.assertRaises(CommandError):
            box.run("VO_BOX_DRY BOX=1")
        with self.assertRaises(CommandError):
            box.run("VO_BOX_DRY_DONE")
        self.assertEqual((box.state(), box.status()["box"]), ("confirm", 2))

    def test_without_a_usb_box_nothing_can_dry(self):
        box = Box(inlets=(0,), filaments={0: "QFA01"})
        box.printer.objects.pop("multi_color_controller")
        self.assertEqual(box.status()["boxes"], 0)
        with self.assertRaises(CommandError):
            box.run("VO_BOX_DRY BOX=1")
        self.assertEqual(box.state(), "idle")


if __name__ == "__main__":
    unittest.main()
