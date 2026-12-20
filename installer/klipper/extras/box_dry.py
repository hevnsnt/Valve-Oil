# Drying the filament of one QIDI Box for Valve Oil.
#
# A Box dries its spools best with no filament fed out of them, so the dry
# takes every filament out of the Box first. Valve Oil UI or the VO screen
# asks for it, and the touchscreen then walks the operator through it, as
# this module's status says:
#
#   confirm    asked for; nothing has moved. The touchscreen confirms or
#              cancels.
#   unloading  the Box's slot loaded at the toolhead unloads, through
#              UNLOAD_FILAMENT_CONTROL, cold between prints as the Box card's
#              Unload is.
#   ejecting   each slot with filament at its inlet ejects, one after
#              another, through EJECT_FILAMENT_CONTROL.
#   secure     every slot is out. The operator secures each filament end so
#              its spool can't unwind, and confirms.
#   drying     the Box heats through vo_box_heat's timed heat, so every
#              screen shows it drying and its empty slots turn their spools,
#              at the lowest filament_dev_ams_drying_temperature of the
#              slots' filaments, for at most their longest
#              filament_dev_ams_drying_time. It stops once it has dried
#              MIN_DRY and, for the last WINDOW, the Box air has held no more
#              water than the room's air did when drying started, or at that
#              time cap. Relative humidity alone falls as the air warms, so
#              it can't say whether the spools still give off water.
#   done       the heat is off. Each slot is marked fed once its inlet sees
#              filament again; the dry ends when every slot is fed or the
#              operator dismisses it.
#   error      a step failed, or the confirm was refused, with the reason.
#              Nothing heats.
#   idle       no dry.
#
# Commands, each refused with the reason in any other state:
#   VO_BOX_DRY BOX=<n>    idle, done, or error, between prints, with filament
#                         in a slot of Box n: goes to confirm.
#   VO_BOX_DRY_CONFIRM    confirm: checks again, then unloads and ejects, or
#                         goes to error with the reason. Refused while a print
#                         is printing or paused, while a QIDI Box step runs or
#                         waits, when a slot's inlet sensor can't be read, and
#                         when no slot's filament has a drying temperature.
#   VO_BOX_DRY_SECURED    secure: starts drying.
#   VO_BOX_DRY_CANCEL     any state but idle: ends the dry, with the heat off.
#                         Sent during an unload or eject, it runs once that
#                         slot's step has finished, and no further slot moves.
#   VO_BOX_DRY_DONE       done or error: ends the dry.
#
# Status (vo_box_dry):
#   boxes           how many Boxes can dry this way, 0 where none can
#   state           as above
#   box             the Box, from 1, or None while idle
#   slots           [{"slot": number from 0 as SLOT= takes it, "label": "1A",
#                   "filament": library name or None, "state": waiting,
#                   unloading, ejecting, ejected, failed, or fed}], in slot
#                   order, the Box's slots with filament when confirmed
#   temperature     the drying temperature in °C, or None. None in confirm
#                   means the confirm will be refused.
#   max_hours       the time cap in hours, or None
#   started         when drying started, seconds since the epoch, or None
#   elapsed         seconds dried so far, or in done how long it dried
#   humidity        the Box humidity in % now, or in done at the end, or None
#   humidity_start  the Box humidity in % when drying started, or None
#   ended           why drying ended in done: "humidity" (the Box air was
#                   back to the room's water), "time" (the cap), or "heater"
#                   (the Box heater
#                   was turned off elsewhere), else None
#   error           the reason in error, else None
#
# Steps run from a timer through _VO_BOX_DRY_STEP, one slot at a time under
# the G-code lock, as the Box card's own unloads and ejects do, so a cancel
# or another command can run between slots. Each step checks again that no
# print is printing or paused and that no QIDI Box step runs or waits.
#
# Nothing is saved. A Klipper restart drops the dry, and Klipper starts every
# heater at 0, so the Box doesn't heat after a restart or a power cut. Slots
# ejected stay out until the operator feeds them back.

import collections
import logging
import math
import time

