import { useCallback, useEffect, useId, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatCurrency, formatNumber } from '@/lib/format'
import {
  getHouseholdSpending,
  getMySpending,
  microsToEuros,
  setSpendingCap,
  type HouseholdSpending,
  type MySpending,
} from '@/lib/llm'

const money = (micros: number) => formatCurrency(microsToEuros(micros))

/**
 * intelligence/cap-model-spending — what the household's paid models
 * cost this month. Everyone sees their own share and whether the cap is
 * reached; the owner also sees the total against the cap, each person's
 * share, and sets the cap.
 */
export function SpendingSection({ isOwner }: { isOwner: boolean }) {
  const { t } = useTranslation('assistant')
  const [mine, setMine] = useState<MySpending | null>(null)
  const [household, setHousehold] = useState<HouseholdSpending | null>(null)

  const load = useCallback(() => {
    getMySpending()
      .then(setMine)
      .catch(() => setMine(null))
    if (isOwner) {
      getHouseholdSpending()
        .then(setHousehold)
        .catch(() => setHousehold(null))
    }
  }, [isOwner])

  useEffect(load, [load])

  if (!mine) return null
  const capReached = household?.capReached ?? mine.capReached

  return (
    <section className="flex flex-col gap-2 text-sm" aria-labelledby="assistant-spending-title">
      <h4 id="assistant-spending-title" className="font-medium">
        {t('spending.title')}
      </h4>
      {household ? (
        <p>{t('spending.household', { total: money(household.monthTotalMicros), cap: money(household.capMicros) })}</p>
      ) : null}
      <p className={household ? 'text-muted-foreground' : undefined}>
        {t('spending.mine', { total: money(mine.monthTotalMicros) })}
      </p>
      {capReached && (
        <p role="alert" className="text-destructive">
          {isOwner ? t('spending.reachedOwner') : t('spending.reached')}
        </p>
      )}
      {household && household.byPerson.length > 0 && (
        <ul className="flex flex-col gap-0.5 text-muted-foreground" aria-label={t('spending.byPerson')}>
          {household.byPerson.map((p) => (
            <li key={p.userId ?? 'removed'}>
              {t('spending.person', { who: p.email ?? t('spending.removedMember'), total: money(p.monthTotalMicros) })}
            </li>
          ))}
        </ul>
      )}
      {household && household.monthCacheReadTokens > 0 && household.monthInputTokens > 0 && (
        <p className="text-xs text-muted-foreground">
          {t('spending.cacheShare', {
            share: formatNumber(household.monthCacheReadTokens / household.monthInputTokens, {
              style: 'percent',
              maximumFractionDigits: 0,
            }),
          })}
        </p>
      )}
      {household && household.unreportedCalls > 0 && (
        <p className="text-xs text-muted-foreground">{t('spending.unreported', { count: household.unreportedCalls })}</p>
      )}
      {household && (
        <CapForm
          capMicros={household.capMicros}
          onSaved={(next) => {
            setHousehold(next)
            load()
          }}
        />
      )}
      <p className="text-xs text-muted-foreground">{t('spending.hint')}</p>
    </section>
  )
}

function CapForm({ capMicros, onSaved }: { capMicros: number; onSaved: (next: HouseholdSpending) => void }) {
  const { t } = useTranslation('assistant')
  const id = useId()
  const [value, setValue] = useState(() => String(microsToEuros(capMicros)))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    const typed = value.trim().replace(',', '.')
    if (!/^\d+(\.\d{1,2})?$/.test(typed)) {
      setError(t('spending.capInvalid'))
      return
    }
    setBusy(true)
    setError(null)
    try {
      const next = await setSpendingCap(Number(typed))
      toast.success(t('spending.capSaved', { cap: money(next.capMicros) }))
      onSaved(next)
    } catch (err) {
      setError(apiErrorMessage(err, 'assistant') ?? t('spending.capFailed'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form className="flex flex-col gap-1" onSubmit={submit} noValidate>
      <label htmlFor={id} className="font-medium">
        {t('spending.cap')}
      </label>
      <div className="flex items-center gap-2">
        <Input
          id={id}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          inputMode="decimal"
          className="w-32"
          aria-describedby={error ? `${id}-error` : undefined}
        />
        <Button type="submit" size="sm" disabled={busy}>
          {t('spending.capSave')}
        </Button>
      </div>
      {error && (
        <p id={`${id}-error`} role="alert" className="text-destructive">
          {error}
        </p>
      )}
    </form>
  )
}
