/**
 * platform/translate-the-interface — no UI text written in code.
 *
 * Every word a person reads comes from `t()` (see docs/platform/web-app/interface-text.md,
 * "No UI text in code"). This rule reports the places where a literal
 * reaches the screen directly:
 * - JSX text containing a letter (`<p>Save</p>`);
 * - a string literal rendered as a JSX child (`{cond ? 'Yes' : 'No'}`);
 * - a string literal given to a prop a person reads (`aria-label`,
 *   `title`, `placeholder`, `alt`, `label`…);
 * - a string literal given to a toast (`toast.error('Failed')`).
 *
 * Strings without a letter (`·`, `—`, `42`, `/`) pass. Anything else that
 * must stay literal (a brand name, a language's own name, a code sample)
 * takes a narrow `eslint-disable-next-line` with its reason.
 */

const LETTER = /\p{L}/u

/** Props whose value a person reads or hears. */
const READ_PROPS = new Set([
  'aria-label',
  'aria-description',
  'aria-roledescription',
  'aria-valuetext',
  'aria-placeholder',
  'title',
  'placeholder',
  'alt',
  'label',
  'tooltip',
  'description',
  'emptyLabel',
  'emptyText',
  'createLabel',
  'confirmLabel',
  'cancelLabel',
  'ariaLabel',
  'untitledLabel',
])

const TOAST_METHODS = new Set(['success', 'error', 'message', 'info', 'warning', 'loading'])

function literalText(node) {
  if (!node) return null
  if (node.type === 'Literal' && typeof node.value === 'string') return node.value
  if (node.type === 'TemplateLiteral') return node.quasis.map((q) => q.value.cooked ?? '').join(' ')
  return null
}

function hasLetter(text) {
  return text != null && LETTER.test(text)
}

/** The string literals an expression can evaluate to, through `?:`, `&&`, `||`, `??`. */
function renderedLiterals(node, out = []) {
  if (!node) return out
  switch (node.type) {
    case 'ConditionalExpression':
      renderedLiterals(node.consequent, out)
      renderedLiterals(node.alternate, out)
      break
    case 'LogicalExpression':
      renderedLiterals(node.right, out)
      if (node.operator !== '&&') renderedLiterals(node.left, out)
      break
    case 'Literal':
    case 'TemplateLiteral':
      out.push(node)
      break
  }
  return out
}

function isToastCall(callee) {
  if (callee.type === 'Identifier') return callee.name === 'toast'
  return (
    callee.type === 'MemberExpression' &&
    callee.object.type === 'Identifier' &&
    callee.object.name === 'toast' &&
    callee.property.type === 'Identifier' &&
    TOAST_METHODS.has(callee.property.name)
  )
}

export default {
  meta: {
    type: 'problem',
    docs: { description: 'Forbid UI text written in code; use t() and the catalogs.' },
    schema: [],
    messages: {
      literal: 'UI text "{{text}}" is written in code: give it a key in the catalogs and read it with t().',
    },
  },
  create(context) {
    function report(node, text) {
      const shown = text.trim().replace(/\s+/g, ' ')
      context.report({ node, messageId: 'literal', data: { text: shown.length > 40 ? `${shown.slice(0, 40)}…` : shown } })
    }
    function checkRendered(expr) {
      for (const lit of renderedLiterals(expr)) {
        const text = literalText(lit)
        if (hasLetter(text)) report(lit, text)
      }
    }
    return {
      JSXText(node) {
        if (!hasLetter(node.value)) return
        // Point at the first word, not at the whitespace before it, so
        // a disable comment on the line above the text applies.
        const start = context.sourceCode.getLocFromIndex(node.range[0] + node.value.search(/\S/))
        const shown = node.value.trim().replace(/\s+/g, ' ')
        context.report({
          loc: { start, end: node.loc.end },
          messageId: 'literal',
          data: { text: shown.length > 40 ? `${shown.slice(0, 40)}…` : shown },
        })
      },
      JSXExpressionContainer(node) {
        const parent = node.parent
        if (parent && (parent.type === 'JSXElement' || parent.type === 'JSXFragment')) {
          checkRendered(node.expression)
        }
      },
      JSXAttribute(node) {
        const name = node.name.type === 'JSXIdentifier' ? node.name.name : null
        if (!name || !READ_PROPS.has(name) || !node.value) return
        if (node.value.type === 'Literal') {
          if (hasLetter(node.value.value)) report(node.value, String(node.value.value))
        } else if (node.value.type === 'JSXExpressionContainer') {
          checkRendered(node.value.expression)
        }
      },
      CallExpression(node) {
        if (!isToastCall(node.callee)) return
        checkRendered(node.arguments[0])
      },
    }
  },
}
