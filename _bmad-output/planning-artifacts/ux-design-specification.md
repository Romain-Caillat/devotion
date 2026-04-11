---
stepsCompleted: ['step-01-init', 'step-02-discovery', 'step-03-core-experience', 'step-04-emotional-response', 'step-05-inspiration', 'step-06-design-system', 'step-07-defining-experience', 'step-08-visual-foundation', 'step-09-design-directions', 'step-10-user-journeys', 'step-11-component-strategy', 'step-12-ux-patterns', 'step-13-responsive-accessibility', 'step-14-complete']
status: 'complete'
completedAt: '2026-04-11'
inputDocuments:
  - prd.md
  - architecture.md
  - product-brief-devotion.md
  - product-brief-devotion-distillate.md
  - brainstorming-session-2026-04-07-001.md
  - brainstorming-session-2026-04-07-002.md
  - security-model.md
  - permission-gaps.md
  - request-flow.md
---

# UX Design Specification — Devotion

**Author:** Rcaillat
**Date:** 2026-04-11

---

<!-- UX design content will be appended sequentially through collaborative workflow steps -->

## Executive Summary

### Project Vision

Devotion is a self-hosted personal life platform built on a unified block engine (pages, databases, views, dashboards). The UX challenge is to serve radically different users — from a power user configuring typed databases with semantic tags to a 14-year-old adding items to a shopping list — through layered interfaces over the same data model. The system spans 6 platforms (desktop, mobile, tablet, web, wall display, guest links) with a single React frontend adapting to each context.

### Target Users

| User | Archetype | UX Needs | Primary Device |
|------|-----------|----------|---------------|
| Power user / Admin | Rcaillat, 30s, developer, self-hoster | Full control, database creation, property typing, permission management, encryption config | Desktop (primary), mobile (capture) |
| Household member (12+) | Lina, 14, non-technical | Simple lists, schedule checking, IoT controls. Never see database structure. | Mobile (primary), wall display |
| Wall display | iPad Cuisine, kiosk mode | Ambient display, large text, auto-refresh, touch targets for basic interactions | Tablet/old iPad, fixed mount |
| Guest | Dr. Martin, one-time visitor | Read-only, zero friction, no learning curve, scoped content | Any browser, no install |

### Key Design Challenges

1. **Block editor from scratch** — ProseMirror is low-level. All UX (menus, toolbars, slash commands, drag handles, block type switcher, inline formatting) must be designed and built custom. This is the single largest UX investment.
2. **Dual-layer interface** — Same data, two UX levels: power user sees databases with properties/filters/views; household member sees simplified cards/lists with large touch targets. The simplified view is not a "dumbed down" version — it's a purpose-built interface.
3. **5 local view types** — Table, kanban, calendar, gallery, timeline. Each has distinct interaction patterns (column drag in kanban, date range in calendar, card layout in gallery). All must be cohesive in visual language.
4. **Composable dashboard** — Drag-and-drop widget layout editor, widget configuration, responsive grid. A product within the product.
5. **4 responsive layouts** — Desktop (1200px+: sidebar + split panes), tablet (768-1200px: touch-optimized), mobile (<768px: card-based, capture-first), wall (ambient, readable at 2m).
6. **Invisible security** — 4-tier encryption, Zanzibar permissions, device isolation must be transparent. Users feel security only at unlock moments (biometric prompt, YubiKey touch).

### Design Opportunities

1. **Slash commands as universal interface** — `/` opens a command palette for everything: create blocks, search, navigate, trigger actions (IoT, capture, queries). Consistent across all contexts.
2. **Wall dashboard as flagship** — The first thing seen when entering the home. If this UX is compelling, it sells the entire system to the household without explanation.
3. **Zero-friction capture** — Photo → OCR → pre-filled entry → one tap to validate. Faster than "I'll do it later" = habit formation.

## Core User Experience

### Defining Experience

**The core loop:** Look → Act → Forget. The user glances at the dashboard (look), does what needs doing — pays an invoice, adds an item, checks a date (act), then moves on with their life knowing nothing falls through the cracks (forget). Devotion's value is not in the moment of use — it's in the absence of worry the rest of the time.

