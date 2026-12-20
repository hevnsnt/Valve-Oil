//! Drying a Box's filament (`data::box_dry`, Valve Oil's `vo_box_dry`): the Box tab's Dry filament asks for it, and
//! from then on the touchscreen runs the dry, whichever client asked. It takes the content area, leaving the rail and
//! the top bar with Stop, as Klipper stopped does: on the Box tab always, and on Home, Files, and Control between
//! prints. While the Box dries, which can take hours, Files and Control stay free to start and run a print, and while
//! a print runs only the Box tab shows the dry, so the print's own pages and controls stay reachable. Settings is
//! never covered.
//!
//! confirm: what the dry does, the slots it takes out, Cancel and Confirm. unloading and ejecting: each slot's
//! progress, Cancel. secure: secure the ends, Cancel and Secured, start drying. drying: the temperature, how long it
//! has dried, the humidity now and at the start, the time cap, Cancel. done: why it ended, how long it dried, how far
//! the humidity fell, and each slot ticked off as it goes back in, Dismiss. error: Klipper's reason, Dismiss.

use super::frame::CONTENT;
use super::{Action, Tab};
use crate::data::box_dry::{self, BoxDry, DrySlot, Ended, Phase, SlotState};
use crate::data::box_model::cmd;
use crate::data::format;
use crate::data::i18n::Language;
use crate::data::state::State;
use crate::gfx::color::Color;
use crate::gfx::geom::Rect;
use crate::gfx::icons::Icon;
use crate::gfx::text::TextStyle;
use crate::ui::frame::Ui;
use crate::ui::step::{Ring, Step};
use crate::ui::widgets::{self, lh, ButtonKind, Label, BOLD, SEMIBOLD};
use std::time::Instant;

/// What a touch on the dry, or the Box tab's Dry filament, asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Dry filament on the Box tab, for the Box.
    Start(usize),
    Confirm,
    Secured,
    Cancel,
    Dismiss,
}

/// The command each act sends.
pub fn command(act: Act) -> String {
    match act {
        Act::Start(unit) => cmd::dry(unit),
        Act::Confirm => cmd::dry_confirm(),
        Act::Secured => cmd::dry_secured(),
        Act::Cancel => cmd::dry_cancel(),
        Act::Dismiss => cmd::dry_done(),
    }
}

/// A command sent from here, while Klipper hasn't yet moved the dry on from the step it was sent in.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Ack {
    #[default]
    Idle,
    /// Sent in this step; Moonraker hasn't answered.
    Sending(Act, Phase),
    /// Moonraker answered; waiting a moment for Klipper's status to move on.
    Sent(Act, Phase, Instant),
}

impl Ack {
    /// The act on its way, while the buttons wait for it.
    pub fn busy(&self) -> Option<Act> {
        match self {
            Ack::Idle => None,
            Ack::Sending(act, _) | Ack::Sent(act, _, _) => Some(*act),
        }
    }

    /// The step it was sent in.
    pub fn phase(&self) -> Option<Phase> {
        match self {
            Ack::Idle => None,
            Ack::Sending(_, phase) | Ack::Sent(_, phase, _) => Some(*phase),
        }
    }
}

/// The dry to draw in place of `tab`'s screen, if it takes it.
pub fn covers(s: &State, tab: Tab) -> Option<BoxDry> {
    let d = box_dry::shown(s)?;
    let free = !s.printer.job_active();
    let takes = match tab {
        Tab::Box => true,
        Tab::Home => free,
        Tab::Files | Tab::Control => free && d.phase != Phase::Drying,
        Tab::Settings => false,
    };
    takes.then_some(d)
}

/// The buttons each step offers, left to right.
pub fn buttons(phase: Phase) -> &'static [Act] {
    match phase {
        Phase::Idle => &[],
        Phase::Confirm => &[Act::Cancel, Act::Confirm],
        Phase::Unloading | Phase::Ejecting | Phase::Drying => &[Act::Cancel],
        Phase::Secure => &[Act::Cancel, Act::Secured],
        Phase::Done | Phase::Error => &[Act::Dismiss],
    }
}

