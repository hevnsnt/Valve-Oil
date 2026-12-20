//! Drying one QIDI Box's filament: Valve Oil's Klipper module `vo_box_dry` (`installer/klipper/extras/box_dry.py`,
//! whose header holds the contract). `VO_BOX_DRY BOX=n` from either client only asks; the touchscreen then confirms,
//! follows the unloads and ejects, has the filament ends secured, shows the dry, and guides the slots back in.

use super::printer::{Klippy, Printer};
use super::state::State;
use serde_json::Value;

/// The Klipper object.
pub const OBJECT: &str = "vo_box_dry";

/// Where a dry stands (`state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// Asked for; nothing has moved.
    Confirm,
    /// The slot loaded at the toolhead unloads.
    Unloading,
    /// Each slot with filament ejects, one after another.
    Ejecting,
    /// Every slot is out; the filament ends are to be secured.
    Secure,
    Drying,
    /// The heat is off; the slots go back in.
    Done,
    Error,
}

impl Phase {
    fn parse(s: &str) -> Option<Phase> {
        Some(match s {
            "idle" => Phase::Idle,
            "confirm" => Phase::Confirm,
            "unloading" => Phase::Unloading,
            "ejecting" => Phase::Ejecting,
            "secure" => Phase::Secure,
            "drying" => Phase::Drying,
            "done" => Phase::Done,
            "error" => Phase::Error,
            _ => return None,
        })
    }

    /// Whether the dry still runs: Cancel ends it. Done and error are dismissed instead.
    pub fn active(self) -> bool {
        matches!(self, Phase::Confirm | Phase::Unloading | Phase::Ejecting | Phase::Secure | Phase::Drying)
    }
}

/// Where a slot of the dry stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    Waiting,
    Unloading,
    Ejecting,
    Ejected,
    Failed,
    /// Back in the Box after the dry.
    Fed,
}

impl SlotState {
    fn parse(s: &str) -> SlotState {
        match s {
            "unloading" => SlotState::Unloading,
            "ejecting" => SlotState::Ejecting,
            "ejected" => SlotState::Ejected,
            "failed" => SlotState::Failed,
            "fed" => SlotState::Fed,
            _ => SlotState::Waiting,
        }
    }
}

/// A slot of the Box with filament when the dry was confirmed.
#[derive(Clone, Debug, PartialEq)]
pub struct DrySlot {
    /// From 0, as `SLOT=` takes it.
    pub slot: usize,
    /// "1A".
    pub label: String,
    /// The filament library's name for its filament, when known.
    pub filament: Option<String>,
    pub state: SlotState,
}

/// Why drying ended (`ended`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The Box air was back to the room's water: the filament stopped giving off moisture.
    Humidity,
    /// The time cap.
    Time,
    /// The Box heater was turned off elsewhere.
    Heater,
}

/// `vo_box_dry`'s status.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BoxDry {
    /// How many Boxes can dry; 0 hides the feature.
    pub boxes: usize,
    pub phase: Phase,
    /// The Box, from 1.
    pub unit: Option<usize>,
    pub slots: Vec<DrySlot>,
    /// °C, None until planned.
    pub temperature: Option<f64>,
    pub max_hours: Option<f64>,
    /// Epoch seconds.
    pub started: Option<f64>,
    /// Seconds dried so far, or in done how long it dried.
    pub elapsed: Option<f64>,
    /// %, now (in done, at the end).
    pub humidity: Option<f64>,
    pub humidity_start: Option<f64>,
    pub ended: Option<Ended>,
    pub error: Option<String>,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// The dry as Klipper reports it; None without the object (a Valve Oil without it) or with a state it doesn't know.
pub fn read(p: &Printer) -> Option<BoxDry> {
    let o = p.status.get(OBJECT)?;
    let phase = Phase::parse(o["state"].as_str().unwrap_or("idle"))?;
    let slots = o["slots"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let slot = s["slot"].as_u64()? as usize;
            Some(DrySlot {
                slot,
                label: s["label"].as_str().map(String::from).unwrap_or_else(|| super::qbox::slot_label(slot)),
                filament: s["filament"].as_str().map(str::trim).filter(|f| !f.is_empty()).map(String::from),
                state: SlotState::parse(s["state"].as_str().unwrap_or("")),
            })
        })
        .collect();
    let ended = match o["ended"].as_str() {
        Some("humidity") => Some(Ended::Humidity),
        Some("time") => Some(Ended::Time),
        Some("heater") => Some(Ended::Heater),
        _ => None,
    };
    Some(BoxDry {
        boxes: o["boxes"].as_u64().unwrap_or(0) as usize,
        phase,
        unit: o["box"].as_u64().filter(|n| *n > 0).map(|n| n as usize),
        slots,
        temperature: number(&o["temperature"]),
        max_hours: number(&o["max_hours"]),
        started: number(&o["started"]),
        elapsed: number(&o["elapsed"]),
        humidity: number(&o["humidity"]),
        humidity_start: number(&o["humidity_start"]),
        ended,
        error: o["error"].as_str().map(str::trim).filter(|e| !e.is_empty()).map(String::from),
    })
}

