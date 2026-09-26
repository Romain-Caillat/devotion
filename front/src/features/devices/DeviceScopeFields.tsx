import { useMemo } from 'react'
import type { DeviceAction, NewDeviceInput } from '@/lib/api'
import { parseDashboardLayout, type Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

/** What a restricted device may see and do. */
export interface DeviceScope {
  dashboards: Set<string>
  databases: Set<string>
  actions: Set<DeviceAction>
}

export const EMPTY_SCOPE: DeviceScope = {
  dashboards: new Set(),
  databases: new Set(),
  actions: new Set(),
}

/** A restricted device must be given something to show. */
export function scopeIsSet(scope: DeviceScope): boolean {
  return scope.dashboards.size > 0 || scope.databases.size > 0
}

export function scopeInput(
  scope: DeviceScope,
): Pick<NewDeviceInput, 'allowedDashboards' | 'allowedDatabases' | 'allowedActions'> {
  return {
    allowedDashboards: [...scope.dashboards],
    allowedDatabases: [...scope.databases],
    allowedActions: scope.databases.size > 0 ? [...scope.actions] : [],
  }
}

const ACTIONS: { value: DeviceAction; label: string }[] = [
  { value: 'create_entry', label: 'Add entries to its databases' },
  { value: 'update_entry', label: 'Edit entries of its databases' },
]

function toggled<T>(set: Set<T>, value: T): Set<T> {
  const next = new Set(set)
  if (next.has(value)) next.delete(value)
  else next.add(value)
  return next
}

/**
 * access/register-devices — the dashboards, databases and actions a
 * restricted device gets. Used when adding a device and when approving
 * a new device's sign-in request (access/sign-in-without-password).
 */
export function DeviceScopeFields({
  pages,
  value,
  onChange,
}: {
  pages: Block[]
  value: DeviceScope
  onChange: (next: DeviceScope) => void
}) {
  const allDashboards = useMemo(() => pages.filter((p) => p.type === 'dashboard'), [pages])
  const allDatabases = useMemo(() => pages.filter((p) => p.type === 'collection'), [pages])

  const toggleDashboard = (dashboard: Block) => {
    const dashboards = toggled(value.dashboards, dashboard.id)
    let databases = value.databases
    if (dashboards.has(dashboard.id)) {
      // A dashboard's widgets read their databases: allow those too, or
      // the wall would show them as missing. They stay visible (and
      // removable) in the list below.
      const known = new Set(allDatabases.map((d) => d.id))
      const sources = parseDashboardLayout(dashboard.properties)
        .map((w) => w.dataSourceId)
        .filter((id): id is string => id !== null && known.has(id))
      if (sources.length > 0) databases = new Set([...databases, ...sources])
    }
    onChange({ ...value, dashboards, databases })
  }

  return (
    <div className="flex max-h-64 flex-col gap-3 overflow-y-auto">
      <PickList
        legend="Dashboards"
        empty="No dashboards yet."
        items={allDashboards}
        selected={value.dashboards}
        onToggle={toggleDashboard}
      />
      <PickList
        legend="Databases"
        empty="No databases yet."
        items={allDatabases}
        selected={value.databases}
        onToggle={(b) => onChange({ ...value, databases: toggled(value.databases, b.id) })}
      />
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 font-medium">Allowed actions</legend>
        <p className="text-xs text-muted-foreground">Viewing is always allowed.</p>
        {ACTIONS.map((a) => (
          <label key={a.value} className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={value.actions.has(a.value)}
              disabled={value.databases.size === 0}
              onChange={() => onChange({ ...value, actions: toggled(value.actions, a.value) })}
            />
            <span>{a.label}</span>
          </label>
        ))}
      </fieldset>
    </div>
  )
}

function PickList({
  legend,
  empty,
  items,
  selected,
  onToggle,
}: {
  legend: string
  empty: string
  items: Block[]
  selected: Set<string>
  onToggle: (b: Block) => void
}) {
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 font-medium">{legend}</legend>
      {items.length === 0 && <p className="text-xs text-muted-foreground">{empty}</p>}
      {items.map((b) => (
        <label key={b.id} className="flex items-center gap-2">
          <input type="checkbox" checked={selected.has(b.id)} onChange={() => onToggle(b)} />
          <span className="truncate">{blockTitle(b, 'Untitled')}</span>
        </label>
      ))}
    </fieldset>
  )
}