fn button_text(act: Act) -> &'static str {
    match act {
        Act::Start(_) => "Dry filament",
        Act::Confirm => "Confirm",
        Act::Secured => "Secured, start drying",
        Act::Cancel => "Cancel",
        Act::Dismiss => "Dismiss",
    }
}

/// The line under the title.
fn subtitle(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle | Phase::Confirm => "Nothing has moved yet.",
        Phase::Unloading | Phase::Ejecting => "Taking the filament out",
        Phase::Secure => "Secure the filament ends",
        Phase::Drying => "Drying",
        Phase::Done => "Drying finished",
        Phase::Error => "Drying stopped",
    }
}

pub const SECURE: &str = "Secure each filament end so the spool can’t unwind.";
pub const STOPS: &str = "Stops once the filament stops giving off moisture, after at least 2 hours.";
pub const FEED: &str = "Push each filament back into its slot. Each is ticked once the Box takes it.";

/// "Dry filament · Box 1".
pub fn title(unit: usize, language: Language) -> String {
    format!("{} · Box {unit}", crate::data::i18n::text(language, "Dry filament"))
}

/// What confirming does: eject, secure, then dry at the temperature, or the lowest of the spools' before it's planned.
pub fn confirm_text(unit: usize, temperature: Option<f64>, language: Language) -> String {
    let t = temperature.map(box_dry::decimal);
    match (language, t) {
        (Language::English, Some(t)) => format!(
            "Box {unit} ejects every loaded filament, then asks you to secure each end. It then dries at {t} °C until \
             the filament stops giving off moisture."
        ),
        (Language::English, None) => format!(
            "Box {unit} ejects every loaded filament, then asks you to secure each end. It then dries at the lowest \
             drying temperature of the spools until the filament stops giving off moisture."
        ),
        (Language::Russian, Some(t)) => format!(
            "Box {unit} извлечёт весь загруженный филамент и попросит закрепить каждый конец. Затем он сушит при {t} \
             °C, пока филамент не перестанет отдавать влагу."
        ),
        (Language::Russian, None) => format!(
            "Box {unit} извлечёт весь загруженный филамент и попросит закрепить каждый конец. Затем он сушит при самой \
             низкой температуре сушки этих катушек, пока филамент не перестанет отдавать влагу."
        ),
        (Language::Hungarian, Some(t)) => format!(
            "A Box {unit} kiadja az összes betöltött szálat, majd kéri, hogy rögzítsd a végüket. Ezután {t} °C-on \
             szárít, amíg a szál nedvességet ad le."
        ),
        (Language::Hungarian, None) => format!(
            "A Box {unit} kiadja az összes betöltött szálat, majd kéri, hogy rögzítsd a végüket. Ezután a tekercsek \
             legalacsonyabb szárítási hőmérsékletén szárít, amíg a szál nedvességet ad le."
        ),
        (Language::Chinese, Some(t)) => {
            format!("Box {unit} 会弹出所有已加载的耗材，然后请你固定每个末端。之后以 {t} °C 烘干，直到耗材不再释放水分。")
        }
        (Language::Chinese, None) => format!(
            "Box {unit} 会弹出所有已加载的耗材，然后请你固定每个末端。之后以这些料盘中最低的烘干温度烘干，直到耗材不再释放水分。"
        ),
        (Language::Japanese, Some(t)) => format!(
            "Box {unit} はロード済みのフィラメントをすべて排出し、各フィラメントの端の固定を求めます。その後、フィラメントから水分が出なくなるまで {t} °C で乾燥します。"
        ),
        (Language::Japanese, None) => format!(
            "Box {unit} はロード済みのフィラメントをすべて排出し、各フィラメントの端の固定を求めます。その後、フィラメントから水分が出なくなるまで、スプールの乾燥温度のうち最も低い温度で乾燥します。"
        ),
    }
}