/// The dry the touchscreen shows: one under way, done, or failed, while Moonraker answers and Klipper is ready, so
/// Klipper stopped's restarts stay reachable.
pub fn shown(s: &State) -> Option<BoxDry> {
    if !s.connected || s.printer.klippy != Klippy::Ready {
        return None;
    }
    read(&s.printer).filter(|d| d.phase != Phase::Idle && d.unit.is_some())
}

/// Whether the Box tab offers Dry filament for Box `unit`: Klipper can dry it, no dry is under way or waiting to be
/// dismissed, and no print is printing or paused, which `VO_BOX_DRY` refuses.
pub fn offered(s: &State, unit: usize) -> bool {
    let p = &s.printer;
    s.connected
        && p.ready()
        && !p.job_active()
        && read(p).is_some_and(|d| d.phase == Phase::Idle && unit >= 1 && unit <= d.boxes)
}

/// Seconds dried: Klipper's count, or while drying, from when it started where that is later.
pub fn elapsed(d: &BoxDry, now: f64) -> Option<f64> {
    let since = d.started.filter(|_| d.phase == Phase::Drying).map(|start| (now - start).max(0.0));
    match (d.elapsed, since) {
        (Some(e), Some(s)) => Some(e.max(s)),
        (e, s) => e.or(s),
    }
}