SLOTS_PER_BOX = 4
SLOT_LETTERS = "ABCD"
PRINT_STATES = ("printing", "paused")
# How often the timer runs while drying or waiting for slots to be fed back.
CHECK_TIME = 1.
# How often the Box air's water is sampled for the stop rule.
SAMPLE_TIME = 60.
# The stop rule: dry at least MIN_DRY, then stop once the Box air has held no
# more water than the room's air did over the last WINDOW.
MIN_DRY = 2 * 3600.
WINDOW = 30 * 60.
# Between one slot's step and the next, so a command sent meanwhile runs.
STEP_GAP = 0.5
TEMPERATURE_FIELD = "filament_dev_ams_drying_temperature"
TIME_FIELD = "filament_dev_ams_drying_time"
ACTIVE_STATES = ("confirm", "unloading", "ejecting", "secure", "drying")


def water(humidity, temperature):
    """Grams of water in a cubic metre of air at a relative humidity in %
    and a temperature in °C, by the Magnus formula."""
    saturation = 6.112 * math.exp(17.67 * temperature / (temperature + 243.5))
    return humidity * saturation * 2.1674 / (273.15 + temperature)


def slot_label(slot):
    """Name a slot the way the QIDI Box card does, so slot 5 is 2B."""
    return "%d%s" % (slot // SLOTS_PER_BOX + 1,
                     SLOT_LETTERS[slot % SLOTS_PER_BOX])


def _text(value):
    if value is None:
        return ""
    return str(value).strip().strip("'\"").strip()


def _profile_number(value):
    """A filament profile's number, held as a list of text per nozzle (the
    first counts), or None when it isn't a positive number."""
    if isinstance(value, (list, tuple)):
        value = value[0] if value else None
    try:
        number = float(_text(value))
    except ValueError:
        return None
    return number if number > 0. else None


def _join(items):
    if len(items) < 3:
        return " and ".join(items)
    return ", ".join(items[:-1]) + ", and " + items[-1]