/// Why drying ended and how long it dried.
pub fn done_text(ended: Option<Ended>, dried: &str, language: Language) -> String {
    match (language, ended) {
        (Language::English, Some(Ended::Humidity)) => {
            format!("Dried for {dried}, until the filament stopped giving off moisture.")
        }
        (Language::English, Some(Ended::Time)) => format!("Dried for {dried} and reached its time cap."),
        (Language::English, Some(Ended::Heater)) => {
            format!("Dried for {dried}, until the Box heater was turned off.")
        }
        (Language::English, None) => format!("Dried for {dried}."),
        (Language::Russian, Some(Ended::Humidity)) => {
            format!("Сушка шла {dried}, пока филамент не перестал отдавать влагу.")
        }
        (Language::Russian, Some(Ended::Time)) => format!("Сушка шла {dried} и достигла предела времени."),
        (Language::Russian, Some(Ended::Heater)) => {
            format!("Сушка шла {dried}, пока нагреватель Box не выключили.")
        }
        (Language::Russian, None) => format!("Сушка шла {dried}."),
        (Language::Hungarian, Some(Ended::Humidity)) => {
            format!("{dried} száradt, amíg a szál már nem adott le nedvességet.")
        }
        (Language::Hungarian, Some(Ended::Time)) => format!("{dried} száradt, és elérte az időkorlátot."),
        (Language::Hungarian, Some(Ended::Heater)) => {
            format!("{dried} száradt, amíg a Box fűtését ki nem kapcsolták.")
        }
        (Language::Hungarian, None) => format!("{dried} száradt."),
        (Language::Chinese, Some(Ended::Humidity)) => format!("已烘干 {dried}，直到耗材不再释放水分。"),
        (Language::Chinese, Some(Ended::Time)) => format!("已烘干 {dried}，达到时间上限。"),
        (Language::Chinese, Some(Ended::Heater)) => format!("已烘干 {dried}，直到 Box 加热器被关闭。"),
        (Language::Chinese, None) => format!("已烘干 {dried}。"),
        (Language::Japanese, Some(Ended::Humidity)) => {
            format!("フィラメントから水分が出なくなるまで {dried} 乾燥しました。")
        }
        (Language::Japanese, Some(Ended::Time)) => format!("{dried} 乾燥し、時間の上限に達しました。"),
        (Language::Japanese, Some(Ended::Heater)) => {
            format!("Box のヒーターがオフになるまで {dried} 乾燥しました。")
        }
        (Language::Japanese, None) => format!("{dried} 乾燥しました。"),
    }
}

/// A humidity as the Box tab shows it: "31%".
fn percent(h: f64) -> String {
    format!("{h:.0}%")
}

const PAD: f32 = 20.0;
const HEAD: f32 = 44.0;
const BUTTON_H: f32 = 56.0;
const GAP: f32 = 14.0;
const ROW_GAP: f32 = 6.0;
const ROW_MAX: f32 = 40.0;
const BODY: f32 = 16.0;

