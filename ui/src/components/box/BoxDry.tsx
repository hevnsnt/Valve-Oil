// Drying a Box's filament (vo_box_dry) in its section of the Box card: Dry filament beside Heat, and while a dry runs a
// strip under the Box's line that follows it. Every step after asking happens on the printer's touchscreen, so the
// strip says what the printer is doing or waits for, and offers only Cancel, or Dismiss once the dry has ended.
import { useState } from 'react'
import { Check, CircleAlert, CircleCheck, LoaderCircle, MonitorSmartphone, Wind, X } from 'lucide-react'
import { boxCommands, type BoxState } from '../../state/box'
import { boxDryCurrentSlot, boxDryView, type BoxDry, type BoxDrySlot } from '../../state/box-dry'
import { listAnd } from '../../state/box-model'
import { useKlippyReady } from '../../state/printer'
import { fmtDuration } from '../../lib/format'
import { t, type MessageKey } from '../../i18n'
import { send } from '../control/common'

/** Hours as the printer gives them, to one decimal: 12, 7.5. */
const hours = (h: number) => String(Math.round(h * 10) / 10)

/** Dry filament, beside a Box's Heat while no dry runs. It only asks; the touchscreen confirms. */
export function BoxDryButton({ box, unit }: { box: BoxState; unit: number }) {
  const [pending, setPending] = useState(false)
  if (!boxDryView(box, unit).button) return null
  const ask = async () => {
    setPending(true)
    await send(boxCommands.dry(unit))
    setPending(false)
  }
  return (
    <button className="btn btn-sm shrink-0" disabled={pending} title={t('box.dry.button_title')} onClick={ask}>
      <Wind size={14} /> {t('box.dry.button')}
    </button>
  )
}

