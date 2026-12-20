// Drying the filament of one QIDI Box (Valve Oil's vo_box_dry), between prints. VO_BOX_DRY BOX=<n> only asks for it;
// the touchscreen confirms, the Box's slots unload and eject, the operator secures the filament ends and confirms there,
// and the Box heats until its filament stops giving off moisture. Valve Oil UI asks for it, follows it in the Box's section of the
// Box card, and can cancel or dismiss it. Nothing here touches Moonraker or the browser, so tests import it directly.
import type { PrinterState } from './printer'
import { isRecord, num, record, text } from '../lib/json'
import { QIDI_BOX_EXTERNAL_SLOT, type QidiBoxSlot } from '../qidi/qidi-box'

export const BOX_DRY_OBJECT = 'vo_box_dry'

export const BOX_DRY_STAGES = ['idle', 'confirm', 'unloading', 'ejecting', 'secure', 'drying', 'done', 'error'] as const
export type BoxDryStage = (typeof BOX_DRY_STAGES)[number]

export const BOX_DRY_SLOT_STATES = ['waiting', 'unloading', 'ejecting', 'ejected', 'failed', 'fed'] as const
export type BoxDrySlotState = (typeof BOX_DRY_SLOT_STATES)[number]

/** Why drying ended: the filament stopped giving off moisture, the time cap, or the Box heater turned off elsewhere. */
export const BOX_DRY_ENDINGS = ['humidity', 'time', 'heater'] as const
export type BoxDryEnding = (typeof BOX_DRY_ENDINGS)[number]

/** A slot the dry takes out: its number from 0 as SLOT= takes it, its label (1A), and its library filament's name. */
export type BoxDrySlot = { slot: number; label: string; filament: string | null; state: BoxDrySlotState }

export type BoxDry = {
  /** How many Boxes can dry, from Box 1; 0 where none can. */
  boxes: number
  stage: BoxDryStage
  /** The Box drying, from 1, or null while idle. */
  box: number | null
  slots: BoxDrySlot[]
  /** The drying temperature in °C; null in confirm means the printer will refuse the confirm. */
  temperature: number | null
  maxHours: number | null
  /** When drying started, in the printer's epoch seconds. */
  started: number | null
  /** Seconds dried so far, or in done how long it dried. */
  elapsed: number | null
  /** The Box humidity in % now, or in done at the end. */
  humidity: number | null
  humidityStart: number | null
  ended: BoxDryEnding | null
  /** The printer's reason in error, in English as it sends it. */
  error: string | null
}

const oneOf = <T extends string>(list: readonly T[], value: unknown): T | null => ((list as readonly unknown[]).includes(value) ? (value as T) : null)

function drySlot(value: unknown): BoxDrySlot | null {
  if (!isRecord(value)) return null
  const slot = num(value.slot)
  if (slot == null || !Number.isInteger(slot)) return null
  return { slot, label: text(value.label), filament: text(value.filament) || null, state: oneOf(BOX_DRY_SLOT_STATES, value.state) ?? 'waiting' }
}

/** vo_box_dry's status, or null on a printer without it. A state this UI doesn't know reads as idle. */
export function boxDry(status: PrinterState['status']): BoxDry | null {
  const raw = status[BOX_DRY_OBJECT]
  if (raw == null) return null
  const st = record(raw)
  const boxes = num(st.boxes)
  const box = num(st.box)
  return {
    boxes: boxes != null && boxes > 0 ? Math.floor(boxes) : 0,
    stage: oneOf(BOX_DRY_STAGES, st.state) ?? 'idle',
    box: box != null && box >= 1 ? box : null,
    slots: Array.isArray(st.slots) ? st.slots.map(drySlot).filter((s): s is BoxDrySlot => s != null) : [],
    temperature: num(st.temperature),
    maxHours: num(st.max_hours),
    started: num(st.started),
    elapsed: num(st.elapsed),
    humidity: num(st.humidity),
    humidityStart: num(st.humidity_start),
    ended: oneOf(BOX_DRY_ENDINGS, st.ended),
    error: text(st.error) || null,
  }
}

/** A dry under way, which VO_BOX_DRY_CANCEL ends with the heat off. */
export const boxDryActive = (stage: BoxDryStage) => stage === 'confirm' || stage === 'unloading' || stage === 'ejecting' || stage === 'secure' || stage === 'drying'

/** What a Box's section of the Box card shows for drying. */
export type BoxDryView = {
  /** Dry filament beside Heat. */
  button: boolean
  /** The dry's status strip, in the Box that dries. */
  strip: Exclude<BoxDryStage, 'idle'> | null
  cancel: boolean
  dismiss: boolean
}

type BoxFacts = { dry: BoxDry | null; busy: boolean; printState: string; slots: readonly QidiBoxSlot[] }

/**
 * What Box `unit` shows. Dry filament sits beside Heat on each Box that can dry while no dry runs, and only when it
 * applies: between prints, with Klipper ready, no Box step running, and filament in one of the Box's slots, as Klipper
 * asks. A dry shows its strip in its own Box only, with Cancel while it's under way and Dismiss once it's done or
 * failed. Every other step happens on the printer's touchscreen.
 */
export function boxDryView(box: BoxFacts, unit: number): BoxDryView {
  const dry = box.dry
  const none: BoxDryView = { button: false, strip: null, cancel: false, dismiss: false }
  if (!dry || dry.boxes < 1) return none
  if (dry.stage !== 'idle') {
    if (dry.box !== unit) return none
    return { ...none, strip: dry.stage, cancel: boxDryActive(dry.stage), dismiss: dry.stage === 'done' || dry.stage === 'error' }
  }
  if (unit > dry.boxes) return none
  const printing = box.printState === 'printing' || box.printState === 'paused'
  const filament = box.slots.some((s) => s.index !== QIDI_BOX_EXTERNAL_SLOT && Math.floor(s.index / 4) === unit - 1 && s.present)
  return { ...none, button: !printing && !box.busy && filament }
}

/** The slot a step is working on now, for the strip's line while it unloads or ejects. */
export function boxDryCurrentSlot(dry: BoxDry): BoxDrySlot | null {
  const want = dry.stage === 'unloading' ? 'unloading' : dry.stage === 'ejecting' ? 'ejecting' : null
  return want ? (dry.slots.find((s) => s.state === want) ?? null) : null
}