/// Draws the dry in the content area.
pub fn draw(ui: &mut Ui<Action>, s: &State, d: &BoxDry, ack: &Ack) {
    let t = ui.theme;
    let r = CONTENT;
    let error = d.phase == Phase::Error;
    widgets::card(ui, r);
    if error {
        ui.push(Step::Box { r, radius: 14.0, fill: Color::TRANSPARENT, ring: Some(Ring::inset(t.bad, 1.5)) });
    }
    let inner = r.inset(PAD);
    let unit = d.unit.unwrap_or(1);

    // The heading: a tile with the step's icon, the title, and the step.
    let tile = Rect::new(inner.x, inner.y, HEAD, HEAD);
    let (icon, color, fill) = match d.phase {
        Phase::Error => (Icon::TriangleAlert, t.bad, t.bad_tint),
        Phase::Done => (Icon::CircleCheck, t.good, t.good_tint),
        Phase::Drying => (Icon::Flame, t.accent_ink, t.accent_tint),
        _ => (Icon::Droplets, t.accent_ink, t.accent_tint),
    };
    ui.push(Step::Box { r: tile, radius: 12.0, fill, ring: None });
    ui.push(Step::Icon { icon, x: tile.x + 10.0, y: tile.y + 10.0, size: 24.0, color });
    let hx = tile.right() + 12.0;
    let hw = inner.right() - hx;
    let hy = tile.center_y() - (lh(20.0) + lh(14.0)) / 2.0;
    let heading = title(unit, ui.locale());
    widgets::text_fit(ui, hx, hy, lh(20.0), &heading, TextStyle::new(20.0, BOLD), t.ink, hw);
    let sub = ui.tr(subtitle(d.phase));
    widgets::text_fit(ui, hx, hy + lh(20.0), lh(14.0), sub, TextStyle::new(14.0, 400), t.ink_2, hw);

    let row = Rect::new(inner.x, inner.bottom() - BUTTON_H, inner.w, BUTTON_H);
    let body = Rect::new(inner.x, tile.bottom() + GAP, inner.w, row.y - GAP - tile.bottom() - GAP);
    match d.phase {
        Phase::Idle => {}
        Phase::Confirm => {
            let text = confirm_text(unit, d.temperature, ui.locale());
            let y = paragraph(ui, body, body.y, &text, TextStyle::new(BODY, 400), t.ink, 4);
            slot_rows(ui, body, y + GAP, d);
        }
        Phase::Unloading | Phase::Ejecting => slot_rows(ui, body, body.y, d),
        Phase::Secure => {
            let text = ui.tr(SECURE);
            let y = paragraph(ui, body, body.y, text, TextStyle::new(BODY, SEMIBOLD), t.ink, 2);
            slot_rows(ui, body, y + GAP, d);
        }
        Phase::Drying => drying(ui, s, body, d),
        Phase::Done => {
            let dried = box_dry::elapsed(d, s.now).map_or_else(|| "-".into(), |e| format::duration(e, ui.locale()));
            let text = done_text(d.ended, &dried, ui.locale());
            let mut y = paragraph(ui, body, body.y, &text, TextStyle::new(BODY, SEMIBOLD), t.ink, 2);
            if let (Some(from), Some(to)) = (d.humidity_start, d.humidity) {
                let line = format!("{} {} → {}", ui.tr("Humidity"), percent(from), percent(to));
                y = paragraph(ui, body, y, &line, TextStyle::new(15.0, 400), t.ink_2, 1);
            }
            let feed = ui.tr(FEED);
            let y = paragraph(ui, body, y + 8.0, feed, TextStyle::new(15.0, 400), t.ink_2, 2);
            slot_rows(ui, body, y + 10.0, d);
        }
        Phase::Error => {
            let text = d.error.clone().unwrap_or_default();
            paragraph(ui, body, body.y, &text, TextStyle::new(BODY, 500), t.ink, 7);
        }
    }

    // The buttons; a lone one takes the right half.
    let acts = buttons(d.phase);
    let busy = ack.busy();
    let area = if acts.len() == 1 { row.split_right(row.w / 2.0, 0.0).1 } else { row };
    let list: Vec<(ButtonKind, Label, Action, bool)> = acts
        .iter()
        .map(|&act| {
            let kind = match act {
                Act::Confirm | Act::Secured | Act::Dismiss => ButtonKind::Primary,
                _ => ButtonKind::Plain,
            };
            let mut label = Label::new(ui.tr(button_text(act)), 17.0);
            if busy == Some(act) {
                label = label.icon(Icon::LoaderCircle, 20.0);
            }
            (kind, label, Action::BoxDry(act), busy.is_none())
        })
        .collect();
    widgets::button_row(ui, area, 12.0, &list);
}

/// Wrapped text from `y` in `body`, at most `lines` lines; where the next thing goes.
fn paragraph(ui: &mut Ui<Action>, body: Rect, y: f32, text: &str, style: TextStyle, color: Color, lines: usize) -> f32 {
    let mut y = y;
    for line in widgets::wrap(ui, text, &style, body.w, lines) {
        widgets::text(ui, body.x, y, lh(style.size), &line, style, color);
        y += lh(style.size);
    }
    y
}

