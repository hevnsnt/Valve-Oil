// @vitest-environment happy-dom
import { createElement } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { button, click, render } from '../../test/dom'
import type { PrinterState } from '../../state/printer'

const sent = vi.hoisted(() => [] as string[])
const klippy = vi.hoisted(() => ({ ready: true }))
vi.mock('../control/common', () => ({ send: async (gcode: string) => void sent.push(gcode) }))
vi.mock('../../state/printer', () => ({ useKlippyReady: () => klippy.ready }))
vi.mock('../../state/box', async () => await vi.importActual<typeof import('../../state/box-model')>('../../state/box-model'))

import { deriveBox, type BoxState } from '../../state/box-model'
import { BoxDryButton, BoxDryStrip } from './BoxDry'

const IDLE = { boxes: 2, state: 'idle', box: null, slots: [], temperature: null, max_hours: null, started: null, elapsed: null, humidity: null, humidity_start: null, ended: null, error: null }
const A = { slot: 0, label: '1A', filament: 'QIDI PLA Rapido' }
const C = { slot: 2, label: '1C', filament: null }

function box(dry: Record<string, unknown>, printState = 'standby'): BoxState {
  const printer = {
    conn: 'open', klippy: 'ready', objects: [], console: [], commands: [],
    status: {
      multi_color_controller: {},
      save_variables: { variables: { box_count: 2, enable_box: 1, slot_sync: 'slot-1' } },
      print_stats: { state: printState },
      'box_stepper slot0': { runout_button: 0 },
      'box_stepper slot2': { runout_button: 0 },
      vo_box_dry: dry,
    },
  } as unknown as PrinterState
  return deriveBox(printer, { database: null, databaseError: false })
}

const strip = (dry: Record<string, unknown>, unit = 1) => render(createElement(BoxDryStrip, { box: box(dry), unit })).container
const text = (el: HTMLElement) => el.textContent?.replace(/\s+/g, ' ').trim() ?? ''
/** Each slot's pill: its label and state. */
const pills = (el: HTMLElement) => [...el.querySelectorAll('li')].map((li) => [...li.querySelectorAll('span')].map((s) => s.textContent).join(' '))

beforeEach(() => {
  sent.length = 0
  klippy.ready = true
})

describe('Dry filament', () => {
  it('asks the printer for the Box it sits on', async () => {
    const { container } = render(createElement(BoxDryButton, { box: box(IDLE), unit: 1 }))
    const b = button(container, 'Dry filament')!
    expect(b.disabled).toBe(false)
    await click(b)
    expect(sent).toEqual(['VO_BOX_DRY BOX=1'])
  })

  it('is gone during a print, while a dry runs, and without vo_box_dry', () => {
    expect(render(createElement(BoxDryButton, { box: box(IDLE, 'printing'), unit: 1 })).container.textContent).toBe('')
    expect(render(createElement(BoxDryButton, { box: box({ ...IDLE, state: 'drying', box: 1 }), unit: 2 })).container.textContent).toBe('')
    expect(render(createElement(BoxDryButton, { box: box({ ...IDLE, boxes: 0 }), unit: 1 })).container.textContent).toBe('')
  })
})