**Most frequent action:** Consulting the dashboard. Every session starts here. If the dashboard is slow, cluttered, or confusing, the product fails.

**Second most frequent action:** Capture. Photo a receipt, voice a reminder, add an item to a list. Capture must be faster than "I'll do it later" — because "later" means "never."

**What this is NOT:** Devotion is not a place users spend hours in. Users come, get what they need, and leave. Time spent in Devotion should be minimized, not maximized.

### Platform Strategy

| Platform | Primary Use | UX Priority |
|----------|-----------|-------------|
| Wall display (tablet, kiosk) | Ambient dashboard, glanceable info | Readability at 2m, auto-refresh, zero interaction to be useful |
| Desktop (Tauri) | Power user: database management, page editing, admin | Keyboard shortcuts, split panes, dense information |
| Mobile (Tauri) | Capture (photo, voice), quick check, notifications | Capture-first, one-handed use, minimal taps |
| Web (browser) | Guest access, fallback, secondary desktop use | Works without install, read-heavy, lightweight |

**Key platform rule:** The wall display is the most important UX surface. It's the one that's seen the most (always on, visible to the entire household) yet requires the least interaction. Design the dashboard first, everything else second.

### Effortless Interactions

**Must be effortless (zero friction):**
- Glancing at the dashboard — information visible without tapping, scrolling, or waiting
- Adding an item to a shared list — one field, one tap, done
- Capturing a document — point camera, tap, validated in one step
- Checking today's schedule — visible on dashboard, no navigation required

**Must be easy (minimal friction):**
- Creating a database entry — form pre-configured by schema, smart defaults
- Switching between views (table → kanban → calendar) — one click, no page reload
- Sharing with a household member — preset "share with foyer" button

**Acceptable friction:**
- Creating a new database with typed properties — power user action, complexity expected
- Configuring dashboard widgets — done once, then left alone
- Managing permissions and devices — admin task, not daily
- Setting up encryption tiers — one-time configuration

### Critical Success Moments

1. **The morning glance** — Walk past the wall display, see today's schedule, weather, pending items. 2 seconds. Product proves its value before the user sits down.
2. **The capture reflex** — Invoice arrives, user's instinct is to photo it with Devotion. This reflex forms only if capture is consistently faster than alternatives.
3. **The "it's already there" moment** — User wonders "did we pay the electricity bill?" Opens Devotion, it's tracked with status and date. Quiet reliability, not a wow moment.
4. **Household adoption** — A family member uses Devotion without being asked. No training, no explanation needed.

### Experience Principles

1. **Dashboard is home** — Every session starts at the dashboard. Always one tap/click away. The anchor when lost.
2. **Capture beats organize** — Getting data in matters more than perfect categorization. Capture now, organize later.
3. **Show, don't ask** — Show information proactively (dashboard, notifications, briefings). Minimize questions. When it must ask, one tap resolves it.
4. **Complexity is earned, not imposed** — First screen is simple. Power features are discoverable but never in the way.
5. **Invisible when working** — Security, sync, encryption, permissions work silently. Visible only at unlock moments.

## Desired Emotional Response

### Primary Emotional Goals

**Control** — The dominant emotion. Calm control of someone who knows where everything is. "I don't need to worry because my system handles it."

**Relief** — The absence of cognitive burden. Devotion holds the mental to-do list so the user doesn't have to. Quiet comfort, not excitement.

### Emotional Journey

| Moment | Emotion | Design Implication |
|--------|---------|-------------------|
| Morning dashboard glance | Calm confidence | Clean layout, no visual noise, clear information hierarchy |
| Capturing a document | Satisfaction of "done" | Immediate visual confirmation, no ambiguity |
| Searching for something | Trust — "it's here" | Fast results, clear matches, never a dead end without explanation |
| Something goes wrong | Transparency, not panic | Clear error: what happened, what was affected, how to fix it |
| Household member first use | Obvious — "I get it" | No learning curve for basic tasks, self-explanatory interface |
| Returning after absence | Everything still works | Dashboard up to date, sync complete, no catch-up needed |

### Emotions to Avoid