/// A number with at most one decimal, without ".0": 50, 7.5.
pub fn decimal(v: f64) -> String {
    let text = format!("{:.1}", v);
    text.strip_suffix(".0").map(String::from).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn printer(status: Value) -> Printer {
        let mut p = Printer::default();
        p.set_objects(&json!({"objects": ["webhooks", "print_stats", OBJECT]}));
        p.merge(&json!({"webhooks": {"state": "ready"}, "print_stats": {"state": "standby"}}));
        p.merge(&json!({ OBJECT: status }));
        p
    }

    fn state(status: Value) -> State {
        State { connected: true, printer: printer(status), ..State::default() }
    }

    fn idle() -> Value {
        json!({"boxes": 2, "state": "idle", "box": null, "slots": [], "temperature": null, "max_hours": null,
               "started": null, "elapsed": null, "humidity": null, "humidity_start": null, "ended": null,
               "error": null})
    }

    #[test]
    fn idle_is_read_and_offers_each_box_it_can_dry() {
        let d = read(&printer(idle())).unwrap();
        assert_eq!(d.phase, Phase::Idle);
        assert_eq!(d.boxes, 2);
        assert_eq!(d.unit, None);
        let s = state(idle());
        assert!(shown(&s).is_none(), "idle shows nothing");
        assert!(offered(&s, 1) && offered(&s, 2));
        assert!(!offered(&s, 3), "only the Boxes Klipper can dry");
        let none = state(json!({"boxes": 0, "state": "idle"}));
        assert!(!offered(&none, 1), "boxes 0 hides it");
        assert!(read(&Printer::default()).is_none(), "a Valve Oil without the object");
        let mut printing = state(idle());
        printing.printer.merge(&json!({"print_stats": {"state": "printing"}}));
        assert!(!offered(&printing, 1), "VO_BOX_DRY refuses during a print");
        let mut paused = state(idle());
        paused.printer.merge(&json!({"print_stats": {"state": "paused"}}));
        assert!(!offered(&paused, 1));
    }

    #[test]
    fn confirm_without_a_plan_yet() {
        let d = read(&printer(json!({"boxes": 1, "state": "confirm", "box": 1, "slots": [
            {"slot": 0, "label": "1A", "filament": "QIDI PLA Matte", "state": "waiting"},
            {"slot": 2, "label": "1C", "filament": null, "state": "waiting"}],
            "temperature": null, "max_hours": null})))
        .unwrap();
        assert_eq!(d.phase, Phase::Confirm);
        assert_eq!(d.unit, Some(1));
        assert_eq!(d.temperature, None);
        assert_eq!(
            d.slots,
            [
                DrySlot {
                    slot: 0,
                    label: "1A".into(),
                    filament: Some("QIDI PLA Matte".into()),
                    state: SlotState::Waiting
                },
                DrySlot { slot: 2, label: "1C".into(), filament: None, state: SlotState::Waiting },
            ]
        );
        assert!(d.phase.active());
        assert!(!offered(&state(json!({"boxes": 1, "state": "confirm", "box": 1})), 1), "one dry at a time");
    }

    #[test]
    fn each_step_and_slot_state_is_read() {
        for (text, phase) in [
            ("unloading", Phase::Unloading),
            ("ejecting", Phase::Ejecting),
            ("secure", Phase::Secure),
            ("drying", Phase::Drying),
            ("done", Phase::Done),
            ("error", Phase::Error),
        ] {
            let d = read(&printer(json!({"boxes": 1, "state": text, "box": 1}))).unwrap();
            assert_eq!(d.phase, phase, "{text}");
            assert!(shown(&state(json!({"boxes": 1, "state": text, "box": 1}))).is_some(), "{text} shows");
        }
        let slots: Vec<Value> = ["waiting", "unloading", "ejecting", "ejected", "failed", "fed"]
            .iter()
            .enumerate()
            .map(|(i, st)| json!({"slot": 4 + i % 4, "label": "2A", "filament": "x", "state": st}))
            .collect();
        let d = read(&printer(json!({"boxes": 2, "state": "ejecting", "box": 2, "slots": slots}))).unwrap();
        let states: Vec<SlotState> = d.slots.iter().map(|s| s.state).collect();
        assert_eq!(
            states,
            [
                SlotState::Waiting,
                SlotState::Unloading,
                SlotState::Ejecting,
                SlotState::Ejected,
                SlotState::Failed,
                SlotState::Fed
            ]
        );
        assert!(read(&printer(json!({"boxes": 1, "state": "melting", "box": 1}))).is_none(), "an unknown state");
    }

    #[test]
    fn drying_and_done_carry_their_numbers() {
        let d = read(&printer(json!({"boxes": 1, "state": "drying", "box": 1, "temperature": 50.0, "max_hours": 8.0,
            "started": 1000.0, "elapsed": 3900, "humidity": 31.4, "humidity_start": 44.0, "ended": null})))
        .unwrap();
        assert_eq!((d.temperature, d.max_hours), (Some(50.0), Some(8.0)));
        assert_eq!((d.humidity, d.humidity_start), (Some(31.4), Some(44.0)));
        assert_eq!(elapsed(&d, 5000.0), Some(4000.0), "counts on between Klipper's updates");
        assert_eq!(elapsed(&d, 1500.0), Some(3900.0));
        let done = read(&printer(json!({"boxes": 1, "state": "done", "box": 1, "started": 1000.0, "elapsed": 7260,
            "humidity": 28.0, "humidity_start": 44.0, "ended": "humidity"})))
        .unwrap();
        assert_eq!(done.ended, Some(Ended::Humidity));
        assert_eq!(elapsed(&done, 99999.0), Some(7260.0), "done keeps how long it dried");
        for (text, ended) in [("time", Ended::Time), ("heater", Ended::Heater)] {
            let d = read(&printer(json!({"boxes": 1, "state": "done", "box": 1, "ended": text}))).unwrap();
            assert_eq!(d.ended, Some(ended));
        }
        let error =
            read(&printer(json!({"boxes": 1, "state": "error", "box": 1, "error": "1B didn't eject."}))).unwrap();
        assert_eq!(error.error.as_deref(), Some("1B didn't eject."));
        assert_eq!(decimal(50.0), "50");
        assert_eq!(decimal(7.5), "7.5");
    }

    #[test]
    fn hidden_while_klipper_is_not_ready_or_offline() {
        let mut s = state(json!({"boxes": 1, "state": "secure", "box": 1}));
        assert!(shown(&s).is_some());
        s.printer.merge(&json!({"webhooks": {"state": "shutdown"}}));
        assert!(shown(&s).is_none());
        let mut s = state(json!({"boxes": 1, "state": "secure", "box": 1}));
        s.connected = false;
        assert!(shown(&s).is_none());
    }
}