/// A slot's state: its icon, words, and color. Done lists the slots to feed back, ticked once they are.
fn slot_state(ui: &Ui<Action>, phase: Phase, st: SlotState) -> (Icon, &'static str, Color) {
    let t = ui.theme;
    match (phase, st) {
        (_, SlotState::Fed) => (Icon::CircleCheck, ui.tr("Back in"), t.good),
        (Phase::Done, _) => (Icon::Circle, "", t.ink_3),
        (_, SlotState::Waiting) => (Icon::Circle, ui.tr("Waiting"), t.ink_3),
        (_, SlotState::Unloading) => (Icon::LoaderCircle, ui.tr("Unloading…"), t.accent_ink),
        (_, SlotState::Ejecting) => (Icon::LoaderCircle, ui.tr("Ejecting…"), t.accent_ink),
        (_, SlotState::Ejected) => (Icon::Eject, ui.tr("Ejected"), t.ink_2),
        (_, SlotState::Failed) => (Icon::CircleX, ui.tr("Failed"), t.bad),
    }
}

/// The dry's slots from `y` to the bottom of `body`: the slot, its filament, and where it stands.
fn slot_rows(ui: &mut Ui<Action>, body: Rect, y: f32, d: &BoxDry) {
    let n = d.slots.len();
    if n == 0 {
        return;
    }
    let room = body.bottom() - y;
    let h = ((room - ROW_GAP * (n - 1) as f32) / n as f32).min(ROW_MAX);
    if h < lh(15.0) {
        return;
    }
    for (i, slot) in d.slots.iter().enumerate() {
        let r = Rect::new(body.x, y + i as f32 * (h + ROW_GAP), body.w, h);
        slot_row(ui, r, d.phase, slot);
    }
}

fn slot_row(ui: &mut Ui<Action>, r: Rect, phase: Phase, slot: &DrySlot) {
    let t = ui.theme;
    ui.push(Step::Box { r, radius: 10.0, fill: t.inset, ring: None });
    let mid = r.center_y();
    let label_style = TextStyle::new(15.0, BOLD);
    widgets::text(ui, r.x + 12.0, mid - lh(15.0) / 2.0, lh(15.0), &slot.label, label_style, t.ink);
    let x = r.x + 12.0 + 36.0;
    let (icon, words, color) = slot_state(ui, phase, slot.state);
    let state_style = TextStyle::new(14.0, SEMIBOLD);
    let words_w = if words.is_empty() { 0.0 } else { ui.measure(words, &state_style) + 7.0 };
    let icon_size = 18.0;
    let state_w = icon_size + words_w;
    let sx = r.right() - 12.0 - state_w;
    ui.push(Step::Icon { icon, x: sx, y: mid - icon_size / 2.0, size: icon_size, color });
    if !words.is_empty() {
        widgets::text(ui, sx + icon_size + 7.0, mid - lh(14.0) / 2.0, lh(14.0), words, state_style, color);
    }
    let (name, ink) = match &slot.filament {
        Some(name) => (name.as_str(), t.ink),
        None => (ui.tr("Unknown filament"), t.ink_3),
    };
    let name_style = TextStyle::new(15.0, 400);
    widgets::text_fit(ui, x, mid - lh(15.0) / 2.0, lh(15.0), name, name_style, ink, sx - 12.0 - x);
}

/// Drying: four tiles (the temperature, how long it has dried, the humidity now and at the start, the time cap), and
/// when it stops.
fn drying(ui: &mut Ui<Action>, s: &State, body: Rect, d: &BoxDry) {
    let t = ui.theme;
    let language = ui.locale();
    let dash = || "-".to_string();
    let tiles: [(&str, String, Option<String>); 4] = [
        ("Temperature", d.temperature.map_or_else(dash, |v| format!("{} °C", box_dry::decimal(v))), None),
        ("Dried for", box_dry::elapsed(d, s.now).map_or_else(dash, |e| format::duration(e, language)), None),
        (
            "Humidity",
            d.humidity.map_or_else(dash, percent),
            d.humidity_start.map(|h| format!("{} {}", ui.tr("At start"), percent(h))),
        ),
        ("Time cap", d.max_hours.map_or_else(dash, |h| format::duration(h * 3600.0, language)), None),
    ];
    let tile_h = 104.0;
    let w = (body.w - 3.0 * 12.0) / 4.0;
    for (i, (label, value, under)) in tiles.iter().enumerate() {
        let r = Rect::new(body.x + i as f32 * (w + 12.0), body.y, w, tile_h);
        ui.push(Step::Box { r, radius: 12.0, fill: t.inset, ring: None });
        let inner = r.inset_xy(12.0, 12.0);
        let label = ui.tr(label);
        widgets::text_fit(ui, inner.x, inner.y, lh(13.0), label, TextStyle::new(13.0, SEMIBOLD), t.ink_3, inner.w);
        let value_y = inner.y + lh(13.0) + 4.0;
        widgets::text_fit(ui, inner.x, value_y, lh(22.0), value, TextStyle::new(22.0, BOLD), t.ink, inner.w);
        if let Some(under) = under {
            let y = value_y + lh(22.0);
            widgets::text_fit(ui, inner.x, y, lh(13.0), under, TextStyle::new(13.0, 400), t.ink_2, inner.w);
        }
    }
    let stops = ui.tr(STOPS);
    paragraph(ui, body, body.y + tile_h + GAP, stops, TextStyle::new(15.0, 400), t.ink_2, 2);
}