| Avoid | Design Rule |
|-------|------------|
| Confusion | Every screen self-explanatory for its target user level. No jargon in simplified views. |
| Overwhelm | Progressive disclosure — basics first, complexity on demand. |
| Distrust | Always show action confirmation. Honest status indicators for sync, capture, encryption. |
| Dependency anxiety | Visible backup status, health indicators, clear offline mode indicator. |

### Design Implications

| Emotional Goal | UX Translation |
|---------------|---------------|
| Control | Breadcrumbs, clear navigation, undo for non-destructive actions, accessible settings |
| Transparency | Every error shows what, what's affected, and what to do. Sync/encryption/capture status always visible. No silent failures. |
| Clarity for household | Plain language ("Shopping list" not "Collection: courses"), large touch targets, no database jargon |
| Progressive complexity | Default view simple. Power features behind "...", "Properties", "Permissions" — never forced on screen |

### Emotional Design Principles

1. **Clear > Clever** — No cute animations. Clear labels, obvious affordances, predictable behavior.
2. **Honest feedback always** — Loading shows context. Error shows what went wrong in plain language. Success confirms briefly then gets out of the way.
3. **No support burden** — Every screen accessible to household members must be usable without explanation from the admin.
4. **Quiet when working, clear when not** — System invisible when working. Visible only when user attention is genuinely needed.

## UX Pattern Analysis & Inspiration

### Inspiring Products Analysis: Notion

**What works and we adopt:**
- Sidebar with collapsible page tree, drag & drop, emoji icons, favorites section
- Slash command `/` as universal interface — type anywhere, access everything
- Inline databases as blocks within pages — no artificial content/data separation
- Progressive disclosure — empty page = title + cursor, properties on hover, filters hidden by default
- Drag handle `⋮⋮` on hover for block reorder + context menu
- View switcher as tabs above database (table/kanban/calendar/gallery/timeline)
- No edit mode — click and write directly

**What Notion doesn't do (Devotion's differentiation):**
- No global transversal views (each database is a silo)
- No composable dashboard with widgets
- No simplified mode for non-technical users
- No ambient/kiosk mode for wall displays
- Basic permissions (workspace-level, not block-level)
- No robust offline mode

### Transferable Patterns

| Adopt from Notion | Adapt for Devotion | Invent for Devotion |
|-------------------|-------------------|-------------------|
| Sidebar page tree | Add "Dashboards" section above pages | Simplified view auto-selected by user profile |
| Slash command `/` | Extend: `/capture photo`, `/query overdue`, `/device lights off` | Dashboard widget composer (drag & drop grid) |
| Inline databases | Same — databases are blocks | Global transversal views (cross-DB calendar) |
| Progressive disclosure | Apply to empty databases too: just "Add entry" button | Ambient wall mode: large text, no sidebar, auto-rotation |
| View tabs | Same for local views | Capture FAB on mobile: tap → photo/voice/text |

### Anti-Patterns to Avoid

| Anti-pattern | Rule |
|-------------|------|
| Settings labyrinth | Group settings by context, access from the object itself |
| Feature wall on first launch | Empty workspace + single call-to-action, no 12-step tour |
| Edit/View mode switching | Click and write directly, no "Edit" button |
| Confirmation for everything | Confirm only destructive actions (delete, revoke, encryption change) |
| Hover-only features on touch | Everything accessible via long-press or context menu on mobile |

### Design Inspiration Strategy

Core visual language: **Notion-like with system-level extensions.** Clean whitespace, minimal borders, typography-driven hierarchy, subtle hover states. Devotion diverges where Notion stops: dashboard widgets, ambient display, simplified user views, encryption indicators, device management, capture pipeline. shadcn/ui + Tailwind as component foundation. Dark/light theme follows OS preference. Overall feeling: "this could be Notion, but it does more."

## Design System Foundation

### Design System Choice

**shadcn/ui + Tailwind CSS** — Themeable component system. Components copied into project for full control. Built on Radix UI (accessible, ARIA-compliant). Dark/light theme via CSS variables.

### Component Architecture (3 layers)

```
Layer 1: shadcn/ui primitives (components/ui/)     — installed, not modified
Layer 2: Devotion common (components/common/)       — built from Layer 1, reused across features
Layer 3: Feature components (features/*)            — built from L1+L2, feature-specific
```

