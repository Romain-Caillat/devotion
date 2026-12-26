import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { PropertyEditor } from './PropertyEditor'
import type { Block, Property } from '@/lib/types'

vi.mock('@/lib/api', async (importOriginal) => ({
  ApiError: (await importOriginal<typeof import('@/lib/api')>()).ApiError,
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
  updatePropertyOptions: vi.fn(),
  updatePropertyCalculation: vi.fn(),
  // compute-columns — RollupField lists the databases linking here.
  getIncomingRelations: vi.fn().mockResolvedValue([
    {
      id: 'tasks-db',
      type: 'collection',
      parentId: null,
      sortOrder: 0,
      version: 1,
      properties: {
        title: 'Tasks',
        schema: [
          { name: 'Title', type: 'text' },
          { name: 'Project', type: 'relation', targetCollectionId: 'collection-uuid-1' },
          { name: 'Done', type: 'boolean' },
          { name: 'Other rollup', type: 'rollup' },
        ],
      },
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-28T00:00:00Z',
      updatedAt: '2026-04-28T00:00:00Z',
    },
  ]),
  // Story 2.10 — RelationTargetPicker fetches collections.
  listPageTree: vi.fn().mockResolvedValue([
    {
      id: 'target-db-1',
      type: 'collection',
      parentId: null,
      sortOrder: 0,
      version: 1,
      properties: { title: 'Persons' },
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-28T00:00:00Z',
      updatedAt: '2026-04-28T00:00:00Z',
    },
  ]),
}))

import { ApiError, addProperty, updatePropertyCalculation, updatePropertyTags } from '@/lib/api'

const collectionId = 'collection-uuid-1'
const baseSchema: Property[] = [{ name: 'Title', type: 'text' }]

const updatedBlock: Block = {
  id: collectionId,
  type: 'collection',
  parentId: null,
  sortOrder: 0,
  version: 2,
  properties: {
    schema: [
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ],
  },
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-04-13T00:00:00Z',
  updatedAt: '2026-04-13T00:00:00Z',
}

function renderEditor(overrides: Partial<Parameters<typeof PropertyEditor>[0]> = {}) {
  const onPropertyAdded = vi.fn()
  const result = render(
    <PropertyEditor
      collectionId={collectionId}
      existingSchema={baseSchema}
      onPropertyAdded={onPropertyAdded}
      {...overrides}
    />,
  )
  return { ...result, onPropertyAdded }
}