/// The Box tab's Dry filament for Box `unit`, when it's offered and the Box has filament to dry.
pub fn offered(s: &State, b: &crate::data::box_model::BoxModel, unit: usize) -> bool {
    use crate::data::qbox::EXTERNAL_SLOT;
    box_dry::offered(s, unit)
        && b.base.slots.iter().any(|sl| sl.index != EXTERNAL_SLOT && sl.index / 4 + 1 == unit && sl.present)
}

/// The Box tab's Dry filament: its label with the icon, or the icon alone in `room` too narrow for the words.
pub fn start_label(ui: &Ui<Action>, room: f32) -> (Label<'static>, f32) {
    let full = Label::new(ui.tr("Dry filament"), 15.0).icon(Icon::Droplets, 18.0);
    let w = full.width(ui) + 8.0;
    if w <= room {
        (full, w)
    } else {
        (Label::new(ui.tr(""), 15.0).icon(Icon::Droplets, 18.0), 44.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::color::Theme;
    use crate::gfx::text::Fonts;
    use crate::screens::{build, Look, View};
    use serde_json::{json, Value};
    use std::path::Path;

    fn load(name: &str) -> (State, View) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        crate::fixture::load(&path).unwrap()
    }

    fn targets(s: &State, v: &View) -> Vec<Action> {
        let fonts = Fonts::new();
        let look = Look { theme: Theme::dark(None), logo: None, mark: None, big_mark: None };
        build(s, &look, v, &fonts, None).hits.into_iter().map(|(_, a)| a).collect()
    }

    fn dry_acts(s: &State, v: &View) -> Vec<Act> {
        targets(s, v)
            .into_iter()
            .filter_map(|a| match a {
                Action::BoxDry(act) => Some(act),
                _ => None,
            })
            .collect()
    }

    fn set(s: &mut State, status: Value) {
        s.printer.merge(&json!({ box_dry::OBJECT: status }));
    }

    #[test]
    fn each_step_offers_its_buttons() {
        assert_eq!(buttons(Phase::Confirm), [Act::Cancel, Act::Confirm]);
        assert_eq!(buttons(Phase::Unloading), [Act::Cancel]);
        assert_eq!(buttons(Phase::Ejecting), [Act::Cancel]);
        assert_eq!(buttons(Phase::Secure), [Act::Cancel, Act::Secured]);
        assert_eq!(buttons(Phase::Drying), [Act::Cancel]);
        assert_eq!(buttons(Phase::Done), [Act::Dismiss]);
        assert_eq!(buttons(Phase::Error), [Act::Dismiss]);
        assert!(buttons(Phase::Idle).is_empty());
        let (mut s, v) = load("box-dry-confirm.json");
        for (state, acts) in [
            ("confirm", vec![Act::Cancel, Act::Confirm]),
            ("unloading", vec![Act::Cancel]),
            ("ejecting", vec![Act::Cancel]),
            ("secure", vec![Act::Cancel, Act::Secured]),
            ("drying", vec![Act::Cancel]),
            ("done", vec![Act::Dismiss]),
            ("error", vec![Act::Dismiss]),
        ] {
            set(&mut s, json!({"state": state}));
            assert_eq!(dry_acts(&s, &v), acts, "{state}");
        }
        // While a command is on its way, nothing more is sent.
        set(&mut s, json!({"state": "confirm"}));
        let busy = View { box_dry: Ack::Sending(Act::Confirm, Phase::Confirm), ..v.clone() };
        assert!(dry_acts(&s, &busy).is_empty());
    }

    #[test]
    fn commands_are_box_drys() {
        assert_eq!(command(Act::Start(2)), "VO_BOX_DRY BOX=2");
        assert_eq!(command(Act::Confirm), "VO_BOX_DRY_CONFIRM");
        assert_eq!(command(Act::Secured), "VO_BOX_DRY_SECURED");
        assert_eq!(command(Act::Cancel), "VO_BOX_DRY_CANCEL");
        assert_eq!(command(Act::Dismiss), "VO_BOX_DRY_DONE");
    }

    #[test]
    fn the_dry_takes_the_content_but_leaves_stop_and_print_controls() {
        let (mut s, v) = load("box-dry-drying.json");
        let at = |s: &State, tab: Tab| covers(s, tab).is_some();
        // Drying between prints: Box and Home show it; Files and Control stay free to start a print.
        assert!(at(&s, Tab::Box) && at(&s, Tab::Home));
        assert!(!at(&s, Tab::Files) && !at(&s, Tab::Control) && !at(&s, Tab::Settings));
        // A step that needs the operator takes every tab but Settings.
        set(&mut s, json!({"state": "secure"}));
        assert!(at(&s, Tab::Files) && at(&s, Tab::Control) && !at(&s, Tab::Settings));
        // During a print only the Box tab shows it, and the top bar keeps Stop.
        set(&mut s, json!({"state": "drying"}));
        s.printer.merge(&json!({"print_stats": {"state": "printing", "filename": "a.gcode"}}));
        assert!(at(&s, Tab::Box));
        assert!(!at(&s, Tab::Home) && !at(&s, Tab::Files) && !at(&s, Tab::Control));
        let boxed = View { tab: Tab::Box, ..v.clone() };
        let acts = targets(&s, &boxed);
        assert!(acts.contains(&Action::Stop), "Stop stays in the top bar");
        assert!(acts.contains(&Action::BoxDry(Act::Cancel)));
        assert!(acts.contains(&Action::Tab(Tab::Home)), "the rail stays");
        // Idle: nothing.
        set(&mut s, json!({"state": "idle", "box": null}));
        assert!(!at(&s, Tab::Box));
    }

    #[test]
    fn the_box_tab_offers_dry_filament_between_prints() {
        let (mut s, v) = load("box-dry-offered.json");
        let v = View { tab: Tab::Box, ..v };
        assert!(dry_acts(&s, &v).contains(&Act::Start(1)));
        s.printer.merge(&json!({"print_stats": {"state": "printing", "filename": "a.gcode"}}));
        assert!(!dry_acts(&s, &v).iter().any(|a| matches!(a, Act::Start(_))), "hidden during a print");
        let (mut s, v) = load("box-dry-offered.json");
        set(&mut s, json!({"boxes": 0}));
        assert!(!dry_acts(&s, &v).iter().any(|a| matches!(a, Act::Start(_))), "hidden where no Box can dry");
    }

    #[test]
    fn the_text_says_the_temperature_once_planned() {
        let text = confirm_text(1, Some(50.0), Language::English);
        assert!(text.contains("dries at 50 °C until the filament stops giving off moisture"), "{text}");
        let text = confirm_text(2, None, Language::English);
        assert!(text.starts_with("Box 2 ejects every loaded filament"), "{text}");
        assert!(text.contains("the lowest drying temperature of the spools"), "{text}");
        assert_eq!(
            done_text(Some(Ended::Humidity), "3 h 10 m", Language::English),
            "Dried for 3 h 10 m, until the filament stopped giving off moisture."
        );
        assert_eq!(
            done_text(Some(Ended::Time), "8 h 00 m", Language::English),
            "Dried for 8 h 00 m and reached its time cap."
        );
        assert!(done_text(Some(Ended::Heater), "1 h 00 m", Language::English).contains("heater was turned off"));
        assert_eq!(title(1, Language::English), "Dry filament · Box 1");
    }
}
