import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { FileText, Smile } from 'lucide-react'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'

// Common emoji presets for quick selection — similar to Notion's default set
const EMOJI_PRESETS = [
  '📄', '📝', '📚', '📖', '📓', '📔', '📕', '📗', '📘', '📙',
  '📒', '📰', '📃', '📑', '🗂️', '📁', '📂', '🗃️', '🗄️', '📇',
  '🏠', '🏢', '🏡', '🏛️', '🏭', '🏗️', '🏪', '🏫', '🏨', '⛺',
  '💼', '📊', '📈', '📉', '💰', '💳', '🏦', '💸', '💵', '💴',
  '💡', '🔋', '🔌', '💻', '🖥️', '📱', '☎️', '📞', '🖨️', '⌨️',
  '🎯', '🎨', '🎭', '🎪', '🎬', '🎤', '🎧', '🎼', '🎵', '🎶',
  '⚡', '🔥', '⭐', '🌟', '✨', '🎉', '🎊', '🎁', '🏆', '🏅',
  '❤️', '🧡', '💛', '💚', '💙', '💜', '🖤', '🤍', '🤎', '💖',
  '🌍', '🌎', '🌏', '🗺️', '🧭', '🏔️', '🌋', '🏕️', '🏖️', '🏜️',
  '🌱', '🌲', '🌳', '🌴', '🌵', '🌷', '🌸', '🌹', '🌺', '🌻',
]

type PageIconSize = 'sm' | 'md' | 'lg'

const EMOJI_CLASSES: Record<PageIconSize, string> = {
  sm: 'text-sm',
  md: 'text-2xl',
  lg: 'text-5xl',
}

const LUCIDE_SIZES: Record<PageIconSize, number> = {
  sm: 14,
  md: 20,
  lg: 40,
}

interface PageIconProps {
  icon: string | null
  onChange: (icon: string | null) => void
  size?: PageIconSize
  ariaLabel?: string
}

/**
 * A clickable page icon that opens a picker popover.
 * Shows the current emoji (or a default FileText icon) and lets the user
 * pick from a preset grid, type a custom emoji, or remove the icon.
 */
export function PageIcon({ icon, onChange, size = 'md', ariaLabel }: PageIconProps) {
  const { t } = useTranslation(['editor', 'common'])
  const [open, setOpen] = useState(false)
  const [customInput, setCustomInput] = useState('')

  const sizeClass = EMOJI_CLASSES[size]
  const iconSize = LUCIDE_SIZES[size]

  const handlePick = (emoji: string) => {
    onChange(emoji)
    setOpen(false)
  }

  const handleCustomSubmit = (e: React.FormEvent) => {
    e.preventDefault()
    const trimmed = customInput.trim()
    if (trimmed) {
      onChange(trimmed)
      setCustomInput('')
      setOpen(false)
    }
  }

  const handleRemove = () => {
    onChange(null)
    setOpen(false)
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <button
            type="button"
            className="inline-flex shrink-0 items-center justify-center rounded-md p-1 hover:bg-muted pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            aria-label={ariaLabel ?? t('pageIcon.ariaLabel')}
          />
        }
      >
        {icon ? (
          <span className={`${sizeClass} leading-none`} aria-hidden="true">
            {icon}
          </span>
        ) : (
          <FileText size={iconSize} className="text-muted-foreground" />
        )}
      </PopoverTrigger>
      <PopoverContent sheet className="w-80 p-3" align="start">
        <div className="mb-2 flex items-center justify-between">
          <span className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {t('pageIcon.title')}
          </span>
          {icon && (
            <button
              type="button"
              onClick={handleRemove}
              className="text-xs text-muted-foreground hover:text-foreground"
            >
              {t('common:actions.remove')}
            </button>
          )}
        </div>
        <div className="grid grid-cols-10 gap-0.5">
          {EMOJI_PRESETS.map((emoji) => (
            <button
              key={emoji}
              type="button"
              onClick={() => handlePick(emoji)}
              className="flex h-7 w-7 items-center justify-center rounded text-base hover:bg-muted"
              aria-label={t('pageIcon.pickEmoji', { emoji })}
            >
              {emoji}
            </button>
          ))}
        </div>
        <form onSubmit={handleCustomSubmit} className="mt-3 flex items-center gap-1.5">
          <Smile size={14} className="shrink-0 text-muted-foreground" />
          <input
            type="text"
            value={customInput}
            onChange={(e) => setCustomInput(e.target.value)}
            placeholder={t('pageIcon.customPlaceholder')}
            maxLength={8}
            className="flex-1 rounded border border-border bg-background px-2 py-1 text-sm outline-none focus:ring-1 focus:ring-ring"
          />
          <button
            type="submit"
            disabled={!customInput.trim()}
            className="rounded border border-border px-2 py-1 text-xs hover:bg-muted disabled:opacity-50"
          >
            {t('pageIcon.set')}
          </button>
        </form>
      </PopoverContent>
    </Popover>
  )
}