**Key shadcn components:** Command (slash palette), Dialog (share, permissions), Popover (property editor, filters), Table (database table view), Calendar (date view), Tabs (view switcher), Toast (confirmations), DropdownMenu (block context menu), Skeleton (loading states).

### Visual Language

- **Palette:** Neutral/monochrome (Notion-like). Color used sparingly: red (destructive/overdue), green (success/paid), amber (warning/pending), blue (links/interactive).
- **Typography:** System font stack (Inter or system-ui). Monospace for code blocks. Scaled up 1.5x for wall display.
- **Spacing:** Default Tailwind density on desktop. Increased padding on mobile (44x44px min touch targets). 1.5x scale on wall display for 2m readability.
- **Theme:** Dark/light follows OS preference. CSS variables in globals.css. No brand color — tool, not brand.

## Defining User Experience

### The Defining Experience

**"One place for everything in your life."** Devotion is the single assistant that handles whatever you throw at it. The defining experience is the confidence that whatever life throws at you, Devotion already has a place for it.

### User Mental Model

The mental model is a **personal secretary, not a software tool.** Users don't think "open block editor" — they think "deal with this invoice" or "what's happening today?" The UX meets users at the need, not at the tool.

| User thinks | Entry point |
|------------|-------------|
| "Deal with this invoice" | Capture (photo → OCR → auto-file) |
| "What's happening today?" | Dashboard (glance) |
| "Add milk to the list" | Quick-add (single input field) |
| "When did we service the boiler?" | Search/Ask (command palette) |
| "Turn off the lights" | Slash command or widget tap |

### Success Criteria

| Criteria | Target |
|----------|--------|
| Dashboard answers "what's going on?" | < 3 seconds, no navigation |
| Capture faster than "later" | < 3 taps photo-to-filed |
| Quick-add is instant | < 2 taps from any screen |
| Search answers questions | Relevant result < 2 seconds |
| Household members self-serve | Any shared task without asking admin |

### Novel vs Established Patterns

Mostly established (Notion blocks, database views, widgets), combined in novel ways:
- **Novel:** Global transversal views, auto-simplified view by user profile, slash commands for system actions (IoT, capture, queries)
- **Teaching strategy:** No explicit teaching. Novel features are discovered naturally or are invisible (simplified view auto-switches by profile).

### The 4 Entry Points

Every user need maps to one of 4 entry points, each accessible from anywhere in ≤ 1 action:

1. **Dashboard (look)** — Home screen. Widgets show today's calendar, pending items, overdue, IoT. Wall display: always visible, no interaction needed.
2. **Capture (act)** — Mobile: FAB bottom-right → Photo/Voice/Text. Desktop: Cmd+N or tray hotkey → quick capture dialog.
3. **Quick-add (act)** — Slash command `/add` or inline input at bottom of list widgets. Type → Enter → done.
4. **Search/Ask (find)** — Cmd+K → command palette. Text search or natural language question (J4). Results filtered by permissions.

## Visual Design Foundation

### Color System

Neutral/monochrome base. Semantic colors for status only.

| Token | Light | Dark | Usage |
|-------|-------|------|-------|
| `--background` | #FFFFFF | #0A0A0A | Page background |
| `--foreground` | #0A0A0A | #FAFAFA | Primary text |
| `--muted` | #F5F5F5 | #1A1A1A | Subtle backgrounds (hover, sidebar, code) |
| `--muted-foreground` | #737373 | #A3A3A3 | Secondary text, placeholders |
| `--border` | #E5E5E5 | #262626 | Dividers, card borders |
| `--destructive` | #EF4444 | #DC2626 | Delete, overdue, errors |
| `--success` | #22C55E | #16A34A | Paid, completed, online |
| `--warning` | #F59E0B | #D97706 | Pending, low-confidence |
| `--accent` | #3B82F6 | #60A5FA | Links, selected, interactive |

**Rules:** Whitespace separates, not color. Two text tones only (foreground + muted). Semantic colors on badges/icons only, never large fills. Borders used sparingly.

### Typography System

