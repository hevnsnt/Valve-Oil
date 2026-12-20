import { describe, expect, it } from 'vitest'
import type { PrinterState } from './printer'
import { misreadGcodeNumber } from '../components/control/gcode'
import { boxCommands, deriveBox, type BoxState } from './box-model'
import { BOX_DRY_STAGES, boxDry, boxDryCurrentSlot, boxDryView, type BoxDryStage } from './box-dry'

type Status = PrinterState['status']

/** vo_box_dry as box_dry.py's get_status reports it, idle on a printer with two Boxes that can dry. */
const IDLE = { boxes: 2, state: 'idle', box: null, slots: [], temperature: null, max_hours: null, started: null, elapsed: null, humidity: null, humidity_start: null, ended: null, error: null }

const slots = (state: string, ...more: [number, string][]) => [
  { slot: 0, label: '1A', filament: 'QIDI PLA Rapido', state },
  { slot: 2, label: '1C', filament: null, state: 'waiting' },
  ...more.map(([slot, s]) => ({ slot, label: `1${'ABCD'[slot]}`, filament: null, state: s })),
]

// Each state as Klipper reports it for Box 1, with 1A and 1C holding filament.
const PLANNED = { box: 1, temperature: 50, max_hours: 8 }
const STATUS: Record<Exclude<BoxDryStage, 'idle'>, Record<string, unknown>> = {
  confirm: { ...IDLE, ...PLANNED, state: 'confirm', slots: slots('waiting') },
  unloading: { ...IDLE, ...PLANNED, state: 'unloading', slots: slots('unloading') },
  ejecting: { ...IDLE, ...PLANNED, state: 'ejecting', slots: [{ slot: 0, label: '1A', filament: 'QIDI PLA Rapido', state: 'ejected' }, { slot: 2, label: '1C', filament: null, state: 'ejecting' }] },
  secure: { ...IDLE, ...PLANNED, state: 'secure', slots: slots('ejected').map((s) => ({ ...s, state: 'ejected' })) },
  drying: { ...IDLE, ...PLANNED, state: 'drying', slots: slots('ejected').map((s) => ({ ...s, state: 'ejected' })), started: 1_766_000_000, elapsed: 4_500, humidity: 31.4, humidity_start: 44.0 },
  done: { ...IDLE, ...PLANNED, state: 'done', slots: [{ slot: 0, label: '1A', filament: 'QIDI PLA Rapido', state: 'fed' }, { slot: 2, label: '1C', filament: null, state: 'ejected' }], started: 1_766_000_000, elapsed: 9_000, humidity: 22.5, humidity_start: 44.0, ended: 'humidity' },
  error: { ...IDLE, box: 1, state: 'error', slots: [{ slot: 0, label: '1A', filament: null, state: 'ejected' }, { slot: 2, label: '1C', filament: null, state: 'failed' }], error: "1C didn't eject (timeout), so Box 1's dry stopped and it doesn't heat." },
}

/** The Box as the UI derives it: two Boxes, Klipper ready and idle, filament at 1A's and 1C's inlets. */
function box({ dry, status = {}, klippy = 'ready' }: { dry?: Record<string, unknown>; status?: Status; klippy?: PrinterState['klippy'] } = {}): BoxState {
  const printer: PrinterState = {
    conn: 'open',
    connLost: false,
    wasOpen: true,
    klippy,
    klippyMessage: '',
    objects: [],
    status: {
      multi_color_controller: {},
      save_variables: { variables: { box_count: 2, enable_box: 1, slot_sync: 'slot-1' } },
      print_stats: { state: 'standby' },
      'box_stepper slot0': { runout_button: 0 },
      'box_stepper slot2': { runout_button: 0 },
      ...(dry ? { vo_box_dry: dry } : {}),
      ...status,
    },
    temps: {},
    console: [],
    commands: [],
    heaterSettings: {},
    settings: {},
    server: null,
    host: null,
    fileRevs: {},
    historyRev: 0,
  }
  return deriveBox(printer, { database: null, databaseError: false })
}