def _hours(seconds):
    minutes = int(round(seconds / 60.))
    return "%d h %02d min" % (minutes // 60, minutes % 60)


class BoxDry:
    def __init__(self, config):
        self.printer = config.get_printer()
        self.reactor = self.printer.get_reactor()
        self.gcode = self.printer.lookup_object("gcode")
        self._reset()
        self.stepping = False
        # vo-actor: a confirmed Box dry's next unload or eject; the step
        # refuses while a print is printing or paused or a QIDI Box step runs
        # or waits, and moves only that Box's slots.
        self.step_timer = self.reactor.register_timer(self._step_due)
        # vo-actor: a drying Box's humidity check; turns only that Box's
        # heater off, print or not.
        self.timer = self.reactor.register_timer(self._check)
        for name, handler, desc in (
                ("VO_BOX_DRY", self.cmd_VO_BOX_DRY,
                 "Asks to dry the filament of QIDI Box BOX=<n>, which the "
                 "touchscreen then confirms"),
                ("VO_BOX_DRY_CONFIRM", self.cmd_VO_BOX_DRY_CONFIRM,
                 "Confirms a QIDI Box dry: unloads and ejects its slots"),
                ("VO_BOX_DRY_SECURED", self.cmd_VO_BOX_DRY_SECURED,
                 "Starts heating a QIDI Box once its filament ends are "
                 "secured"),
                ("VO_BOX_DRY_CANCEL", self.cmd_VO_BOX_DRY_CANCEL,
                 "Cancels a QIDI Box dry and turns its heat off"),
                ("VO_BOX_DRY_DONE", self.cmd_VO_BOX_DRY_DONE,
                 "Dismisses a finished or failed QIDI Box dry"),
                ("_VO_BOX_DRY_STEP", self.cmd_STEP,
                 "Runs a QIDI Box dry's next unload or eject")):
            self.gcode.register_command(name, handler, desc=desc)
        self.printer.register_event_handler("klippy:shutdown", self._reset)

    def _reset(self):
        self.state = "idle"
        self.box = None
        self.slots = []
        self.unload_slot = None
        self.temperature = self.max_hours = None
        self.started = self.start_time = self.elapsed = None
        self.humidity = self.humidity_start = self.room_water = None
        self.ended = self.error = None
        self.samples = collections.deque()
        self.last_sample = None

    # the printer
    def _heat(self):
        return self.printer.lookup_object("vo_box_heat", None)

    def _tracker(self):
        return self.printer.lookup_object("vo_box_loaded_slot", None)

    def _manager(self):
        controller = self.printer.lookup_object("multi_color_controller",
                                                None)
        return getattr(controller, "task_queue_manager", None)

    def boxes(self):
        """How many Boxes can dry: those with a heater vo_box_heat runs and
        slots vo_box_loaded_slot follows, under QIDI's flow controller."""
        heat, tracker = self._heat(), self._tracker()
        if heat is None or tracker is None or self._manager() is None:
            return 0
        count = 0
        for box in range(1, len(getattr(heat, "heaters", ())) + 1):
            if "slot%d" % ((box - 1) * SLOTS_PER_BOX,) not in tracker.slots:
                break
            count = box
        return count

    def _variables(self):
        return getattr(self.printer.lookup_object("save_variables", None),
                       "allVariables", None) or {}

    def _print_state(self):
        stats = self.printer.lookup_object("print_stats", None)
        if stats is None:
            return None
        state = stats.get_status(self.reactor.monotonic()).get("state")
        if state in PRINT_STATES:
            return state
        sd = self.printer.lookup_object("virtual_sdcard", None)
        return "printing" if sd is not None and sd.is_active() else None

    def _qidi_step(self):
        """The step a QIDI Box flow runs or waits on, or None."""
        task = getattr(self._manager(), "current_task", None)
        if task is None:
            return None
        return _text(getattr(task, "current_step", "")) or "a"

    def _air(self, box):
        """(humidity in %, grams of water per cubic metre or None) of the
        Box's air, or (None, None)."""
        sensor = self.printer.lookup_object("aht20_f heater_box%d" % (box,),
                                            None)
        if sensor is None:
            return None, None
        status = sensor.get_status(self.reactor.monotonic())
        try:
            humidity = float(status.get("humidity"))
        except (TypeError, ValueError):
            return None, None
        if not 0. <= humidity <= 100.:
            return None, None
        try:
            temperature = float(status.get("temperature"))
        except (TypeError, ValueError):
            return humidity, None
        if not -40. <= temperature <= 120.:
            return humidity, None
        return humidity, water(humidity, temperature)

    def _filament(self, slot):
        """(name, drying temperature, drying hours) of a slot's saved
        filament in Valve Oil's filament library; None for what isn't
        known."""
        library = self.printer.lookup_object("vo_filament_library", None)
        found = library.by_id(_text(self._variables().get(
            "filament_slot%d" % (slot,)))) if library is not None else None
        if not found:
            return None, None, None
        entry = found["entry"]
        return (found["name"], _profile_number(entry.get(TEMPERATURE_FIELD)),
                _profile_number(entry.get(TIME_FIELD)))

    # the plan
    def _plan(self, box):
        """The Box's slots with filament as status entries, its slot loaded
        at the toolhead or None, the temperature and the time cap; raises
        CommandError for what stops a dry."""
        tracker = self._tracker()
        first = (box - 1) * SLOTS_PER_BOX
        inlets = tracker.inlets()
        numbers = range(first, first + SLOTS_PER_BOX)
        unknown = [n for n in numbers if inlets.get("slot%d" % (n,)) is None]
        if unknown:
            raise self.printer.command_error(
                "The inlet sensor of %s can't be read, so Box %d can't dry."
                % (_join([slot_label(n) for n in unknown]), box))
        slots, temps, hours = [], [], []
        for number in numbers:
            if not inlets.get("slot%d" % (number,)):
                continue
            name, temp, time_cap = self._filament(number)
            slots.append({"slot": number, "label": slot_label(number),
                          "filament": name, "state": "waiting"})
            if temp is not None and time_cap is not None:
                temps.append(temp)
                hours.append(time_cap)
        if not slots:
            raise self.printer.command_error(
                "No slot of Box %d has filament to dry." % (box,))
        loaded = None
        last = _text(self._variables().get("last_load_slot"))
        if last.startswith("slot") and last[4:].isdigit() \
                and int(last[4:]) in numbers \
                and (tracker.toolhead_filament() or tracker.hub_occupied()):
            loaded = int(last[4:])
        return (slots, loaded, min(temps) if temps else None,
                max(hours) if hours else None)

    def _refusal(self):
        """Why a dry can't start or go on now, or None."""
        state = self._print_state()
        if state is not None:
            return "A print is %s, so Box %d can't dry." % (state, self.box)
        step = self._qidi_step()
        if step is not None:
            return ("The QIDI Box is running or waiting on its %s step. Retry "
                    "or stop it first." % (step,))
        return None

    # commands
    def cmd_VO_BOX_DRY(self, gcmd):
        if self.state in ACTIVE_STATES:
            raise gcmd.error("Box %d's dry is under way. Cancel it first "
                             "with VO_BOX_DRY_CANCEL." % (self.box,))
        boxes = self.boxes()
        if not boxes:
            raise gcmd.error("Drying filament needs a USB QIDI Box.")
        box = gcmd.get_int("BOX", minval=1, maxval=boxes)
        state = self._print_state()
        if state is not None:
            raise gcmd.error("A print is %s, so Box %d can't dry." % (state,
                                                                      box))
        slots, loaded, temperature, max_hours = self._plan(box)
        self._reset()
        self.state, self.box, self.slots = "confirm", box, slots
        self.unload_slot = loaded
        self.temperature, self.max_hours = temperature, max_hours
        logging.info("vo_box_dry: Box %d asked for, slots %s", box,
                     ", ".join(entry["label"] for entry in slots))
        gcmd.respond_info("Confirm Box %d's dry on the touchscreen." % (box,))

    def cmd_VO_BOX_DRY_CONFIRM(self, gcmd):
        if self.state != "confirm":
            raise gcmd.error("No Box dry is waiting to be confirmed.")
        problem = self._refusal()
        if problem is None:
            try:
                plan = self._plan(self.box)
            except self.printer.command_error as error:
                problem = str(error)
        if problem is None:
            slots, loaded, temperature, max_hours = plan
            if temperature is None:
                problem = ("None of the filaments in Box %d has a drying "
                           "temperature in the filament library, so it "
                           "can't dry." % (self.box,))
                library = self.printer.lookup_object("vo_filament_library",
                                                     None)
                if library is None or library.entries() is None:
                    problem = ("Valve Oil's filament library can't be read, "
                               "so Box %d's drying temperature isn't known."
                               % (self.box,))
        if problem is not None:
            self.state, self.error = "error", problem
            logging.info("vo_box_dry: confirm refused: %s", problem)
            raise gcmd.error(problem)
        self.slots, self.unload_slot = slots, loaded
        self.temperature, self.max_hours = temperature, max_hours
        self.state = "ejecting" if loaded is None else "unloading"
        logging.info("vo_box_dry: Box %d confirmed, %g C for at most %g h",
                     self.box, temperature, max_hours)
        self.reactor.update_timer(self.step_timer, self.reactor.NOW)

    def cmd_VO_BOX_DRY_SECURED(self, gcmd):
        if self.state != "secure":
            raise gcmd.error("No Box is waiting for its filament ends to be "
                             "secured.")
        self._start_drying()
        gcmd.respond_info(
            "Box %d dries at %g °C for up to %g hours. It stops sooner once "
            "the filament stops giving off water, after at least 2 hours."
            % (self.box, self.temperature, self.max_hours))

    def cmd_VO_BOX_DRY_CANCEL(self, gcmd):
        if self.state == "idle":
            gcmd.respond_info("No Box dry to cancel.")
            return
        box, drying = self.box, self.state == "drying"
        out = [entry["label"] for entry in self.slots
               if entry["state"] == "ejected"]
        if drying:
            self._heat_off()
        self._reset()
        self.reactor.update_timer(self.timer, self.reactor.NEVER)
        logging.info("vo_box_dry: Box %d cancelled", box)
        message = "Box %d's dry is cancelled." % (box,)
        if drying:
            message += " Its heat is off."
        if out:
            message += " Feed %s back in." % (_join(out),)
        gcmd.respond_info(message)

    def cmd_VO_BOX_DRY_DONE(self, gcmd):
        if self.state in ACTIVE_STATES:
            raise gcmd.error("Box %d's dry is under way. VO_BOX_DRY_CANCEL "
                             "stops it." % (self.box,))
        self._reset()
        self.reactor.update_timer(self.timer, self.reactor.NEVER)

    # unload and eject
    def _step_due(self, eventtime):
        if self.state not in ("unloading", "ejecting") or self.stepping \
                or self.printer.is_shutdown():
            return self.reactor.NEVER
        self.stepping = True
        try:
            self.gcode.run_script("_VO_BOX_DRY_STEP")
        except Exception as error:
            logging.exception("vo_box_dry: step failed")
            if self.state in ("unloading", "ejecting"):
                self._fail(None, str(error))
        finally:
            self.stepping = False
        if self.state in ("unloading", "ejecting"):
            return self.reactor.monotonic() + STEP_GAP
        return self.reactor.NEVER

    def cmd_STEP(self, gcmd):
        if self.state not in ("unloading", "ejecting"):
            return
        problem = self._refusal()
        if problem is not None:
            self._fail(None, problem)
        elif self.state == "unloading":
            self._unload()
        else:
            self._eject_next()

    def _run(self, script):
        """Runs a QIDI Box command; the error it ended with, or None."""
        try:
            self.gcode.run_script_from_command(script)
        except self.printer.command_error as error:
            logging.info("vo_box_dry: %s failed: %s", script, error)
            return str(error)
        except Exception as error:
            logging.exception("vo_box_dry: %s failed", script)
            return str(error) or type(error).__name__
        step = self._qidi_step()
        if step is not None:
            return "QIDI's Box stopped on its %s step" % (step,)
        return None

    def _entry(self, slot):
        return [entry for entry in self.slots if entry["slot"] == slot][0]

    def _unload(self):
        slot = self.unload_slot
        entry = self._entry(slot)
        entry["state"] = "unloading"
        failure = self._run("UNLOAD_FILAMENT_CONTROL SLOT=%d" % (slot,))
        tracker = self._tracker()
        if failure is None and (tracker.toolhead_filament()
                                or tracker.hub_occupied()):
            failure = "filament is still at the toolhead or the Box hub"
        if failure is not None:
            entry["state"] = "failed"
            self._fail(slot, failure, "unload")
            return
        entry["state"] = "waiting"
        self.state = "ejecting"

    def _eject_next(self):
        waiting = [entry for entry in self.slots
                   if entry["state"] == "waiting"]
        if not waiting:
            self._secure()
            return
        entry = waiting[0]
        entry["state"] = "ejecting"
        failure = self._run("EJECT_FILAMENT_CONTROL SLOT=%d"
                            % (entry["slot"],))
        if failure is None and self._tracker().inlets().get(
                "slot%d" % (entry["slot"],)):
            failure = "its inlet sensor still sees filament"
        if failure is not None:
            entry["state"] = "failed"
            self._fail(entry["slot"], failure, "eject")
            return
        entry["state"] = "ejected"
        if len(waiting) == 1:
            self._secure()

    def _fail(self, slot, reason, action=None):
        reason = reason.rstrip(".")
        if slot is None:
            self.error = "%s. Box %d's dry stopped and it doesn't heat." % (
                reason, self.box)
        else:
            self.error = ("%s didn't %s (%s), so Box %d's dry stopped and it "
                          "doesn't heat." % (slot_label(slot), action, reason,
                                             self.box))
        out = [entry["label"] for entry in self.slots
               if entry["state"] == "ejected"]
        if out:
            self.error += " Feed %s back in." % (_join(out),)
        self.state = "error"
        logging.info("vo_box_dry: %s", self.error)
        self.gcode.respond_info(self.error)

    def _secure(self):
        self.state = "secure"
        logging.info("vo_box_dry: Box %d ejected", self.box)
        self.gcode.respond_info(
            "Box %d's filament is out. Secure each filament end so its spool "
            "can't unwind, then confirm on the touchscreen." % (self.box,))

    # drying
    def _start_drying(self):
        now = self.reactor.monotonic()
        self._heat().start(self.box, self.temperature, self.max_hours)
        self.state = "drying"
        self.started = float(round(time.time()))
        self.start_time, self.elapsed = now, 0.
        self.humidity, self.room_water = self._air(self.box)
        self.humidity_start = self.humidity
        self.samples = collections.deque()
        self.last_sample = now
        logging.info("vo_box_dry: Box %d drying at %g C for at most %g h, "
                     "humidity %s, room air %s g/m3", self.box,
                     self.temperature, self.max_hours, self.humidity,
                     self.room_water)
        self.reactor.update_timer(self.timer, now + CHECK_TIME)

    def _heat_off(self):
        heat = self._heat()
        if heat is not None and self.box is not None:
            heat.stop(self.box)

    def _sample(self, now, water_now):
        """Records the Box air's water every SAMPLE_TIME, keeping only the
        samples of the last WINDOW and the one just before it. A sample the
        sensor can't give is None."""
        if now - self.last_sample < SAMPLE_TIME:
            return
        self.last_sample = now
        self.samples.append((now, water_now))
        while len(self.samples) > 1 and self.samples[1][0] <= now - WINDOW:
            self.samples.popleft()

    def _back_to_room(self, now):
        """Whether every sample over the last WINDOW held no more water
        than the room's air did when drying started."""
        if self.room_water is None or not self.samples \
                or self.samples[0][0] > now - WINDOW:
            return False
        return all(value is not None and value <= self.room_water
                   for _, value in self.samples)

    def _drying(self, now):
        self.elapsed = now - self.start_time
        humidity, water_now = self._air(self.box)
        if humidity is not None:
            self.humidity = humidity
        self._sample(now, water_now)
        ends = self._heat().get_status(now).get("end_times") or []
        if len(ends) < self.box or ends[self.box - 1] is None:
            # vo_box_heat's own timer runs out at the cap too.
            if self.elapsed >= self.max_hours * 3600. - 2 * CHECK_TIME:
                self._finish("time")
            else:
                self._finish("heater")
        elif self.elapsed >= self.max_hours * 3600.:
            self._finish("time")
        elif self.elapsed >= MIN_DRY and self._back_to_room(now):
            self._finish("humidity")

    def _finish(self, reason):
        self._heat_off()
        self.state, self.ended = "done", reason
        why = {"humidity": "as its filament stopped giving off water",
               "time": "as its time ran out",
               "heater": "as its heater was turned off"}[reason]
        message = "Box %d dried for %s, %s." % (self.box,
                                                _hours(self.elapsed), why)
        if self.humidity_start is not None and self.humidity is not None:
            message += " Humidity went from %.0f %% to %.0f %%." % (
                self.humidity_start, self.humidity)
        message += " Feed %s back in." % (
            _join([entry["label"] for entry in self.slots]),)
        logging.info("vo_box_dry: %s", message)
        self.gcode.respond_info(message)

    def _feeding(self):
        inlets = self._tracker().inlets()
        for entry in self.slots:
            if entry["state"] == "ejected" \
                    and inlets.get("slot%d" % (entry["slot"],)):
                entry["state"] = "fed"
                logging.info("vo_box_dry: %s fed back", entry["label"])
        if all(entry["state"] == "fed" for entry in self.slots):
            logging.info("vo_box_dry: Box %d's slots are all fed back",
                         self.box)
            self._reset()

    def _check(self, eventtime):
        if self.printer.is_shutdown():
            return self.reactor.NEVER
        try:
            if self.state == "drying":
                self._drying(eventtime)
            if self.state == "done":
                self._feeding()
        except Exception:
            logging.exception("vo_box_dry: check failed")
        if self.state in ("drying", "done"):
            return eventtime + CHECK_TIME
        return self.reactor.NEVER

    def get_status(self, eventtime=None):
        def rounded(value):
            return None if value is None else round(value, 1)
        return {
            "boxes": self.boxes(),
            "state": self.state,
            "box": self.box,
            "slots": [dict(entry) for entry in self.slots],
            "temperature": self.temperature,
            "max_hours": self.max_hours,
            "started": self.started,
            "elapsed": None if self.elapsed is None else int(self.elapsed),
            "humidity": rounded(self.humidity),
            "humidity_start": rounded(self.humidity_start),
            "ended": self.ended,
            "error": self.error,
        }


def load_config(config):
    return BoxDry(config)