**Fonts:** Inter (primary), JetBrains Mono (code). System fallbacks.

| Element | Size | Weight | Line-height |
|---------|------|--------|-------------|
| Page title | 2.25rem | 700 | 1.2 |
| H1 | 1.875rem | 700 | 1.3 |
| H2 | 1.5rem | 600 | 1.35 |
| H3 | 1.25rem | 600 | 1.4 |
| Body | 1rem | 400 | 1.7 |
| Small | 0.875rem | 400 | 1.5 |
| Caption | 0.75rem | 500 | 1.4 |

Body line-height 1.7 creates the airy feel. Wall display scales all sizes 1.5x.

### Spacing & Layout

**Base unit: 4px.** Airy feel via generous spacing between blocks (16px), sections (24px), page margins (48px).

| Context | Layout | Max width |
|---------|--------|-----------|
| Text page | Single column, centered | 720px |
| Database view | Full width minus sidebar | Stretch |
| Dashboard | 12-column widget grid | Full viewport |
| Sidebar | Fixed left panel | 240px (collapsible) |
| Mobile | Single column, no sidebar | Full viewport, 16px padding |
| Wall display | Widget grid, larger gaps | Full viewport, 32px padding |

### Accessibility

- Contrast: WCAG AA minimum (4.5:1 body, 3:1 large text)
- Touch targets: 44x44px min mobile, 66x66px wall display
- Focus: 2px accent outline on all interactive elements
- Motion: `prefers-reduced-motion` respected, max 150ms transitions
- Sizing: All `rem`, respects browser font preference
- Color independence: Status always icon + text, never color alone

## Design Direction

### Chosen Direction

**Notion-like, airy, neutral** — 4 layout contexts adapting the same visual language to different screens. Specific details (bottom nav tabs, sidebar sections, widget arrangement) refined during implementation based on actual usage.

### Layout Specifications

- **Desktop (≥1200px):** Left sidebar (240px, collapsible) + centered content (720px text, full width DB/dashboard). Keyboard-centric.
- **Mobile (<768px):** No sidebar, bottom nav, card-based single column. FAB for capture. Touch-first.
- **Wall display (768-1200px):** Widget grid, no sidebar, no chrome. 1.5x text scale, ambient auto-refresh. Basic touch only.
- **Dashboard (any size):** 12-column responsive grid, variable widget sizes (1x1 to 2x2), inline quick-add in list widgets.

### Design Principles Applied

| Principle | Layout manifestation |
|-----------|---------------------|
| Dashboard is home | Desktop opens to dashboard. Mobile default = dashboard. Wall display IS dashboard. |
| Capture beats organize | FAB on mobile, Cmd+N on desktop. ≤ 1 action away. |
| Show, don't ask | Widgets auto-populate. Empty state = single "Create first database" prompt. |
| Complexity is earned | Sidebar = pages only. Properties/filters/permissions behind contextual menus. |
| Clear > Clever | Subtle 150ms transitions only. No animations, parallax, or shimmer loops. |

Bottom nav tabs, sidebar sections, and widget defaults determined during J1 implementation.

## User Journey Flows

### Flow 1: First Launch — Empty State to First Database

Entry: User opens Devotion → empty dashboard → single prompt "Create your first database" → name it → choose template or blank → database created, table view opens → "+ New entry" → first entry saved → sidebar + dashboard update.

**Rules:** One CTA in empty state. No setup wizard. Templates available but "blank" is first option. View opens immediately after creation.

### Flow 2: Block Editor — Writing a Page

Entry: Open page → title + cursor → type text (auto-creates text block) or type `/` (command palette) → select block type → block inserted. Drag handle `⋮⋮` on hover for reorder + context menu. Floating toolbar on text selection (bold, italic, link). Auto-save debounced 500ms, no save button.

### Flow 3: Database — Creating and Managing Entries

Entry: Open database → table view default. "+ New" creates inline row (type directly in table). Click title opens full page. View tabs switch instantly (table/kanban/calendar/gallery/timeline). Filter/Sort/Properties are popovers, not pages. Semantic tags and decorators under "Advanced" expandable section.

### Flow 4: Dashboard — Glancing and Interacting