describe('the strip', () => {
  it('shows nothing while idle or in another Box', () => {
    expect(strip(IDLE).textContent).toBe('')
    expect(strip({ ...IDLE, state: 'drying', box: 1 }, 2).textContent).toBe('')
  })

  it('waits for the confirm on the printer, with the plan and Cancel', async () => {
    const c = strip({ ...IDLE, state: 'confirm', box: 1, temperature: 50, max_hours: 8, slots: [{ ...A, state: 'waiting' }, { ...C, state: 'waiting' }] })
    expect(text(c)).toContain("Confirm on the printer's screen")
    expect(text(c)).toContain('Takes out 1A and 1C, then dries at 50 °C for up to 8 h.')
    expect(button(c, 'Dismiss')).toBeUndefined()
    await click(button(c, 'Cancel')!)
    expect(sent).toEqual(['VO_BOX_DRY_CANCEL'])
  })

  it('says a confirm with no drying temperature will be refused', () => {
    const c = strip({ ...IDLE, state: 'confirm', box: 1, slots: [{ ...A, state: 'waiting' }] })
    expect(text(c)).toContain('so the printer will refuse it')
  })

  it('follows each slot while unloading and ejecting', () => {
    expect(text(strip({ ...IDLE, state: 'unloading', box: 1, slots: [{ ...A, state: 'unloading' }, { ...C, state: 'waiting' }] }))).toContain('Unloading 1A from the toolhead')
    const c = strip({ ...IDLE, state: 'ejecting', box: 1, slots: [{ ...A, state: 'ejected' }, { ...C, state: 'ejecting' }] })
    expect(text(c)).toContain('Ejecting 1C')
    expect(pills(c)).toEqual(['1A Ejected', '1C Ejecting'])
    expect(button(c, 'Cancel')).toBeDefined()
  })

  it('asks for the filament ends to be secured on the printer', () => {
    const c = strip({ ...IDLE, state: 'secure', box: 1, slots: [{ ...A, state: 'ejected' }] })
    expect(text(c)).toContain("Secure each filament end, then confirm on the printer's screen")
    expect(button(c, 'Cancel')).toBeDefined()
  })

  it('shows the temperature, time dried, humidity, and cap while drying, with Cancel', async () => {
    const c = strip({ ...IDLE, state: 'drying', box: 1, temperature: 50, max_hours: 7.5, started: 1_766_000_000, elapsed: 3_900, humidity: 31.4, humidity_start: 44, slots: [{ ...A, state: 'ejected' }] })
    expect(text(c)).toContain('Drying at 50 °C')
    expect(text(c)).toContain('1 h 05 m dried')
    expect(text(c)).toContain('Humidity 31.4%, from 44%')
    expect(text(c)).toContain('Up to 7.5 h')
    expect(c.querySelectorAll('li')).toHaveLength(0)
    await click(button(c, 'Cancel')!)
    expect(sent).toEqual(['VO_BOX_DRY_CANCEL'])
  })

  it('says why drying ended, how long, the humidity, and the slots to feed back, with Dismiss', async () => {
    const c = strip({ ...IDLE, state: 'done', box: 1, temperature: 50, max_hours: 8, elapsed: 9_000, humidity: 22.5, humidity_start: 44, ended: 'humidity', slots: [{ ...A, state: 'fed' }, { ...C, state: 'ejected' }] })
    expect(text(c)).toContain('Drying finished because the filament stopped giving off moisture')
    expect(text(c)).toContain('Dried 2 h 30 m, humidity 44% to 22.5%')
    expect(text(c)).toContain('Push each filament back into its slot.')
    expect(pills(c)).toEqual(['1A Back in', '1C Ejected'])
    expect(button(c, 'Cancel')).toBeUndefined()
    await click(button(c, 'Dismiss')!)
    expect(sent).toEqual(['VO_BOX_DRY_DONE'])
  })

  it('names each other ending', () => {
    expect(text(strip({ ...IDLE, state: 'done', box: 1, ended: 'time', elapsed: 28_800 }))).toContain('Drying finished at its time limit')
    expect(text(strip({ ...IDLE, state: 'done', box: 1, ended: 'heater', elapsed: 600 }))).toContain('Drying stopped because the Box heater was turned off')
  })

  it("shows the printer's reason in error, with Dismiss", async () => {
    const error = "1C didn't eject (timeout), so Box 1's dry stopped and it doesn't heat."
    const c = strip({ ...IDLE, state: 'error', box: 1, error, slots: [{ ...A, state: 'ejected' }, { ...C, state: 'failed' }] })
    expect(text(c)).toContain('Drying stopped')
    expect(text(c)).toContain(error)
    expect(button(c, 'Cancel')).toBeUndefined()
    await click(button(c, 'Dismiss')!)
    expect(sent).toEqual(['VO_BOX_DRY_DONE'])
  })

  it('holds its buttons until Klipper is ready', () => {
    klippy.ready = false
    expect(button(strip({ ...IDLE, state: 'drying', box: 1 }), 'Cancel')?.disabled).toBe(true)
  })
})
