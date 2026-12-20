//! The app's side of a Box dry (`screens::box_dry`): sending its commands one at a time, toasting a refusal, and
//! offering the buttons again once Klipper's status moves the dry on. A dry waiting to be confirmed wakes the screen
//! and keeps it awake, as the probe Z offset notice does; its other steps leave a sleeping screen asleep.

use super::{App, Req};
use crate::data::box_dry::{self, Phase};
use crate::data::box_model;
use crate::data::commands::Call;
use crate::screens::box_dry::{self as screen, Ack, Act};
use crate::ui::toast::Toast;
use std::time::{Duration, Instant};

/// How long after Moonraker answers the buttons wait for Klipper's status to move the dry on before they're offered
/// again.
const MOVING_ON_AT_MOST: Duration = Duration::from_secs(5);

impl App {
    /// The dry Klipper reports, as the screen shows it.
    fn box_dry_now(&self) -> Option<box_dry::BoxDry> {
        box_dry::shown(&self.state)
    }

    /// A dry is waiting to be confirmed: the screen wakes for it and stays awake.
    pub(super) fn box_dry_waiting(&self) -> bool {
        self.box_dry_now().is_some_and(|d| d.phase == Phase::Confirm)
    }

    pub(super) fn box_dry_act(&mut self, act: Act) {
        if self.view.box_dry.busy().is_some() {
            return;
        }
        let phase = match act {
            Act::Start(unit) => {
                let b = box_model::derive(&self.state);
                if !screen::offered(&self.state, &b, unit) {
                    return;
                }
                Phase::Idle
            }
            act => match self.box_dry_now() {
                Some(d) if screen::buttons(d.phase).contains(&act) => d.phase,
                _ => return,
            },
        };
        self.view.box_dry = Ack::Sending(act, phase);
        let call = Call::gcode(screen::command(act));
        self.request(call.method, call.params, Req::BoxDry);
    }

    /// Moonraker's answer: the buttons wait for Klipper's status, or come back with the refusal in a toast.
    pub(super) fn box_dry_answered(&mut self, refused: Option<&str>) {
        match refused {
            None => {
                if let Ack::Sending(act, phase) = self.view.box_dry {
                    self.view.box_dry = Ack::Sent(act, phase, Instant::now());
                }
            }
            Some(message) => {
                self.view.box_dry = Ack::Idle;
                self.note(format_args!("refused: {message}"));
                self.toast(Toast::error(message, Instant::now()));
            }
        }
        self.dirty = true;
    }

    /// Each pass of the loop: the buttons come back once the dry moved on from the step the command was sent in, the
    /// dry is gone, or a while after Moonraker answered.
    pub(super) fn box_dry_tick(&mut self, now: Instant) {
        let Some(sent_in) = self.view.box_dry.phase() else { return };
        let phase = box_dry::read(&self.state.printer).map(|d| d.phase);
        let gone = !self.state.connected || phase.is_none();
        let reset = gone
            || phase != Some(sent_in)
            || matches!(self.view.box_dry, Ack::Sent(_, _, at) if now.duration_since(at) >= MOVING_ON_AT_MOST);
        if reset {
            self.view.box_dry = Ack::Idle;
            self.dirty = true;
        }
    }