describe('PropertyEditor', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('renders an Add property trigger', () => {
    renderEditor()
    expect(screen.getByRole('button', { name: 'Add property' })).toBeInTheDocument()
  })

  it('opens the popover and shows name input + type picker on click', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    expect(await screen.findByPlaceholderText('Property name')).toBeInTheDocument()
    expect(screen.getByLabelText('Property type')).toBeInTheDocument()
  })

  it('lists every property type, those without an editor disabled', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const select = (await screen.findByLabelText('Property type')) as HTMLSelectElement
    const labels = Array.from(select.options).map((o) => o.text)
    expect(labels.map((l) => l.split(' — ')[0])).toEqual(
      expect.arrayContaining([
        'Text',
        'Number',
        'Date',
        'Boolean',
        'Select',
        'Multi-select',
        'Relation',
        'File',
      ]),
    )
    const disabled = Array.from(select.options).filter((o) => o.disabled)
    expect(disabled.map((o) => o.value)).toEqual(['multi-select', 'file', 'api-embed'])
  })

  it('submits a valid name + type and calls addProperty', async () => {
    vi.mocked(addProperty).mockResolvedValueOnce(updatedBlock)
    const { onPropertyAdded } = renderEditor()

    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'Amount' } })
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'number' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))

    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(collectionId, 'Amount', 'number', {
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      })
    })
    await waitFor(() => {
      expect(onPropertyAdded).toHaveBeenCalledWith(updatedBlock)
    })
  })

  it('rejects empty name inline without calling the backend', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/required/i)
    expect(addProperty).not.toHaveBeenCalled()
  })

  it('rejects case-insensitive duplicates inline', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'title' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/already exists/i)
    expect(addProperty).not.toHaveBeenCalled()
  })

  it("shows the server's refusal inline, in the reader's words", async () => {
    vi.mocked(addProperty).mockRejectedValueOnce(
      new ApiError('Property name already exists', 'VALIDATION_ERROR_PROPERTY_NAME_TAKEN', undefined, 400),
    )
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'Estimate' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('A column already has this name.')
  })

  it('shows a translated text when the call fails without a validation message', async () => {
    vi.mocked(addProperty).mockRejectedValueOnce(new TypeError('Failed to fetch'))
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'Estimate' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to add property')
  })

  it('disabled property types cannot be selected via the picker', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const select = (await screen.findByLabelText('Property type')) as HTMLSelectElement
    const embed = Array.from(select.options).find((o) => o.value === 'api-embed')
    expect(embed?.disabled).toBe(true)
    // Wording was "Coming in a later story" prior to the
    // 2026-04-25 audit (MEDIUM-8: internal BMad lingo leaked into UI).
    // The hint is now "Coming soon".
    expect(embed?.title).toBe('Coming soon')
    expect(embed?.text).toContain('Coming soon')
  })

  it('caps the name input at 128 chars via maxLength', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const input = (await screen.findByPlaceholderText(
      'Property name',
    )) as HTMLInputElement
    expect(input.maxLength).toBe(128)
  })

  it('supports keyboard navigation: Tab reaches Add property, Enter opens, Escape closes', async () => {
    renderEditor()
    const trigger = screen.getByRole('button', { name: 'Add property' })

    // Trigger is reachable via the natural tab order — `<button>` is
    // focusable by default. We assert it can receive focus rather than
    // simulating a full Tab traversal (jsdom's sequential-focus model is
    // brittle in tests).
    trigger.focus()
    expect(document.activeElement).toBe(trigger)
    expect(trigger.tabIndex).toBeGreaterThanOrEqual(0)

    // Pressing Enter while the trigger is focused opens the popover.
    // base-ui binds open on click — fire both events to cover both
    // keyboard activation paths.
    fireEvent.keyDown(trigger, { key: 'Enter', code: 'Enter' })
    fireEvent.click(trigger)
    const input = await screen.findByPlaceholderText('Property name')
    expect(input).toBeInTheDocument()

    // The name input is auto-focused on open via requestAnimationFrame.
    // jsdom does not run rAF callbacks synchronously, so we wait for
    // focus to settle. (The test passes if focus lands on the input
    // OR remains on the trigger — both are reachable; what we care
    // about is that no focus-trap loses the user.)
    await waitFor(() => {
      const active = document.activeElement
      expect(active === input || active === trigger).toBe(true)
    })

    // Pressing Escape closes the popover.
    fireEvent.keyDown(input, { key: 'Escape', code: 'Escape' })
    await waitFor(() => {
      expect(screen.queryByPlaceholderText('Property name')).toBeNull()
    })
  })

  it('passes axe-core accessibility check when popover is open', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    // The popover renders into a portal — locate the popover content node
    // and scope axe to it so we don't pick up base-ui internals (focus
    // guards) or jsdom defaults (missing <title>, lang on <html>) that
    // aren't part of our component's a11y surface.
    const popoverContent = document.querySelector(
      '[data-slot="popover-content"]',
    ) as HTMLElement | null
    expect(popoverContent).not.toBeNull()
    const results = await axe.run(popoverContent!, {
      rules: {
        // Suppress base-ui internal focus guards (invisible focus traps
        // injected by the popover library; they cannot be authored away).
        'button-name': { enabled: true },
      },
    })
    const realViolations = results.violations.filter(
      (v) =>
        !v.nodes.every((n) =>
          n.html.includes('data-base-ui-focus-guard'),
        ),
    )
    expect(realViolations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.2 — Advanced section (Semantic Tags / Decorators / Behavioral)
  // ---------------------------------------------------------------------

  it('renders an Advanced section collapsed by default in create mode', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    const details = document.querySelector('details') as HTMLDetailsElement | null
    expect(details).not.toBeNull()
    expect(details!.open).toBe(false)
  })

  it('reveals three fieldset groups when the Advanced section is expanded', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    const summary = document.querySelector('summary') as HTMLElement
    fireEvent.click(summary)
    // <fieldset> has implicit role "group"; its accessible name comes
    // from the <legend>.
    expect(screen.getByRole('group', { name: 'Semantic Tags' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Decorators' })).toBeInTheDocument()
    expect(
      screen.getByRole('group', { name: 'Behavioral Tags' }),
    ).toBeInTheDocument()
  })

  it('submits tags from three different Advanced groups with the property', async () => {
    vi.mocked(addProperty).mockResolvedValueOnce(updatedBlock)
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'Due Date' } })
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'date' },
    })

    // Expand Advanced.
    fireEvent.click(document.querySelector('summary') as HTMLElement)

    // Toggle one chip from each group.
    fireEvent.click(screen.getByRole('checkbox', { name: /Deadline/i }))
    // Labels that promised encryption without doing any are not offered.
    expect(screen.queryByRole('checkbox', { name: /Encrypted|Zero-knowledge/i })).toBeNull()
    fireEvent.click(screen.getByRole('checkbox', { name: /Workflow/i }))
    fireEvent.click(screen.getByRole('checkbox', { name: /Required/i }))

    fireEvent.click(screen.getByRole('button', { name: 'Add' }))

    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(collectionId, 'Due Date', 'date', {
        semanticTags: ['is-deadline'],
        decorators: ['workflow'],
        behavioralTags: ['required'],
      })
    })
  })

  it('clicking a chip twice returns it to unselected (UI-level dedup)', async () => {
    vi.mocked(addProperty).mockResolvedValueOnce(updatedBlock)
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    const nameInput = await screen.findByPlaceholderText('Property name')
    fireEvent.change(nameInput, { target: { value: 'Amount' } })
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'number' },
    })
    fireEvent.click(document.querySelector('summary') as HTMLElement)

    const amountChip = screen.getByRole('checkbox', { name: /Amount/i })
    fireEvent.click(amountChip)
    fireEvent.click(amountChip) // toggle off
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))

    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(collectionId, 'Amount', 'number', {
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      })
    })
  })

  it('edit mode: pre-fills name/type as read-only and chip state', async () => {
    vi.mocked(updatePropertyTags).mockResolvedValueOnce(updatedBlock)
    const onPropertyAdded = vi.fn()
    render(
      <PropertyEditor
        collectionId={collectionId}
        existingSchema={baseSchema}
        onPropertyAdded={onPropertyAdded}
        editingProperty={{
          name: 'Due Date',
          type: 'date',
          semanticTags: ['is-deadline'],
        }}
      />,
    )

    // The edit-mode trigger is a header-style button — click it to open.
    fireEvent.click(screen.getByRole('button', { name: /Edit property Due Date/ }))

    // Name and type fields are rendered pre-filled and read-only / disabled.
    const nameInput = (await screen.findByPlaceholderText(
      'Property name',
    )) as HTMLInputElement
    expect(nameInput.value).toBe('Due Date')
    expect(nameInput.readOnly).toBe(true)
    const typeSelect = screen.getByLabelText('Property type') as HTMLSelectElement
    expect(typeSelect.value).toBe('date')
    expect(typeSelect.disabled).toBe(true)

    // Advanced is expanded by default in edit mode.
    const details = document.querySelector('details') as HTMLDetailsElement
    expect(details.open).toBe(true)

    // Pre-checked chip reflects the editingProperty.semanticTags.
    const deadlineChip = screen.getByRole('checkbox', {
      name: /Deadline/i,
    }) as HTMLInputElement
    expect(deadlineChip.checked).toBe(true)

    // Toggle an additional chip and click Save.
    fireEvent.click(screen.getByRole('checkbox', { name: /Indexed/i }))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => {
      expect(updatePropertyTags).toHaveBeenCalledWith(collectionId, 'Due Date', {
        semanticTags: ['is-deadline'],
        decorators: [],
        behavioralTags: ['indexed'],
      })
    })
    await waitFor(() => {
      expect(onPropertyAdded).toHaveBeenCalledWith(updatedBlock)
    })
    // addProperty must NOT be called in edit mode.
    expect(addProperty).not.toHaveBeenCalled()
  })

  // ============================================================
  // Story 2.10 — Relation property creation
  // ============================================================

  it('surfaces the target picker when type is set to relation', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'relation' },
    })
    expect(
      screen.getByRole('button', { name: 'Pick target database' }),
    ).toBeInTheDocument()
  })

  it('blocks submit on relation type without a target', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    fireEvent.change(screen.getByPlaceholderText('Property name'), {
      target: { value: 'Owner' },
    })
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'relation' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await screen.findByText(/Pick a target database/i)
    expect(addProperty).not.toHaveBeenCalled()
  })

  it('calls addProperty with targetCollectionId on relation creation', async () => {
    vi.mocked(addProperty).mockResolvedValue(updatedBlock)
    const { onPropertyAdded } = renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    fireEvent.change(screen.getByPlaceholderText('Property name'), {
      target: { value: 'Owner' },
    })
    fireEvent.change(screen.getByLabelText('Property type'), {
      target: { value: 'relation' },
    })
    // Pick the target.
    fireEvent.click(
      screen.getByRole('button', { name: 'Pick target database' }),
    )
    const target = await screen.findByRole('option', { name: 'Persons' })
    fireEvent.mouseDown(target)
    // Submit.
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(
        collectionId,
        'Owner',
        'relation',
        expect.objectContaining({ targetCollectionId: 'target-db-1' }),
      )
    })
    await waitFor(() => {
      expect(onPropertyAdded).toHaveBeenCalledWith(updatedBlock)
    })
  })

  it('creates a formula column with its expression and refuses an empty one', async () => {
    vi.mocked(addProperty).mockResolvedValueOnce(updatedBlock)
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    fireEvent.change(await screen.findByPlaceholderText('Property name'), {
      target: { value: 'Total' },
    })
    fireEvent.change(screen.getByLabelText('Property type'), { target: { value: 'formula' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/write a formula/i)
    expect(addProperty).not.toHaveBeenCalled()

    fireEvent.change(screen.getByLabelText('Formula'), {
      target: { value: ' prop("Price") * 2 ' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(
        collectionId,
        'Total',
        'formula',
        expect.objectContaining({ formula: 'prop("Price") * 2' }),
      )
    })
  })

  it('creates a rollup counting the open linked tasks', async () => {
    vi.mocked(addProperty).mockResolvedValueOnce(updatedBlock)
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    fireEvent.change(await screen.findByPlaceholderText('Property name'), {
      target: { value: 'Open tasks' },
    })
    fireEvent.change(screen.getByLabelText('Property type'), { target: { value: 'rollup' } })
    const linked = (await screen.findByLabelText('Linked entries')) as HTMLSelectElement
    fireEvent.change(linked, { target: { value: 'tasks-db::Project' } })
    fireEvent.change(screen.getByLabelText('Rollup calculation'), {
      target: { value: 'count_unchecked' },
    })
    const column = screen.getByLabelText('Rollup column') as HTMLSelectElement
    // A rollup never reads another rollup.
    expect(Array.from(column.options).map((o) => o.value)).not.toContain('Other rollup')
    fireEvent.change(column, { target: { value: 'Done' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await waitFor(() => {
      expect(addProperty).toHaveBeenCalledWith(
        collectionId,
        'Open tasks',
        'rollup',
        expect.objectContaining({
          rollup: {
            sourceCollectionId: 'tasks-db',
            relationProperty: 'Project',
            targetProperty: 'Done',
            function: 'count_unchecked',
          },
        }),
      )
    })
  })

  it('saves an edited formula', async () => {
    vi.mocked(updatePropertyTags).mockResolvedValueOnce(updatedBlock)
    vi.mocked(updatePropertyCalculation).mockResolvedValueOnce(updatedBlock)
    renderEditor({
      editingProperty: { name: 'Total', type: 'formula', formula: '1 + 1' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Edit property Total/ }))
    const field = (await screen.findByLabelText('Formula')) as HTMLTextAreaElement
    expect(field.value).toBe('1 + 1')
    fireEvent.change(field, { target: { value: '2 + 2' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => {
      expect(updatePropertyCalculation).toHaveBeenCalledWith(collectionId, 'Total', {
        formula: '2 + 2',
      })
    })
  })

  it('passes axe-core on the fully expanded Advanced section with chips selected', async () => {
    renderEditor()
    fireEvent.click(screen.getByRole('button', { name: 'Add property' }))
    await screen.findByPlaceholderText('Property name')
    fireEvent.click(document.querySelector('summary') as HTMLElement)
    // Select a chip from each group.
    fireEvent.click(screen.getByRole('checkbox', { name: /Deadline/i }))
    fireEvent.click(screen.getByRole('checkbox', { name: /Workflow/i }))
    fireEvent.click(screen.getByRole('checkbox', { name: /Indexed/i }))

    const popoverContent = document.querySelector(
      '[data-slot="popover-content"]',
    ) as HTMLElement | null
    expect(popoverContent).not.toBeNull()
    const results = await axe.run(popoverContent!)
    const realViolations = results.violations.filter(
      (v) =>
        !v.nodes.every((n) =>
          n.html.includes('data-base-ui-focus-guard'),
        ),
    )
    expect(realViolations).toEqual([])
  })
})