/** The dry under way in this Box, or its end, with Cancel or Dismiss. Nothing for any other Box. */
export function BoxDryStrip({ box, unit }: { box: BoxState; unit: number }) {
  const ready = useKlippyReady()
  const [pending, setPending] = useState(false)
  const view = boxDryView(box, unit)
  const dry = box.dry
  if (!view.strip || !dry) return null
  const run = async (gcode: string) => {
    setPending(true)
    await send(gcode)
    setPending(false)
  }
  const bad = view.strip === 'error'
  const good = view.strip === 'done'
  const edge = bad ? 'var(--crimson)' : good ? 'color-mix(in srgb, var(--green) 45%, transparent)' : 'color-mix(in srgb, var(--accent) 50%, transparent)'
  return (
    <div role="status" className={`rounded-[14px] px-3.5 py-2.5 ${bad ? 'tone-bad' : good ? 'tone-good' : 'tone-accent'}`} style={{ boxShadow: `inset 0 0 0 1px ${edge}` }}>
      <div className="flex items-start gap-2.5">
        <StripIcon dry={dry} />
        <div className="min-w-0 flex-1">
          <div className="section-label">{t('box.dry.label')}</div>
          <div className="font-bold text-ink">{boxDryHeadline(dry)}</div>
          <Details dry={dry} />
          {(view.cancel || view.dismiss) && (
            <div className="mt-2 flex flex-wrap gap-2">
              {view.cancel && (
                <button className="btn btn-sm" disabled={!ready || pending} onClick={() => run(boxCommands.dryCancel())}>
                  <X size={13} /> {t('common.cancel')}
                </button>
              )}
              {view.dismiss && (
                <button className="btn btn-sm" disabled={!ready || pending} onClick={() => run(boxCommands.dryDismiss())}>
                  {t('common.dismiss')}
                </button>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

function StripIcon({ dry }: { dry: BoxDry }) {
  const cls = 'mt-0.5 flex-none'
  switch (dry.stage) {
    case 'unloading':
    case 'ejecting':
      return <LoaderCircle size={17} className={`spin ${cls} text-accent-ink`} />
    case 'drying':
      return <Wind size={17} className={`${cls} text-accent-ink`} />
    case 'done':
      return <CircleCheck size={17} className={`${cls} text-good`} />
    case 'error':
      return <CircleAlert size={17} className={`${cls} text-bad`} />
    default:
      return <MonitorSmartphone size={17} className={`${cls} text-accent-ink`} />
  }
}

/** The strip's first line: what the printer does now, or waits for on its screen. */
export function boxDryHeadline(dry: BoxDry): string {
  const current = boxDryCurrentSlot(dry)
  switch (dry.stage) {
    case 'confirm':
      return t('box.dry.confirm')
    case 'unloading':
      return current ? t('box.dry.unloading', { slot: current.label }) : t('box.dry.unloading_any')
    case 'ejecting':
      return current ? t('box.dry.ejecting', { slot: current.label }) : t('box.dry.ejecting_any')
    case 'secure':
      return t('box.dry.secure')
    case 'drying':
      return dry.temperature != null ? t('box.dry.drying', { temp: Math.round(dry.temperature) }) : t('box.dry.drying_any')
    case 'done':
      return dry.ended ? t(`box.dry.ended.${dry.ended}` as MessageKey) : t('box.dry.finished')
    default:
      return t('box.dry.stopped')
  }
}

/** The humidity now and where it started, as far as the printer knows them. */
function humidityText(dry: BoxDry): string | null {
  if (dry.humidity == null) return null
  return dry.humidityStart != null ? t('box.dry.humidity_from', { now: dry.humidity, start: dry.humidityStart }) : t('box.dry.humidity', { now: dry.humidity })
}

function Details({ dry }: { dry: BoxDry }) {
  switch (dry.stage) {
    case 'confirm': {
      if (dry.temperature == null) return <div className="text-ink-2">{t('box.dry.plan_no_temp')}</div>
      if (!dry.slots.length || dry.maxHours == null) return null
      const slots = listAnd(dry.slots.map((s) => s.label))
      return <div className="text-ink-2">{t('box.dry.plan', { slots, temp: Math.round(dry.temperature), hours: hours(dry.maxHours) })}</div>
    }
    case 'unloading':
    case 'ejecting':
      return <Slots slots={dry.slots} />
    case 'drying': {
      const dried = dry.elapsed != null ? t('box.dry.dried', { time: fmtDuration(dry.elapsed) }) : null
      const cap = dry.maxHours != null ? t('box.dry.cap', { hours: hours(dry.maxHours) }) : null
      const facts = [dried, humidityText(dry), cap].filter((f): f is string => f != null)
      return (
        <div className="num mt-0.5 flex flex-wrap gap-x-3 gap-y-0.5 text-[12.5px] font-semibold text-ink-2">
          {facts.map((f) => (
            <span key={f}>{f}</span>
          ))}
        </div>
      )
    }
    case 'done': {
      const time = fmtDuration(dry.elapsed)
      const { humidity: end, humidityStart: start } = dry
      const summary = dry.elapsed == null ? null : end != null && start != null ? t('box.dry.summary', { time, start, end }) : t('box.dry.summary_time', { time })
      return (
        <>
          {summary && <div className="num text-ink-2">{summary}</div>}
          {dry.slots.length > 0 && <div className="mt-1 text-ink-2">{t('box.dry.feed')}</div>}
          <Slots slots={dry.slots} feeding />
        </>
      )
    }
    case 'error':
      return (
        <>
          {dry.error && <div className="text-ink-2">{dry.error}</div>}
          <Slots slots={dry.slots} />
        </>
      )
    default:
      return null
  }
}

const SLOT_TONE: Record<BoxDrySlot['state'], string> = {
  waiting: 'tone-muted',
  unloading: 'tone-accent',
  ejecting: 'tone-accent',
  ejected: 'tone-muted',
  failed: 'tone-bad',
  fed: 'tone-good',
}

/** Each slot the dry takes out, with what has happened to it. Once it has dried, only a slot fed back is ticked. */
function Slots({ slots, feeding = false }: { slots: BoxDrySlot[]; feeding?: boolean }) {
  if (!slots.length) return null
  return (
    <ul className="mt-1.5 flex list-none flex-wrap gap-1.5 p-0">
      {slots.map((s) => {
        const moving = s.state === 'unloading' || s.state === 'ejecting'
        const ticked = s.state === 'fed' || (s.state === 'ejected' && !feeding)
        return (
          <li key={s.slot} className={`pill pill-xs gap-1! ${SLOT_TONE[s.state]}`} title={s.filament ?? undefined}>
            {moving && <LoaderCircle size={11} className="spin" />}
            {ticked && <Check size={11} />}
            {s.state === 'failed' && <X size={11} />}
            <span className="font-bold">{s.label}</span>
            <span>{t(`box.dry.slot.${s.state}` as MessageKey)}</span>
          </li>
        )
      })}
    </ul>
  )
}