describe('vo_box_dry status', () => {
  it('is null on a printer without it', () => {
    expect(boxDry({})).toBeNull()
    expect(box().dry).toBeNull()
  })

  it('reads idle with how many Boxes can dry', () => {
    expect(boxDry({ vo_box_dry: IDLE })).toEqual({ boxes: 2, stage: 'idle', box: null, slots: [], temperature: null, maxHours: null, started: null, elapsed: null, humidity: null, humidityStart: null, ended: null, error: null })
    expect(boxDry({ vo_box_dry: { ...IDLE, boxes: 0 } })?.boxes).toBe(0)
  })

  it('reads every state', () => {
    for (const stage of BOX_DRY_STAGES) {
      const raw = stage === 'idle' ? IDLE : STATUS[stage]
      expect(boxDry({ vo_box_dry: raw })?.stage).toBe(stage)
    }
  })

  it('reads the plan in confirm, and a confirm with no drying temperature', () => {
    expect(boxDry({ vo_box_dry: STATUS.confirm })).toMatchObject({
      box: 1,
      temperature: 50,
      maxHours: 8,
      slots: [
        { slot: 0, label: '1A', filament: 'QIDI PLA Rapido', state: 'waiting' },
        { slot: 2, label: '1C', filament: null, state: 'waiting' },
      ],
    })
    expect(boxDry({ vo_box_dry: { ...STATUS.confirm, temperature: null, max_hours: null } })).toMatchObject({ temperature: null, maxHours: null })
  })

  it('reads each slot while it unloads and ejects, and the slot under way', () => {
    const unloading = boxDry({ vo_box_dry: STATUS.unloading })!
    expect(boxDryCurrentSlot(unloading)?.label).toBe('1A')
    const ejecting = boxDry({ vo_box_dry: STATUS.ejecting })!
    expect(ejecting.slots.map((s) => s.state)).toEqual(['ejected', 'ejecting'])
    expect(boxDryCurrentSlot(ejecting)?.label).toBe('1C')
    expect(boxDryCurrentSlot(boxDry({ vo_box_dry: STATUS.secure })!)).toBeNull()
  })

  it('reads the drying values', () => {
    expect(boxDry({ vo_box_dry: STATUS.drying })).toMatchObject({ stage: 'drying', temperature: 50, maxHours: 8, started: 1_766_000_000, elapsed: 4_500, humidity: 31.4, humidityStart: 44, ended: null })
  })

  it('reads why drying ended, and each slot fed back', () => {
    expect(boxDry({ vo_box_dry: STATUS.done })).toMatchObject({ stage: 'done', elapsed: 9_000, humidity: 22.5, humidityStart: 44, ended: 'humidity' })
    expect(boxDry({ vo_box_dry: STATUS.done })?.slots.map((s) => s.state)).toEqual(['fed', 'ejected'])
    for (const ended of ['humidity', 'time', 'heater']) expect(boxDry({ vo_box_dry: { ...STATUS.done, ended } })?.ended).toBe(ended)
  })

  it('reads the reason in error', () => {
    expect(boxDry({ vo_box_dry: STATUS.error })).toMatchObject({ stage: 'error', error: "1C didn't eject (timeout), so Box 1's dry stopped and it doesn't heat." })
  })

  it("reads what it doesn't know safely", () => {
    expect(boxDry({ vo_box_dry: { state: 'warming', boxes: 'two', ended: 'boredom', slots: [{ slot: 'x' }, null, { slot: 1, label: '1B', state: 'tumbling' }] } })).toEqual({
      boxes: 0,
      stage: 'idle',
      box: null,
      slots: [{ slot: 1, label: '1B', filament: null, state: 'waiting' }],
      temperature: null,
      maxHours: null,
      started: null,
      elapsed: null,
      humidity: null,
      humidityStart: null,
      ended: null,
      error: null,
    })
  })
})

describe('what each Box shows', () => {
  const HIDDEN = { button: false, strip: null, cancel: false, dismiss: false }

  it('shows nothing without vo_box_dry or with no Box that can dry', () => {
    expect(boxDryView(box(), 1)).toEqual(HIDDEN)
    expect(boxDryView(box({ dry: { ...IDLE, boxes: 0 } }), 1)).toEqual(HIDDEN)
  })

  it('offers Dry filament on each Box that can dry while idle', () => {
    const b = box({ dry: { ...IDLE, boxes: 1 } })
    expect(boxDryView(b, 1)).toEqual({ ...HIDDEN, button: true })
    expect(boxDryView(b, 2)).toEqual(HIDDEN)
  })

  it('hides Dry filament during a print, while Klipper or the Box is busy, and on a Box with no filament', () => {
    expect(boxDryView(box({ dry: IDLE }), 1)).toEqual({ ...HIDDEN, button: true })
    expect(boxDryView(box({ dry: IDLE, status: { print_stats: { state: 'printing' } } }), 1)).toEqual(HIDDEN)
    expect(boxDryView(box({ dry: IDLE, status: { print_stats: { state: 'paused' } } }), 1)).toEqual(HIDDEN)
    expect(boxDryView(box({ dry: IDLE, klippy: 'startup' }), 1)).toEqual(HIDDEN)
    expect(boxDryView(box({ dry: IDLE, status: { box_extras: { box_button_state: 1 } } }), 1)).toEqual(HIDDEN)
    // Box 2's slots, 2A to 2D, hold no filament.
    expect(boxDryView(box({ dry: IDLE }), 2)).toEqual(HIDDEN)
  })

  it('shows the strip in the drying Box only, with Cancel while under way', () => {
    for (const stage of ['confirm', 'unloading', 'ejecting', 'secure', 'drying'] as const) {
      const b = box({ dry: STATUS[stage] })
      expect(boxDryView(b, 1)).toEqual({ ...HIDDEN, strip: stage, cancel: true })
      // No Dry filament on the other Box while one dries.
      expect(boxDryView(b, 2)).toEqual(HIDDEN)
    }
  })

  it('shows the end with Dismiss', () => {
    for (const stage of ['done', 'error'] as const) {
      const b = box({ dry: STATUS[stage] })
      expect(boxDryView(b, 1)).toEqual({ ...HIDDEN, strip: stage, dismiss: true })
      expect(boxDryView(b, 2)).toEqual(HIDDEN)
    }
  })

  it('shows a Box 2 dry in Box 2', () => {
    const b = box({ dry: { ...STATUS.drying, box: 2 } })
    expect(boxDryView(b, 1)).toEqual(HIDDEN)
    expect(boxDryView(b, 2).strip).toBe('drying')
  })
})

describe('the commands', () => {
  it('asks, cancels, and dismisses', () => {
    expect(boxCommands.dry(1)).toBe('VO_BOX_DRY BOX=1')
    expect(boxCommands.dry(2)).toBe('VO_BOX_DRY BOX=2')
    expect(misreadGcodeNumber(boxCommands.dry(2))).toBeNull()
    expect(boxCommands.dryCancel()).toBe('VO_BOX_DRY_CANCEL')
    expect(boxCommands.dryDismiss()).toBe('VO_BOX_DRY_DONE')
  })
})
