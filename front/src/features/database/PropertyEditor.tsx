import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu'
import { toast } from 'sonner'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import {
  addProperty,
  deleteProperty,
  setPropertyProtection,
  updatePropertyCalculation,
  updatePropertyOptions,
  updatePropertyTags,
} from '@/lib/api'
import {
  ALL_BEHAVIORAL_TAGS,
  OFFERED_DECORATORS,
  ALL_PROPERTY_TYPES,
  ALL_SEMANTIC_TAGS,
  DISABLED_PROPERTY_TYPES,
  type BehavioralTag,
  type Block,
  type Decorator,
  type Property,
  type PropertyType,
  type RollupConfig,
  type SelectOption,
  type SemanticTag,
} from '@/lib/types'
import { Plus, Tag, Trash2 } from 'lucide-react'
import { TagChipField } from './TagChipField'
import { SelectOptionsEditor } from './SelectOptionsEditor'
import { RelationTargetPicker } from './RelationTargetPicker'
import { FormulaField, RollupField, isRollupComplete } from './ComputedPropertyFields'
import { databaseErrorText } from './errorText'
import { useViewSource } from './viewSource'
import { LockedControl } from './LockedControl'
import { ColumnProtectionField } from '@/features/protection/ColumnProtectionField'
import { isProtectableType } from '@/features/protection/protectionText'
import {
  behavioralTagTexts,
  decoratorTexts,
  propertyTypeLabel,
  semanticTagLabel,
  semanticTagTexts,
} from './labels'

interface PropertyEditorProps {
  collectionId: string
  existingSchema: Property[]
  onPropertyAdded: (updated: Block) => void
  /**
   * When set, the editor opens in EDIT mode for the given property and
   * the trigger is rendered as a column-header button. Otherwise it
   * opens in CREATE mode with the "+ Add property" trigger.
   */
  editingProperty?: Property | null
  /** `platform/unify-item-menus` — edit mode only: the column header
   *  also opens an item menu (right-click, long press, Shift+F10) with
   *  "Edit property" followed by these items. A click still opens the
   *  editor directly. */
  headerMenu?: ReactNode
  /** polish-columns — edit mode only: offer "Delete property" (in the
   *  header menu and in the editor), after a confirm saying the values
   *  are lost. Called with the updated collection once the server
   *  deleted the column. Absent: no delete (the title column, a reader
   *  who may not change the columns). */
  onPropertyDeleted?: (updated: Block, deleted: Property) => void
}

function hasSemanticTags(property: Property): boolean {
  return (property.semanticTags?.length ?? 0) > 0
}

function buildHeaderAccessibleName(property: Property): string {
  const tags = property.semanticTags ?? []
  if (tags.length === 0) {
    return i18n.t('database:propertyEditor.editAriaLabel', { name: property.name })
  }
  return i18n.t('database:propertyEditor.editAriaLabelTagged', {
    name: property.name,
    tags: tags.map(semanticTagLabel).join(', '),
  })
}

/**
 * Popover for adding a new property to a collection's schema (create
 * mode) or editing an existing property's semantic tags, decorators, and
 * behavioral tags (edit mode — Story 2.2).
 *
 * Inline validation (non-empty name + case-insensitive duplicate check)
 * is for UX snappiness; the backend remains the authority for both rules.
 * The disabled property type (ApiEmbed) is visible in the picker but
 * cannot be selected. Formula and Rollup columns carry their definition
 * (expression / linked database + calculation), editable afterwards.
 *
 * The Advanced section is implemented as a controlled `<details>` pair
 * so React 19's rerender cycle does not snap the section back open after
 * the user collapses it.
 */