Entry: Open app → dashboard home. Useful without interaction (wall display case). List widgets have inline quick-add input. IoT widgets toggle inline. Calendar/list widgets navigate to full view on tap. "+ Widget" button opens picker (type + data source).

### Flow 5: Permission Sharing

Entry: Click "Share" (top-right) → dialog with 3 modes: "Share with household" (one click preset), specific user (dropdown + role), external link (generate + copy with expiry). No Zanzibar jargon — "Editor — can edit", "Viewer — can view".

### Journey Patterns

| Pattern | Rule |
|---------|------|
| Entry points | Every flow ≤ 1 action from dashboard |
| Inline creation | New entries inline, never via modal |
| Popovers over modals | Modals only for destructive confirmations + share dialog |
| Instant feedback | Visible result within 200ms, toast for confirmations |
| Progressive disclosure | Basic visible, advanced behind expandable sections |
| Auto-save | No save button anywhere, debounced auto-save |
| Same data, different views | View switching instant, no reload |

### Flow Optimization Principles

1. Minimize taps to value — fewest steps to goal
2. No dead ends — every screen has a clear next action
3. Context preservation — sub-views never lose parent context
4. Offline-aware feedback — "Saved (will sync)" locally, "Not available offline" for server-only actions

## Component Strategy

### shadcn/ui Coverage (Layer 1)

Button, Input, Dialog, Popover, DropdownMenu, Command, Tabs, Table, Calendar, Toast, Accordion, Skeleton, Badge, Tooltip, ScrollArea, Separator — installed as-is, not modified.

### Custom Devotion Components (Layer 2 — reusable)

| Component | Purpose | Milestone |
|-----------|---------|-----------|
| `BlockRenderer` | Renders any block by type (switch on block.type) | J1 |
| `BlockHandle` | Drag handle `⋮⋮` with context menu on hover | J1 |
| `SlashCommandMenu` | Extended `/` command palette (blocks + system commands) | J1 |
| `FloatingToolbar` | Inline text formatting on selection | J1 |
| `PropertyEditor` | Database property management with type picker | J1 |
| `ViewSwitcher` | Tabs for table/kanban/calendar/gallery/timeline | J1 |
| `InlineNewRow` | Inline row creation at bottom of table | J1 |
| `ShareDialog` | 3-mode sharing (household preset, user picker, link) | J1 |
| `StatusBadge` | Colored badge + icon for status (paid, overdue, pending) | J1 |
| `EncryptionIndicator` | Encryption tier icon in header | J1 |
| `SyncStatus` | Online/syncing/offline indicator | J1 |
| `DashboardGrid` | 12-column responsive widget grid with drag-and-drop | J1 |
| `WidgetFrame` | Widget container with header + config | J1 |
| `QuickAddInput` | Inline input at bottom of list widgets | J1 |
| `EmptyState` | Contextual empty state with single CTA | J1 |

### Feature Components (Layer 3 — future milestones)

| Component | Milestone |
|-----------|-----------|
| `KanbanColumn`, `KanbanCard` | J1 |
| `CalendarGrid`, `CalendarEvent` | J1 |
| `GalleryCard`, `TimelineRow` | J1 |
| `GlobalCalendarView` | J2 |
| `CaptureCamera`, `CaptureVoice`, `CaptureValidation` | J3 |
| `LLMQueryBar`, `WorkflowEditor` | J4 |
| `IoTWidget` | J6 |
| `DevicePairingFlow` | J1 |

### Key Component Specs

**BlockRenderer:** Switch on `block.type` → renders appropriate component. States: default, hover (shows handle), selected (blue outline), dragging (opacity 0.5), editing (cursor inside). Adding a block type = one component + register in switch.

**DashboardGrid:** CSS Grid `repeat(12, 1fr)`. Widgets span NxM cells. Edit mode: resize handles + drag + grid lines visible. Mobile: single column stack. Wall: 1.5x gaps.

**ShareDialog:** Three sections — "Share with household" (one-click, most prominent), "Add people" (user + role picker), "Share via link" (generate + copy + expiry). No Zanzibar jargon.

## UX Consistency Patterns

### Button Hierarchy

