'use client';

import { useRef, useState } from 'react';
import { createPlatePlugin } from 'platejs/react';
import {
  PlateElement,
  type PlateElementProps,
  useEditorRef,
  useReadOnly,
} from 'platejs/react';
import type { TElement } from 'platejs';
import { Zap } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { toast } from 'sonner';

import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu';
import { ActionStepsDialog } from '@/features/actions/ActionStepsDialog';
import { runClock } from '@/features/actions/clock';
import {
  isKnownStep,
  isOpenableUrl,
  readProgram,
  type ActionButtonNode,
  type ActionProgram,
} from '@/features/actions/model';
import { runActions } from '@/lib/api';
import { apiErrorMessage } from '@/lib/errorMessages';
import { i18n } from '@/i18n';

/** Step failure codes the interface has words for. */
const KNOWN_CODES = [
  'NOT_FOUND',
  'INSUFFICIENT_ROLE',
  'ACTION_NOT_AN_ENTRY',
  'ACTION_NOT_A_PAGE',
  'ACTION_NO_PREVIOUS_RESULT',
  'ACTION_CANNOT_COPY_PAGE',
  'VALIDATION_ERROR',
] as const;

function reasonOf(code: string | undefined): string {
  // Every refused value (VALIDATION_ERROR and its narrower codes) reads
  // the same to the person clicking.
  const family = code?.startsWith('VALIDATION_ERROR') ? 'VALIDATION_ERROR' : code;
  const known = KNOWN_CODES.find((c) => c === family);
  return known
    ? i18n.t(`editor:actionButton.errors.${known}`)
    : i18n.t('editor:actionButton.errors.unexpected');
}

/**
 * editor/run-action-buttons — the action button: a label and a list of
 * steps (`features/actions/model`) run on the server, with the rights
 * of whoever clicks, one after the other. Its steps are edited from
 * the button's item menu ("Edit steps"). A button with no steps opens
 * the step editor when clicked.
 *
 * Content a step inserts "here" comes back from the server with its
 * variables filled in, and this editor inserts it below the button:
 * the editor's own live edits are this page's write source.
 */
export function ActionButtonElement(props: PlateElementProps<ActionButtonNode>) {
  const editor = useEditorRef();
  const { t } = useTranslation('editor');
  // A read-only page (a share link) never runs or edits anything.
  const readOnly = useReadOnly();
  const element = props.element;
  const latest = useRef(element);
  latest.current = element;
  const [editing, setEditing] = useState(false);
  const [running, setRunning] = useState(false);
  const program = readProgram(element);
  const label = element.label?.trim() || t('actionButton.defaultLabel');
  // Set by the page editor after mount: read when needed, not at render.
  const hostPageId = () => editor.getOption(ActionButtonPlugin, 'hostPageId');

  const pathOfButton = () => editor.api.findPath(latest.current);

  const insertBelow = (nodes: TElement[], after: number[]): number[] => {
    const at = [...after];
    at[at.length - 1] = (at[at.length - 1] as number) + 1;
    editor.tf.insertNodes(nodes, { at });
    const last = [...at];
    last[last.length - 1] = (last[last.length - 1] as number) + nodes.length - 1;
    return last;
  };

  const run = async () => {
    if (program.steps.length === 0) {
      setEditing(true);
      return;
    }
    if (running) return;
    const hostId = hostPageId();
    // A step from a newer version cannot run here: say so rather than
    // send what the server would refuse.
    if (!hostId || program.steps.some((s) => !isKnownStep(s))) {
      const reason = hostId ? t('actionButton.errors.unknownStep') : t('actionButton.errors.unexpected');
      toast.error(t('actionButton.run.requestFailed', { label, reason }), { duration: Infinity });
      return;
    }
    setRunning(true);
    try {
      const report = await runActions(hostId, {
        label,
        actions: program,
        clock: runClock(),
      });
      // Every step that ran stays done: its inserted content too, even
      // when a later step failed.
      let after = pathOfButton();
      for (const step of report.steps) {
        if (step.status !== 'done' || !step.insert || !after) continue;
        const nodes = step.insert as TElement[];
        if (nodes.length > 0) after = insertBelow(nodes, after);
      }
      if (report.outcome === 'failed') {
        const failed = report.steps[(report.failedStep ?? 1) - 1];
        // "The steps before stay done" only when one of them did.
        const someDone = report.steps.some((s) => s.status === 'done');
        toast.error(
          t(someDone ? 'actionButton.run.failed' : 'actionButton.run.failedNothingDone', { label, step: report.failedStep ?? 1, reason: reasonOf(failed?.code) }),
          { duration: Infinity },
        );
        return;
      }
      const open = report.open;
      if (open?.kind === 'page') {
        window.dispatchEvent(new CustomEvent('devotion:navigate-page', { detail: { pageId: open.pageId } }));
      } else if (open?.kind === 'url' && isOpenableUrl(open.url)) {
        window.open(open.url, '_blank', 'noopener,noreferrer');
      }
    } catch (err) {
      toast.error(
        t('actionButton.run.requestFailed', {
          label,
          // Server sentences are for the logs: only a known code shows.
          reason: apiErrorMessage(err, 'editor') ?? t('actionButton.errors.unexpected'),
        }),
        { duration: Infinity },
      );
    } finally {
      setRunning(false);
    }
  };

  const save = (nextLabel: string, next: ActionProgram) => {
    const path = pathOfButton();
    if (!path) return;
    // The first save turns a template button into an action button for
    // good: its template now lives in the steps.
    if (element.template !== undefined) editor.tf.unsetNodes('template', { at: path });
    editor.tf.setNodes({ label: nextLabel, actions: next } as Partial<ActionButtonNode>, { at: path });
  };

  const captureBelow = (): TElement | null => {
    const path = pathOfButton();
    if (!path) return null;
    const next = [...path];
    next[next.length - 1] = (next[next.length - 1] as number) + 1;
    const entry = editor.api.node(next);
    return entry ? (JSON.parse(JSON.stringify(entry[0])) as TElement) : null;
  };

  const button = (
    <button
      type="button"
      onClick={() => void run()}
      disabled={readOnly || running}
      aria-busy={running}
      className="inline-flex items-center gap-2 rounded-md border border-primary/30 bg-primary/5 px-3 py-1.5 text-sm font-medium text-primary hover:bg-primary/10 disabled:pointer-events-none disabled:opacity-60"
    >
      <Zap size={14} />
      {running ? t('actionButton.running', { label }) : label}
    </button>
  );

  return (
    <PlateElement
      {...props}
      className="my-2 flex items-center gap-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      <ItemMenu render={button} disabled={readOnly}>
        <ItemMenuItem onClick={() => setEditing(true)}>{t('actionButton.menu.editSteps')}</ItemMenuItem>
      </ItemMenu>
      {!readOnly && (
        <ActionStepsDialog
          open={editing}
          onOpenChange={setEditing}
          label={element.label ?? ''}
          program={program}
          hostId={editing ? hostPageId() : null}
          captureBelow={captureBelow}
          onSave={save}
        />
      )}
      {props.children}
    </PlateElement>
  );
}

/** The node type stays `template_button`: existing page bodies hold it
 *  (in their live documents, out of reach of any SQL migration). */
export const ActionButtonPlugin = createPlatePlugin({
  key: 'template_button',
  options: { hostPageId: null as string | null },
  node: {
    isElement: true,
    isVoid: true,
  },
}).withComponent(ActionButtonElement);

export const ActionButtonKit = [ActionButtonPlugin];