export function PropertyEditor({
  collectionId,
  existingSchema,
  onPropertyAdded,
  editingProperty,
  headerMenu,
  onPropertyDeleted,
}: PropertyEditorProps) {
  const { t } = useTranslation(['database', 'common'])
  const isEditMode = editingProperty != null
  const { canEditSchema, structureLocked } = useViewSource()

  const [open, setOpen] = useState(false)
  // "Edit property" from the header menu: the editor takes focus, so
  // the closing menu must not send it back to the header.
  const editChosen = useRef(false)

  const [name, setName] = useState('')
  const [type, setType] = useState<PropertyType>('text')
  const [semanticTags, setSemanticTags] = useState<SemanticTag[]>([])
  const [decorators, setDecorators] = useState<Decorator[]>([])
  const [behavioralTags, setBehavioralTags] = useState<BehavioralTag[]>([])
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [options, setOptions] = useState<SelectOption[]>([])
  const [optionsHasErrors, setOptionsHasErrors] = useState(false)
  // Story 2.10 — Relation target collection id. Required when type
  // === 'relation'; reset when the type picker switches away.
  const [targetCollectionId, setTargetCollectionId] = useState<
    string | undefined
  >(undefined)
  // compute-columns — definition of a Formula / Rollup column.
  const [formula, setFormula] = useState('')
  const [rollup, setRollup] = useState<RollupConfig | undefined>(undefined)
  // access/enforce-encryption-tiers — create mode only; an existing
  // column is raised from its own confirmed step.
  const [protection, setProtection] = useState<'secret' | 'yubikey' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const submittingRef = useRef(false)
  const nameInputRef = useRef<HTMLInputElement>(null)
  const prevOpenRef = useRef(false)
  const [confirmingDelete, setConfirmingDelete] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const canDelete = isEditMode && onPropertyDeleted != null

  const confirmDelete = async () => {
    if (!editingProperty || !onPropertyDeleted || deleting) return
    setDeleting(true)
    try {
      const updated = await deleteProperty(collectionId, editingProperty.name)
      setConfirmingDelete(false)
      setOpen(false)
      onPropertyDeleted(updated, editingProperty)
    } catch (e) {
      toast.error(databaseErrorText(e, t('propertyEditor.errors.deleteFailed')))
    } finally {
      setDeleting(false)
    }
  }

  // Hydrate / reset state whenever the popover opens (or editingProperty
  // changes while the popover is open).
  useEffect(() => {
    const justOpened = open && !prevOpenRef.current
    prevOpenRef.current = open
    if (!open) return
    if (editingProperty) {
      setName(editingProperty.name)
      setType(editingProperty.type)
      setSemanticTags(editingProperty.semanticTags ?? [])
      setDecorators(editingProperty.decorators ?? [])
      setBehavioralTags(editingProperty.behavioralTags ?? [])
      setOptions(editingProperty.options ?? [])
      // Story 2.10 — surface the existing target on edit (read-only:
      // re-targeting is destroy-and-recreate per AC7).
      setTargetCollectionId(editingProperty.targetCollectionId)
      setFormula(editingProperty.formula ?? '')
      setRollup(editingProperty.rollup)
      // Auto-expand Advanced only when the property has at least one
      // advanced field set; otherwise keep it folded so Edit and Add
      // modes look consistent (audit 2026-04-25 MEDIUM-9).
      const hasAdvanced =
        (editingProperty.semanticTags?.length ?? 0) > 0 ||
        (editingProperty.decorators?.length ?? 0) > 0 ||
        (editingProperty.behavioralTags?.length ?? 0) > 0
      setAdvancedOpen(hasAdvanced)
    } else {
      setName('')
      setType('text')
      setSemanticTags([])
      setDecorators([])
      setBehavioralTags([])
      setOptions([])
      setTargetCollectionId(undefined)
      setFormula('')
      setRollup(undefined)
      setAdvancedOpen(false)
    }
    setProtection(null)
    setError(null)
    // Only steal focus on a genuine open transition (false → true).
    if (justOpened) {
      requestAnimationFrame(() => nameInputRef.current?.focus())
    }
  }, [open, editingProperty])

  const validateComputed = (): string | null => {
    if (type === 'formula' && !formula.trim()) return t('propertyEditor.errors.formulaRequired')
    if (type === 'rollup' && !isRollupComplete(rollup)) {
      return t('propertyEditor.errors.rollupIncomplete')
    }
    return null
  }

  const validateLocal = (value: string): string | null => {
    if (isEditMode) return validateComputed()
    const trimmed = value.trim()
    if (!trimmed) return t('propertyEditor.errors.nameRequired')
    const duplicate = existingSchema.some(
      (p) => p.name.toLowerCase() === trimmed.toLowerCase(),
    )
    if (duplicate) return t('propertyEditor.errors.duplicateName')
    if (!isEditMode && DISABLED_PROPERTY_TYPES.has(type)) return t('propertyEditor.errors.typeUnsupported')
    // Story 2.10 — Relation MUST have a target. Backend rejects this
    // too (AC1.1); the local check saves a useless round-trip.
    if (type === 'relation' && !targetCollectionId) {
      return t('propertyEditor.errors.relationTargetRequired')
    }
    return validateComputed()
  }

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (submittingRef.current) return
    const validationError = validateLocal(name)
    if (validationError) {
      setError(validationError)
      return
    }
    if (type === 'select' && optionsHasErrors) {
      setError(t('propertyEditor.errors.optionsInvalid'))
      return
    }
    submittingRef.current = true
    setSubmitting(true)
    setError(null)
    try {
      let updated: Block
      if (isEditMode) {
        updated = await updatePropertyTags(collectionId, editingProperty.name, {
          semanticTags,
          decorators,
          behavioralTags,
        })
        // Story 2.5: when editing a Select property, also patch the
        // option list. Two round-trips keep the backend contract flat
        // (tags endpoint vs options endpoint). The second call's
        // response is the newer collection block — prefer it.
        if (type === 'select') {
          updated = await updatePropertyOptions(
            collectionId,
            editingProperty.name,
            options,
          )
        }
        // compute-columns — save a changed definition.
        if (type === 'formula' && formula.trim() !== (editingProperty.formula ?? '')) {
          updated = await updatePropertyCalculation(collectionId, editingProperty.name, {
            formula: formula.trim(),
          })
        }
        if (
          type === 'rollup' &&
          rollup &&
          JSON.stringify(rollup) !== JSON.stringify(editingProperty.rollup)
        ) {
          updated = await updatePropertyCalculation(collectionId, editingProperty.name, {
            rollup,
          })
        }
      } else {
        updated = await addProperty(collectionId, name.trim(), type, {
          semanticTags,
          decorators,
          behavioralTags,
          // Story 2.10: include the Relation target on creation. Backend
          // ignores `targetCollectionId` on non-Relation types and
          // rejects it as a validation error if both `type !== 'relation'`
          // AND `targetCollectionId` are set — but `validateLocal` above
          // resets the staged target when the type changes, so this
          // branch only fires the field for Relation properties.
          targetCollectionId:
            type === 'relation' ? targetCollectionId : undefined,
          ...(type === 'formula' ? { formula: formula.trim() } : {}),
          ...(type === 'rollup' && rollup ? { rollup } : {}),
        })
        // Story 2.5: pre-fill options on creation via the dedicated
        // endpoint. Empty option list → skip the second call.
        if (type === 'select' && options.length > 0) {
          updated = await updatePropertyOptions(collectionId, name.trim(), options)
        }
        // A new column has no value yet: it is raised straight away.
        if (protection && isProtectableType(type)) {
          updated = await setPropertyProtection(collectionId, name.trim(), protection)
        }
      }
      onPropertyAdded(updated)
      setOpen(false)
    } catch (e) {
      const message = databaseErrorText(
        e,
        isEditMode
          ? t('propertyEditor.errors.updateFailed')
          : t('propertyEditor.errors.addFailed'),
      )
      setError(message)
    } finally {
      submittingRef.current = false
      setSubmitting(false)
    }
  }

  const submitLabel = isEditMode ? t('common:actions.save') : t('common:actions.add')
  const submittingLabel = isEditMode ? t('propertyEditor.saving') : t('propertyEditor.adding')
  const triggerLabel = isEditMode ? t('propertyEditor.editTitle') : t('propertyEditor.addTitle')
  const semantic = semanticTagTexts()
  const decorator = decoratorTexts()
  const behavioral = behavioralTagTexts()

  const headerTrigger = isEditMode ? (
    <PopoverTrigger
      type="button"
      className="inline-flex w-full items-center gap-1 px-3 py-1.5 text-left text-xs pointer-coarse:min-h-11 font-medium text-muted-foreground hover:bg-muted/60 hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
      aria-label={buildHeaderAccessibleName(editingProperty)}
    >
      <span>{editingProperty.name}</span>
      {hasSemanticTags(editingProperty) && (
        <Tag size={11} aria-hidden="true" className="text-muted-foreground" />
      )}
    </PopoverTrigger>
  ) : null

  // platform/work-offline — offline, the header keeps its name but opens
  // nothing, and "Add property" stays visible, disabled, with the reason.
  // A reader's empty view: nothing to add here.
  if (!isEditMode && !canEditSchema && !structureLocked?.schema) return null

  if (structureLocked) {
    return isEditMode ? (
      <LockedControl reason={structureLocked.reason} className="w-full">
        <button
          type="button"
          disabled
          aria-label={buildHeaderAccessibleName(editingProperty)}
          className="inline-flex w-full items-center gap-1 px-3 py-1.5 text-left text-xs pointer-coarse:min-h-11 font-medium text-muted-foreground"
        >
          <span>{editingProperty.name}</span>
          {hasSemanticTags(editingProperty) && (
            <Tag size={11} aria-hidden="true" className="text-muted-foreground" />
          )}
        </button>
      </LockedControl>
    ) : (
      <LockedControl reason={structureLocked.reason}>
        <button
          type="button"
          disabled
          aria-label={t('propertyEditor.addTitle')}
          className="inline-flex items-center gap-1 rounded px-2 py-1 text-xs font-medium pointer-coarse:min-h-11 text-muted-foreground opacity-50"
        >
          <Plus size={12} aria-hidden="true" />
          {t('propertyEditor.addTitle')}
        </button>
      </LockedControl>
    )
  }

  return (
    <>
      <Popover open={open} onOpenChange={setOpen}>
        {headerTrigger && (headerMenu || canDelete) ? (
          <ItemMenu
            render={headerTrigger}
            finalFocus={() => {
              const back = !editChosen.current
              editChosen.current = false
              return back
            }}
          >
            <ItemMenuItem
              onClick={() => {
                editChosen.current = true
                // Open once the menu is gone: an open menu takes back the
                // focus the editor's name field asks for.
                setTimeout(() => setOpen(true))
              }}
            >
              {t('propertyEditor.editTitle')}
            </ItemMenuItem>
            {headerMenu && (
              <>
                <ItemMenuSeparator />
                {headerMenu}
              </>
            )}
            {canDelete && (
              <>
                <ItemMenuSeparator />
                <ItemMenuItem
                  variant="destructive"
                  onClick={() => {
                    // The confirm takes the focus; the closing menu must
                    // not send it back to the header.
                    editChosen.current = true
                    setConfirmingDelete(true)
                  }}
                >
                  <Trash2 size={14} aria-hidden />
                  {t('propertyEditor.delete')}
                </ItemMenuItem>
              </>
            )}
          </ItemMenu>
        ) : headerTrigger ? (
          headerTrigger
        ) : (
          <PopoverTrigger
            type="button"
            className="inline-flex items-center gap-1 rounded px-2 py-1 text-xs font-medium pointer-coarse:min-h-11 text-muted-foreground hover:bg-muted hover:text-foreground"
            aria-label={t('propertyEditor.addTitle')}
          >
            <Plus size={12} aria-hidden="true" />
            {t('propertyEditor.addTitle')}
          </PopoverTrigger>
        )}
        <PopoverContent sheet className="w-80" align="start" aria-label={triggerLabel}>
          <form onSubmit={handleSubmit} className="flex flex-col gap-2.5">
            <label className="flex flex-col gap-1 text-xs">
              <span className="font-medium text-foreground">{t('propertyEditor.name')}</span>
              <input
                ref={nameInputRef}
                type="text"
                value={name}
                onChange={(e) => {
                  setName(e.target.value)
                  if (error) setError(null)
                }}
                placeholder={t('propertyEditor.namePlaceholder')}
                maxLength={128}
                readOnly={isEditMode}
                className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 read-only:bg-muted/40 read-only:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-ring"
                aria-invalid={error != null}
                aria-describedby={error ? 'property-editor-error' : undefined}
              />
            </label>
            <label className="flex flex-col gap-1 text-xs">
              <span className="font-medium text-foreground">{t('propertyEditor.type')}</span>
              <select
                value={type}
                onChange={(e) => {
                  const next = e.target.value as PropertyType
                  setType(next)
                  // Story 2.10: switching away from `relation` MUST reset
                  // the staged target so a hidden id doesn't quietly ride
                  // along to the backend (which would reject it).
                  if (next !== 'relation') setTargetCollectionId(undefined)
                }}
                disabled={isEditMode}
                className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 disabled:bg-muted/40 disabled:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-ring"
                aria-label={t('propertyEditor.typeAriaLabel')}
              >
                {ALL_PROPERTY_TYPES.map((pt) => {
                  const disabled = DISABLED_PROPERTY_TYPES.has(pt)
                  return (
                    // `title` on <option> is honored in the accessibility
                    // tree (screen readers read it) but is NOT rendered as
                    // a tooltip by Chrome/Safari — so we append the notice
                    // inline to the label and surface a persistent note
                    // below the picker. Do not remove the title attribute
                    // (assistive tech depends on it).
                    <option
                      key={pt}
                      value={pt}
                      disabled={disabled}
                      title={disabled ? t('propertyEditor.comingSoon') : undefined}
                    >
                      {disabled
                        ? t('propertyEditor.typeComingSoon', { label: propertyTypeLabel(pt) })
                        : propertyTypeLabel(pt)}
                    </option>
                  )
                })}
              </select>
            </label>
            {/*
              Persistent note — tells sighted users that certain types are
              disabled and why, since browsers do not render <option title>
              tooltips. Visible at all times in create mode; hidden in edit
              mode because the type picker is disabled there anyway.
            */}
            {!isEditMode && (
              <p className="text-[11px] text-muted-foreground">
                {t('propertyEditor.apiEmbedNote')}
              </p>
            )}
            {type === 'select' && (
              <SelectOptionsEditor
                value={options}
                onChange={setOptions}
                onValidityChange={setOptionsHasErrors}
                propertyName={name}
              />
            )}
            {type === 'formula' && (
              <FormulaField
                value={formula}
                onChange={(v) => {
                  setFormula(v)
                  if (error) setError(null)
                }}
              />
            )}
            {type === 'rollup' && (
              <RollupField
                collectionId={collectionId}
                value={rollup}
                onChange={(v) => {
                  setRollup(v)
                  if (error) setError(null)
                }}
              />
            )}
            {type === 'relation' && (
              <RelationTargetPicker
                value={targetCollectionId}
                onChange={(id) => {
                  setTargetCollectionId(id)
                  if (error) setError(null)
                }}
              />
            )}
            {isProtectableType(type) &&
              (isEditMode ? (
                <ColumnProtectionField
                  type={type}
                  existing={{
                    collectionId,
                    name: editingProperty.name,
                    protection: editingProperty.protection,
                    onUpdated: onPropertyAdded,
                  }}
                />
              ) : (
                <ColumnProtectionField type={type} value={protection} onChange={setProtection} />
              ))}
            <details
              open={advancedOpen}
              onToggle={(e) => setAdvancedOpen(e.currentTarget.open)}
              className="border-t border-border pt-2"
            >
              <summary className="cursor-pointer list-none text-xs font-medium text-muted-foreground marker:hidden [&::-webkit-details-marker]:hidden">
                {`${advancedOpen ? '▼' : '▶'} ${t('propertyEditor.advanced')}`}
              </summary>
              <div className="mt-2 flex flex-col gap-3">
                <TagChipField
                  legend={t('propertyEditor.semanticTags')}
                  options={ALL_SEMANTIC_TAGS}
                  labels={semantic.labels}
                  descriptions={semantic.descriptions}
                  selected={semanticTags}
                  onChange={setSemanticTags}
                />
                <TagChipField
                  legend={t('propertyEditor.decorators')}
                  options={OFFERED_DECORATORS}
                  labels={decorator.labels}
                  descriptions={decorator.descriptions}
                  selected={decorators}
                  onChange={setDecorators}
                />
                <TagChipField
                  legend={t('propertyEditor.behavioralTags')}
                  options={ALL_BEHAVIORAL_TAGS}
                  labels={behavioral.labels}
                  descriptions={behavioral.descriptions}
                  selected={behavioralTags}
                  onChange={setBehavioralTags}
                />
              </div>
            </details>
            {error && (
              <p
                id="property-editor-error"
                role="alert"
                className="text-[11px] text-destructive"
              >
                {error}
              </p>
            )}
            <div className="flex justify-end gap-2 pt-1">
              {canDelete && (
                <button
                  type="button"
                  onClick={() => setConfirmingDelete(true)}
                  className="mr-auto inline-flex items-center gap-1 rounded px-2 py-1 text-xs pointer-coarse:min-h-11 text-destructive hover:bg-destructive/10"
                >
                  <Trash2 size={12} aria-hidden />
                  {t('propertyEditor.delete')}
                </button>
              )}
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="rounded px-2 py-1 text-xs pointer-coarse:min-h-11 text-muted-foreground hover:bg-muted hover:text-foreground"
              >
                {t('common:actions.cancel')}
              </button>
              <button
                type="submit"
                disabled={submitting}
                className="rounded bg-primary px-2 py-1 text-xs font-medium pointer-coarse:min-h-11 text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
              >
                {submitting ? submittingLabel : submitLabel}
              </button>
            </div>
          </form>
        </PopoverContent>
      </Popover>
      {canDelete && (
        <AlertDialog open={confirmingDelete} onOpenChange={setConfirmingDelete}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{t('propertyEditor.deleteTitle')}</AlertDialogTitle>
              <AlertDialogDescription>
                {t('propertyEditor.deleteDescription', { name: editingProperty.name })}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t('common:actions.cancel')}</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                disabled={deleting}
                onClick={() => void confirmDelete()}
              >
                {t('common:actions.delete')}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </>
  )
}