- **Primary** (solid bg): one per screen max, main action. Rightmost in groups.
- **Secondary** (outline): supporting actions alongside primary.
- **Ghost** (no border/bg): tertiary, toolbars. Filter, Sort, Properties.
- **Destructive** (red): irreversible only, requires confirmation dialog.
- **Icon-only** (ghost + icon): dense UIs, toolbars, drag handles.
- No "Are you sure?" for non-destructive actions.

### Feedback Patterns

- **Success:** Toast bottom-right, 3s auto-dismiss. Non-blocking.
- **Error:** Toast persistent until dismissed. Says what happened + what to do.
- **Warning:** Toast 5s (low confidence, sync delay).
- **Loading:** Skeleton in-place matching expected content shape. No full-page spinner.
- **Offline:** Persistent subtle banner top of screen until reconnected.
- **Sync:** SyncStatus indicator in status bar while syncing.

### Form Patterns

- Validation inline on blur. Red border + error message below field.
- Auto-save in editor (debounced 500ms). No save button.
- Most creation is inline (table row, quick-add). Full forms only for complex creation (database schema, device registration).

### Navigation Patterns

- Sidebar page tree (click to navigate, chevron to expand/collapse).
- Breadcrumbs above content, each segment clickable.
- `Cmd+K` global command palette. `/` in-editor slash menu.
- URL reflects state. Deep linking works. Back button works.
- Dashboard ≤ 1 click away from any screen.

### Modal & Overlay Patterns

- **Popover:** Default for secondary UI (filters, sorts, menus). Click outside or Escape to dismiss.
- **Dialog:** Rare — Share and destructive confirmations only.
- **Drawer (mobile):** Same as popover, bottom sheet, swipe down to dismiss.
- **Toast:** Feedback. Auto-dismiss or X.
- No full-page overlays. Ever.

### Empty State Patterns

One CTA per empty state. Neutral tone, no sad faces. Informs why empty + what to do.

### Keyboard Shortcuts

`Cmd+K` search, `Cmd+N` capture, `Cmd+/` sidebar toggle, `/` slash menu, `Escape` close/deselect, `Cmd+Z`/`Cmd+Shift+Z` undo/redo. All discoverable in command palette.

## Responsive Design & Accessibility

### Breakpoints

| Breakpoint | Devices | Key Changes |
|-----------|---------|------------|
| ≥ 1200px (Desktop) | Laptops, monitors | Sidebar visible, keyboard shortcuts, drag handles on hover |
| 768–1199px (Tablet/Wall) | iPads, wall displays | No sidebar (hamburger), touch-optimized, wall: 1.5x font + 66px targets |
| < 768px (Mobile) | Phones | Bottom nav, FAB capture, card views instead of tables, bottom drawer instead of popovers |

### Mobile Adaptations

- Database table → card list (title + key properties). Kanban → swipeable columns. Calendar → month view.
- Block editor: floating toolbar anchored at bottom (above keyboard), `+` button for block types (not `/`), long-press for drag and context menu.
- Popovers become bottom drawers (swipe to dismiss).

### Wall Display

No sidebar, no chrome. Clock header. Widget grid with 32px gaps. 1.5x text scale. 66px touch targets. Auto-refresh via subscriptions. Device token auto-auth. Kiosk fullscreen.

### Accessibility (WCAG 2.1 AA)

- Contrast: 4.5:1 body, 3:1 large text.
- Keyboard: all interactive elements reachable via Tab, logical order.
- Focus: 2px accent outline, never removed without replacement.
- Semantic HTML: `<nav>`, `<main>`, `<button>`, `<dialog>`. No div-based interactive elements.
- ARIA: labels on icon-only buttons, live regions for toasts.
- Color independence: status = icon + text + color, never color alone.
- Font: all rem, layout works at 200% zoom.
- Touch: 44px mobile, 66px wall, adequate spacing.
- Motion: `prefers-reduced-motion` respected, transitions ≤ 150ms.

### Testing

- Automated: axe-core in CI (every build), Playwright responsive tests at 3 breakpoints.
- Manual: keyboard navigation per feature, VoiceOver per major release, real device (iPhone, Android, iPad) per release, wall tablet per dashboard change.