    /// When [`App::box_dry_tick`] next has something to do.
    pub(super) fn box_dry_due(&self) -> Option<Instant> {
        match self.view.box_dry {
            Ack::Sent(_, _, at) => Some(at + MOVING_ON_AT_MOST),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;
    use crate::data::moonraker::Incoming;
    use crate::screens::{Action, Tab};
    use serde_json::{json, Value};

    fn ready(app: &mut App, dry: Value) {
        app.state.connected = true;
        app.state.printer.objects.push(box_dry::OBJECT.into());
        app.notify(
            "notify_status_update",
            json!([{"webhooks": {"state": "ready"}, "print_stats": {"state": "standby"}, box_dry::OBJECT: dry}]),
        );
        app.draw(Instant::now());
    }

    fn sent(app: &App) -> usize {
        app.pending.values().filter(|r| matches!(r, Req::BoxDry)).count()
    }

    fn tap(app: &mut App, act: Act) {
        let (r, _) = app.hits.iter().find(|(_, a)| *a == Action::BoxDry(act)).expect("the button").clone();
        app.gesture(crate::panel::touch::Gesture::Press(r.center_x(), r.center_y()));
        app.gesture(crate::panel::touch::Gesture::Tap(r.center_x(), r.center_y()));
        app.draw(Instant::now());
    }

    fn confirm() -> Value {
        json!({"boxes": 1, "state": "confirm", "box": 1, "slots": [
            {"slot": 0, "label": "1A", "filament": "QIDI PLA Matte", "state": "waiting"}],
            "temperature": 50.0, "max_hours": 8.0})
    }

    #[test]
    fn confirm_sends_once_and_waits_for_klipper() {
        let mut app = app();
        ready(&mut app, confirm());
        app.view.tab = Tab::Home;
        app.draw(Instant::now());
        tap(&mut app, Act::Confirm);
        assert_eq!(sent(&app), 1);
        assert_eq!(app.view.box_dry, Ack::Sending(Act::Confirm, Phase::Confirm));
        assert!(app.hits.iter().all(|(_, a)| !matches!(a, Action::BoxDry(_))), "nothing more while it's sent");
        app.act(Action::BoxDry(Act::Confirm));
        assert_eq!(sent(&app), 1, "not sent twice");
        let id = *app.pending.iter().find(|(_, r)| matches!(r, Req::BoxDry)).unwrap().0;
        app.moonraker(Incoming::Reply { id, result: Ok(json!("ok")) });
        assert!(matches!(app.view.box_dry, Ack::Sent(Act::Confirm, Phase::Confirm, _)));
        app.notify("notify_status_update", json!([{box_dry::OBJECT: {"state": "ejecting"}}]));
        app.box_dry_tick(Instant::now());
        assert_eq!(app.view.box_dry, Ack::Idle, "Klipper moved on");
        app.draw(Instant::now());
        assert!(app.hits.iter().any(|(_, a)| *a == Action::BoxDry(Act::Cancel)));
    }

    #[test]
    fn a_refusal_is_toasted_and_the_buttons_come_back() {
        let mut app = app();
        ready(&mut app, confirm());
        tap(&mut app, Act::Confirm);
        let id = *app.pending.iter().find(|(_, r)| matches!(r, Req::BoxDry)).unwrap().0;
        app.moonraker(Incoming::Reply { id, result: Err((400, "A print is printing, so Box 1 can't dry.".into())) });
        assert_eq!(app.view.box_dry, Ack::Idle);
        assert_eq!(app.view.toast.as_ref().map(|t| t.text.as_str()), Some("A print is printing, so Box 1 can't dry."));
        app.draw(Instant::now());
        assert!(app.hits.iter().any(|(_, a)| *a == Action::BoxDry(Act::Confirm)));
    }

    #[test]
    fn a_button_the_step_doesnt_offer_sends_nothing() {
        let mut app = app();
        ready(&mut app, confirm());
        app.act(Action::BoxDry(Act::Secured));
        app.act(Action::BoxDry(Act::Dismiss));
        app.act(Action::BoxDry(Act::Start(1)));
        assert_eq!(sent(&app), 0);
    }

    #[test]
    fn the_buttons_come_back_a_while_after_the_answer() {
        let mut app = app();
        ready(&mut app, json!({"boxes": 1, "state": "secure", "box": 1}));
        tap(&mut app, Act::Secured);
        let id = *app.pending.iter().find(|(_, r)| matches!(r, Req::BoxDry)).unwrap().0;
        app.moonraker(Incoming::Reply { id, result: Ok(json!("ok")) });
        app.box_dry_tick(Instant::now());
        assert!(app.view.box_dry.busy().is_some());
        app.box_dry_tick(Instant::now() + MOVING_ON_AT_MOST);
        assert_eq!(app.view.box_dry, Ack::Idle);
    }

    #[test]
    fn confirm_wakes_the_screen_and_other_steps_dont() {
        let mut app = app();
        app.state.system.prefs.sleep_minutes = 1;
        ready(&mut app, json!({"boxes": 1, "state": "drying", "box": 1}));
        app.view.standby = true;
        app.system_tick(Instant::now());
        assert!(app.view.standby, "drying leaves it asleep");
        app.notify("notify_status_update", json!([{box_dry::OBJECT: {"state": "confirm"}}]));
        app.system_tick(Instant::now());
        assert!(!app.view.standby, "woken to confirm");
        app.sys_touched_at(Instant::now() - Duration::from_secs(600));
        app.system_tick(Instant::now() + Duration::from_secs(600));
        assert!(!app.view.standby, "kept awake while it waits");
    }
}
