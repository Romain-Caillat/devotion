# Deferred Work — Post-MVP / Future Epics

Items identified during Epic 1 gap analysis (2026-04-11) that are deferred to later milestones.

## Deferred from: story-4-4-guest-access-via-shared-links (2026-05-28)

- **Granular entry-level scope picker UI.** The backend `share_tokens.scoped_blocks UUID[]` + `can_guest_access` already support arbitrary multi-block scope; v1's `<ShareDialog>` only mints whole-block scope (`[object_id]`). The PRD Journey-3 "select specific entries" picker is deferred.
- **Custom expiry date-picker.** v1 ships presets (1h / 24h / 48h / 7d / 30d). A free-form date-time picker is deferred.
- **Commenter / editor share links.** v1 links are always `viewer` (read-only, FR38). The `share_tokens.relation` column carries the value so a future story can add write-capable links without a migration; the `<GuestView>` write path + `allowed_actions` enforcement land then.
- **Full audit-log database (FR76).** Story 4.4 ships only `share_tokens.last_used_at` + `tracing::info!` (`share_token.minted/.access/.rejected/.revoked`). The first-class write-protected queryable audit log is Story 4.8.
- **`/api/blocks/*` REST strict-auth gate flip + full per-resolver User-path GraphQL gate.** Still Story 4.3b'. Story 4.4 gates ONLY the guest-consumed GraphQL read resolvers (additive, no-op for User callers). A guest never hits `/api/blocks/*` (read is GraphQL; there are no guest writes by UX).
- **Guest file / signed-URL access.** Story 4.9 owns signed-URL file access. A shared page with an image attachment shows a broken/placeholder image for a guest in v1; the `/api/files/*` route gating against the share-token scope is 4.9's job.
- **Rate-limit on `POST /api/share-tokens`.** Same trusted-LAN posture as the deferred login (4.1) + grant (4.3) rate-limits.
- **In-flight guest-subscription kill on revoke.** When an owner revokes a link, an already-open `block_changed` WS for that guest keeps its scope-filter (scope is unchanged by revocation). The guest's NEXT HTTP query 401s → `<GuestLinkExpired>` tears down the page (and the subscription). A dedicated live-revocation kill is deferred (parallel of the 4.3 `permissionChanged` channel).
- **Deep per-cell read-only across the 4 non-Table DB views.** `readOnly` is threaded into all 5 DB view children and guards their create/drag/cell-commit handlers; `<TableView>` additionally hides its inline `+ New` affordance. Comprehensive per-cell read-only chrome (disabling every cell editor's affordance, not just guarding the commit) across Kanban/Calendar/Gallery/Timeline is a refinement. The robust enforcement is the 4.3b' REST write gate, which 404s guest writes server-side regardless of UI.
- **Encryption-tier intersection for guest links.** Story 4.7. A guest link to a Level-1 (zero-knowledge) block would need the tier ceiling; v1 guest links are only meaningful for Level-2/3 content.
- **`<DatabaseView>` guest entry-click containment.** A guest clicking into a DB entry may route to `/page/{id}` (outside the guest surface → `/login`). No data leak (the backend gate 404s out-of-scope reads), but the UX could keep navigation inside `/share/:token/block/:id`. Deferred.


## Plate.js v53 migration analysis (added 2026-04-27)

**Current**: `platejs@52.3.21`, `@platejs/yjs@52.3.10` — **Latest**: `53.0.0` (published 2026-04-23, 48 packages bumped together).

### Net-new features in v53 (worth tracking)

- **`@platejs/tabbable` (new plugin)** — Tab navigation into/out of void nodes. Would improve a11y for our custom inline blocks (DateCell, page-link, mention chip) where Tab currently doesn't escape cleanly.
- **`@platejs/footnote` (new plugin)** — `FootnoteReferencePlugin` + `FootnoteDefinitionPlugin` + `FootnoteInputPlugin`, with inline `[^` combobox insertion. Out of scope today; relevant if we ship knowledge-base pages.
- **`@platejs/code-drawing` (new plugin)** — PlantUML / Graphviz / Flowchart / Mermaid via codemirror. Could make the editor a credible spot for inline tech-note diagrams; revisit during Story 1.15 (media-and-embeds) follow-up.
- **`@platejs/toc` active section state** — `useTocElementState` exposes the heading currently in viewport; our TOC plugin could underline the active section without custom scroll-spy code.
- **`@platejs/core` `lift` rule action + `useNavigationHighlight(path)`** — finer-grained break/delete rules on blocks, plus a hook for navigation-feedback highlights.

### Breaking changes (the actual migration cost)

- **`@platejs/autoformat` deprecated.** Markdown shortcuts now live as `inputRules` on each feature plugin; `AutoformatPlugin` becomes an inert stub. **Forces a rewrite of `front/src/components/editor/plugins/autoformat-kit.tsx`** — every rule deménages vers le plugin propriétaire (basic-blocks, list, etc.). Migration is documented but non-trivial. **Single biggest cost item.**
- **`@platejs/markdown` round-trip changes.** Blockquotes serialize as nested block children (paragraphs, lists) instead of `\n`-packed flat text; bare URL links serialize as bare URLs not `[url](url)`; image `title` derives from `node.title`; footnotes round-trip as real nodes. Will break our markdown serialization snapshots (`PlateEditor.tsx::valueToHtml` is hand-rolled and unaffected, but `MarkdownPlugin.markdown.serialize()` callers are).
- **`@platejs/table`** — second `Cmd+A` in a table now selects the whole document (Notion-like, probably desired).
- **`@platejs/code-block`** — Backspace at start of first code line stays in block; empty inner line merges instead of unwrapping. Trivial UX hardening.
- **`@platejs/date`** — canonical `YYYY-MM-DD` storage with legacy text fallback. We currently store ISO-8601 with `Z` suffix; needs a round-trip test before upgrading.

### What did NOT change materially

- **`@platejs/yjs`** — tarball 43.66KB → 43.65KB, identical deps (`yjs`, `y-protocols`, `@slate-yjs/core`). The "Yjs (New)" badge on platejs.org documents the existing plugin, not a release. Our `CollabKit.tsx` Custom Provider remains the right architecture (Hocuspocus is Node-based and conflicts with our self-hosted Rust mono-stack core value).
- `@platejs/ai`, `/callout`, `/dnd`, `/emoji`, `/floating`, `/indent`, `/mention`, `/selection` — version bumped, content unchanged.

### Recommendation

**Defer to a dedicated story `1.x: Plate v53 migration`**, scheduled when we already touch kits/UI (likely alongside Story 1.16 "Advanced Blocks" polish or whenever Plate publishes 54). Migration order:

1. Bump all 48 `@platejs/*` packages + `platejs` to `53.x` in lockstep (they share a release graph; mixing majors is unsupported).
2. Rewrite `autoformat-kit.tsx` — port each rule to its owning plugin's `inputRules`.
3. Re-baseline markdown snapshots (`MarkdownPlugin` round-trip on fixtures).
4. Smoke-test Yjs collab (no API change expected, but the upstream Slate bump in `@platejs/slate` is a regression vector).
5. Add `TabbableKit` to `DevotionEditorKit` — a11y win, low risk.

**Do not migrate piecemeal.** Plate releases the whole graph as one major; a partial bump leaves stale peer ranges and breaks at runtime.

## Performance quick-wins (added 2026-04-27 — perf review, story-independent)

These are low-cost optimisations that don't need a dedicated story; pick them up during any polish window. Larger perf items are inlined into the relevant upcoming stories (2.9 subscription parent_id, 2.10 TableView virtualisation, 3.1-3.3 code-splitting + query batching, 8.1 SSE streaming, 10.1 IndexedDB Yjs).

- **`network-only` → `cache-and-network` GraphQL request policy.** Already noted in Calendar review deferrals; the current pin trades stale-after-back-navigation for an extra round-trip on every page mount. Long-term: keep `cache-first` (or `cache-and-network`) and invalidate touched typenames in a custom urql exchange after each REST mutation. [front/src/lib/api.ts:228-368]
- **`React.memo` on per-row/per-card view children.** `KanbanCard`, `GalleryCard`, `EntryChip` (CalendarGrid), and Timeline bars all re-render whenever their parent re-renders, even when their props are reference-stable. Wrap in `React.memo` with a shallow prop check; gain is largest on Kanban with many cards visible.
- **CSS `contain: layout paint` on view containers.** Free, supported everywhere; prevents browser-side recalc cascades when a single cell or chip mutates. Apply to `.view-container`, `.kanban-column`, `.calendar-cell`, `.editor-container`.
- **Plate plugin lazy-loading audit.** `front/src/features/editor/plate-editor-kit.ts` imports ~30 `@platejs/*` plugins eagerly. Heavy/rare ones (math, table, toc, mention, synced-block, template-button, bookmark) can be loaded on first slash-menu open. Bundle the audit with Story 3.1 code-splitting work.
  - **Story 3.1 audit (2026-04-28):** Confirmed architectural blocker. Plate's `usePlateEditor({ plugins })` constructs the editor schema once at mount; runtime plugin registration would require either (a) a dynamic-import-on-first-keystroke pattern with editor remount (loses focus / undo history) OR (b) Plate-side support for hot plugin attachment (not in v52 / v53 API). Story 3.1's route-level split alone reduces the initial chunk by ~75 % (1248 kB → < 250 kB target), which closes NFR7 without touching the editor kit. Re-evaluate when Plate ships dynamic-plugin support OR alongside the v53 migration in `_bmad-output/implementation-artifacts/deferred-work.md` (Plate.js v53 migration analysis, top of file).
- **Editor architecture context for Plate work.** The runtime is 100% upstream Plate (`platejs` + `@platejs/*` packages, never forked); the customisation surface is `front/src/components/editor/plugins/` (53 kit files, glue between Plate plugins and UI) and `front/src/components/ui/` (108 components, scaffolded from Plate's shadcn registry per `front/components.json`'s `@platejs` registry → `https://platejs.org/r/{name}`, then owned). When upgrading Plate, expect churn in kits/UI but not in business logic.


## Deferred from: code review of story-3-5-multiple-dashboard-pages (2026-04-29)

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) on a curated Story 3.5-only diff. Patch items live as checked `### Review Findings` bullets in the story file; this list is the `defer` bucket — pre-existing carryovers or out-of-scope polish.

- **`navigator.clipboard?.writeText(...)` is fire-and-forget with no error feedback** [front/src/features/sidebar/SidebarSection.tsx:181-188 + front/src/features/sidebar/PageTree.tsx:328-335] — Verbatim mirror across both surfaces. On insecure contexts / Safari permission denial / older browsers the user clicks `Copy link` and gets no signal. Cross-cutting clipboard-feedback pass deferred so both surfaces evolve together.
- **`Copy link` menu item is unconditional with no `onCopyLink?` opt-out** [front/src/features/sidebar/SidebarSection.tsx:181-191] — Same posture as PageTree. Future caller wrapping a row in a context menu gets `Copy link` for free with no way to suppress. Intentional today; revisit if a future section needs to opt out.
- **`createLabel` naive singularization** [front/src/features/sidebar/SidebarSection.tsx:93] — `title.toLowerCase().replace(/s$/, '')` works for `"Dashboards" → "dashboard"`. Future titles (`"Status"`, `"News"`, `"Series"`, localised strings) break. Type-level concern; no runtime bug today. Promote to a lookup table or an explicit `createLabel?: string` prop when needed.
- **`handleRenamePage` `/page/${id}` fallback is wrong for non-page kinds** [front/src/App.tsx:282] — Realtime DELETE between context-menu open and Rename click takes the legacy fallback and routes to `/page/{id}` (404) for a deleted dashboard. Spec AC3.1 explicitly accepts the fallback; better UX = typed-noun toast `"Dashboard not found"` + no navigation. Polish.
- **`Sidebar.test.tsx` `Object.defineProperty(navigator, 'clipboard', ...)` lacks `afterEach` restore** [front/src/features/sidebar/Sidebar.test.tsx:127-134] — No leak today (no other test in the file touches clipboard), but the pattern invites pollution if a later test installs its own mock or asserts on absence.
- **Favorites-section negative context-menu test relies on DOM walking** [front/src/features/sidebar/Sidebar.test.tsx:217-225] — `favoritesHeader.closest('div')?.parentElement` brittle to markup changes; negative-only test, can only fail one direction.
- **`pages.find` lookup re-runs every render; `handleRenamePage` re-creates on every `pages` change** [front/src/App.tsx:295] — Pre-existing pattern (`handleSelectPage` identical). Re-render churn risk on dashboards with high realtime traffic; not a correctness issue.
- **Asymmetric remount: Favorites/Recent lose collapsed state when their list briefly empties; Dashboards keeps it (always-mounted)** [front/src/features/sidebar/Sidebar.tsx:133-152] — Pre-existing 3.1 behaviour for Favorites/Recent. Story 3.5 highlights the asymmetry by always-mounting Dashboards. Cosmetic.
- **Section `+` doesn't auto-expand a collapsed section after invoking `onCreate`** [front/src/features/sidebar/SidebarSection.tsx:74,124] — User collapses Dashboards, clicks `+`, new dashboard created, route navigates, but section stays collapsed. User has to re-expand manually next visit. UX polish.

## Deferred from: story-3-5-multiple-dashboard-pages (2026-04-29)

- **Dashboard drag-reorder in the sidebar.** `App.tsx::handleMovePage` continues to bail with `"Dashboards cannot be moved yet"` (parallel of the same posture for collections). Story 3.5 left dashboards listing in `parent_id NULLS FIRST, sort_order ASC` order from `list_page_tree` (creation order in practice, since all dashboards default to `sort_order = 0`). The natural follow-up is a single top-level reorder story that handles **pages + collections + dashboards** uniformly — splitting per-kind would 3× the surface for the same `move_block` primitive.
- **`duplicate_dashboard` service + REST endpoint.** Backend `duplicate_page` (and `block_service::duplicate_page`) hard-rejects non-page kinds; Story 3.5's sidebar context menu omits `Duplicate` for that reason. A working duplicate would have to walk `properties.layout`, mint fresh widget UUIDs (so the clone's widgets don't alias the source's ids), and re-validate per-type config. Surfaces with no user pull yet — defer until someone asks.
- **`<DatabaseView>` `location.state.focusTitle` integration.** Story 3.5's `App.tsx::handleRenamePage` dispatch fix now correctly routes a collection's Rename to `/database/{id}` with `state: { focusTitle: true }`, but `<DatabaseView>` never wired the consumer side that `<PageView>` and `<DashboardView>` ship. The route lands; the title input doesn't auto-focus. Trivial parallel of the existing `<DashboardView>` plumbing (`useEffect` watching `location.state.focusTitle`, focus the title `<input>`'s ref) — defer because no AC owns it.

## Deferred from: code review of story-3-4-widget-drag-resize-and-layout-editing (2026-04-29)

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor) + Chrome MCP smoke. Patch items live as checked `### Review Findings` bullets in the story file; this list is the `defer` bucket — pre-existing carryovers or out-of-scope polish.

- **`add_widget` calls `lock_block_in_tx` twice** [back/src/services/widget_service.rs] — pre-existing 3.2 smell flagged in deferred-work; second lock is a no-op on the already-locked row. NIT.
- **One malformed entry collapses the entire layout via `read_layout`** [back/src/services/widget_service.rs] — `serde_json::from_value::<Vec<WidgetLayoutEntry>>` is all-or-nothing; pre-existing 3.2 corruption-recovery posture.
- **`useGridGeometry` recomputes on `window.resize` only, not on container resize** [front/src/features/dashboard/useGridGeometry.ts] — sidebar toggles or modal opens don't trigger window.resize so cellWidth can drift. ResizeObserver would close the gap.
- **Snap math edge bug at stale `(x=10, w=1)` widgets** [front/src/features/dashboard/useGridGeometry.ts] — `Math.floor((12 - current.x) / 3)` returns 0 for x=10, then `Math.max(1, 0) = 1` lets a server-invalid resize round-trip. Only manifests on legacy rows that the new validator now rejects.
- **`useStateRef` exported but never used** [front/src/features/dashboard/useGridGeometry.ts] — dead-code helper; remove on next polish pass.
- **Resize drag has no visual preview during the gesture** [front/src/features/dashboard/WidgetFrame.tsx] — only the body drag uses `transform`; the resize-handle drag commits on release with no per-tick visual change. UX polish; the snap commits correctly. AC7.3 was already deferred for the move-ghost; same family.
- **`x ∈ {10, 11}` cap is unreachable for any `w ≥ 1` widget** [back/src/services/block_service.rs] — `validate_geometry_fields` keeps `x ≤ 11` AND `x + w*3 ≤ 12`; the latter is strictly tighter for `w ≥ 1`. Document or drop the redundant cap.
- **Defence-in-depth `validate_layout_value` per-type config check overlaps `validate_new_widget`** [back/src/services/block_service.rs + widget_service.rs] — ~200 lines duplicated; same Story 3.3 carryover. Refactor pass.
- **`MAX_TEXT_MARKDOWN_BYTES = chars × 4` is a tautology under UTF-8** [back/src/services/block_service.rs + widget_service.rs] — UTF-8 ≤ 4 bytes/codepoint, so the byte cap can never fire after the codepoint cap.
- **Unreachable `(_, None)` arm in metrics `property` validator** [back/src/services/block_service.rs] — `cfg.contains_key("property")` is checked above so `cfg.get("property")` is always `Some(_)`.
- **`PatchLayoutBody` accepts empty `widgets: []` and runs a wasted locked-tx round-trip** [back/src/services/widget_service.rs] — Empty PATCH bumps `version` but mutates nothing; mirrors Story 3.3 `patch_widget`'s no-op posture.
- **No size cap on `PatchLayoutBody.widgets` Vec** [back/src/api/rest/blocks.rs] — A malicious client can send 1M entries; soft DoS surface. Cap to ≤ 64 (per dashboard widget cap).
- **`network-only` request policy carryover** [front/src/lib/api.ts] — pre-existing 2.4 posture.
- **`searchCollectionEntries` has no cancellation** [front/src/lib/api.ts] — pre-existing 2.10.
- **`getBlocksByIds` bypasses urql cache (`network-only`) on every render** [front/src/lib/api.ts] — pre-existing 3.2.
- **`patchWidget` Option<Option<Uuid>> doesn't trim/validate empty strings** [back/src/api/rest/blocks.rs] — pre-existing 3.2/3.3.
- **`addWidget` API client has no UUID validation** [front/src/lib/api.ts] — pre-existing 3.2.
- **`patchWidget` body `{}` hits the server with no-op** [front/src/lib/api.ts] — pre-existing 3.3 (intentional per the no-op posture).
- **`tabIndex={0}` on `<section>` plus two focusable buttons inside means three Tab stops per widget** [front/src/features/dashboard/WidgetFrame.tsx] — UX polish; the keyboard hint hides this complexity.
- **`aria-live="polite"` on every widget `<section>` causes a chorus of announcements** [front/src/features/dashboard/WidgetFrame.tsx] — should hoist to a single `<div role="status">` in `<DashboardView>`.
- **`gridAutoRows: 120px` × `grid-cols-1` mobile flow stacks 4×4 widgets into 480px slabs** [front/src/features/dashboard/DashboardGrid.tsx] — mobile single-column flow already deferred to its own story; ties into "mobile drag/resize" deferral.
- **AC7.3 drag-ghost overlay missing — `onDragMove` handler not wired** [front/src/features/dashboard/DashboardGrid.tsx] — half-done state cleaned up via the patch above; full ghost overlay is the deferred-work item.
- **AC9.3 missing tests — Tab-lands-first-widget and aria-live-update assertions** — frontend keyboard tests cover the click+key path but not the tab-through-DOM-order or the aria-label-update-on-move. Add when EditMode.keyboard.test.tsx file is split out from WidgetFrame.test.tsx.
- **AC10.3 missing tests — geometry-change-leaves-entries + Done-non-NOT-FOUND-stays-in-edit-mode** — code paths are correct (verified live via Chrome MCP) but the named tests are not present. Add on next polish.
- **AC13 frontend coverage misses ~5 named tests** — DashboardGrid dnd-event simulations (2), WidgetFrame keyboard (2), DashboardView edit-mode (2). Behavioural surface partially covered through overlap; the named coverage targets are acceptance polish.

---

## Deferred from: story-3-6-wall-display-mode (2026-04-29)

- **Device-token auto-auth + restricted-device permission filter on `/wall/:id`** (Epic 4) — when Epic 4 ships the `devices` table + `CallerIdentity::DeviceLevel::Restricted` + `allowed_dashboards`, the wall route must reject devices whose token does not list the requested dashboard id (return 404 per architecture's "information disclosure: 404 for inaccessible objects" rule). The current Story 3.6 posture (anyone with the URL renders the dashboard read-only) is the same as the rest of the unauthenticated API surface (Story 2.2 review explicitly accepted this for ALL routes) and is intentionally accepted for v1.
- **`subscribeBlockChanged` permission filtering** (Epic 4 — pre-existing TODO) — `back/src/api/graphql/mod.rs:513` already names Epic 4 as the home for the `block_changed` subscription's permission filter. Story 3.6 just confirms the wall display surface inherits the same exposure as `/dashboard/:id`. No regression introduced; wall mode does not change the subscription pipe.
- **Wall-aware entry detail view (`/wall/entry/:id`).** The epic AC mentioned "open detail" tap interactions; suppressing calendar-chip + list-row navigation in wall mode is the v1 posture. A chromeless entry view (read-only layout, scoped to entries the wall device can read) is the natural follow-up — pairs cleanly with Epic 4 device-token gating because navigation guarantees become safe once `allowed_databases` is enforceable.
- **IoT toggle widget tap interactions.** When IoT widgets land (Epic 6 / J2 milestone per PRD), they own their own wall-mode tap surface (toggle a light, open/close a relay). Out of Epic 3 scope; no widget type exists today.
- **Per-tablet wake-lock + screen-saver bypass.** Long-running wall display on iOS/Android needs `navigator.wakeLock?.request('screen')` to keep the display on. Browser support is uneven (Safari iOS supports it via PWA installation prompt; Firefox does not). Cosmetic for v1; defer until a real iPad is mounted on a stand and the screen-off problem is reported.
- **NFR22 compliance for standard-mode `<QuickAddInput>` (44 px touch target floor).** Story 3.6 leaves standard-mode height byte-identical (no `min-h` added when `wallMode === false`). The 44 px mobile floor compliance is a cross-cutting concern that should land in a dedicated NFR22 polish pass touching every interactive element below 44 px (`<QuickAddInput>` is one of several). Out of scope here to keep the wall-mode story tightly scoped.

## Deferred from: code review of story-4-2-permission-graph-and-inheritance (2026-04-29)

3-layer adversarial review on the Story 4.2 diff. ~30 raw findings → 4 patches applied (H1 child-parent rewrite, H2 cycle test, M1 `#[repr(u8)]` on Relation, M3 preserve canonical SQL id on add_tuple) + 3 new tests (cycle, move_page hook, child-parent rewrite) / 12 deferred / 5 dismissed.

### Defer

- **Block-creation paths beyond the auto-owner trio (`create_entry`, `duplicate_page`, content-block inserts inside Plate, etc.) do NOT mirror new blocks into the in-memory graph.** Real gap (B2). Manifests once Story 4.3 wires the strict-auth gate: an entry created in a database the user owns will fail `can_access(user, entry, Editor)` because `parents[entry]` is missing in the graph, even though the SQL row's `parent_id` is set. Repaired by `build_from_db` on next reboot. Defer to Story 4.3 as part of "extend every `db::blocks::create_block` call site to take `Option<&PermissionGraph>` and mirror into the graph". The same Story 4.3 PR introduces the strict-auth gate that triggers the bug, so they must land together.
- **`restore_page` does NOT call `graph.add_block` after the SQL UPDATE.** Real gap (B3) — the spec narrative claimed it does but no such call was wired. Same downstream effect as B2: a restored block has no graph entry until the next reboot's `build_from_db`. Defer alongside B2 to Story 4.3's wider mirroring sweep.
- **`set_owner_on_create` failure leaves the block with no owner tuple.** Dev-acknowledged design choice (Task 7.1: "log error but do NOT roll back the block — the block exists with no tuple, recoverable"). Concrete recovery: Story 4.3's retroactive backfill assigns orphan blocks to the bootstrap user as `owner`. Document explicitly in 4.3's spec as a load-bearing dependency.
- **`granted_by` has no FK on `users(id)`.** Migration 008 line 28 makes `granted_by UUID` (no REFERENCES). When Story 4.x ships user deletion, every tuple granted by the deleted user keeps a dangling pointer; Story 4.3's recursive cascade-revoke walks `granted_by` and skips dead ones gracefully today, but the schema is loose. Add `REFERENCES users(id) ON DELETE SET NULL` in a 4.3+ migration once user deletion is a real surface.
- **`permissions.subject_id` for `subject_type='group'` has no FK on `groups(id)`.** When groups land for real (4.3 / 4.5), tuples referencing now-missing groups silently treat the group as having zero members. Add an explicit cleanup hook (`DELETE FROM permissions WHERE subject_type='group' AND subject_id = $1`) when group hard-delete is exposed.
- **No end-to-end test asserting `create_page(child)` populates the graph.** The current `set_owner_on_create_grants_inheritance_to_children` test scaffolds the parent-child relationship manually with `graph.add_block(child, Some(parent))`. A true end-to-end test that goes through `create_page` and asserts inheritance through child blocks would surface B2. Add when Story 4.3 lands the broader mirroring sweep.
- **`MAX_DEPTH = 64` magic number.** Lives in `permission_service.rs:41`. Doc comment exists; consider promoting to a `const` referenced from architecture.md so a future rationale change auto-propagates.
- **`#![allow(dead_code)]` at the module level on `permission_service.rs`.** Hides genuine dead code from future stories. Replace with per-fn `#[allow(dead_code)]` when Story 4.3 consumes most of the surface.
- **`tracing::info!` in `build_from_db` pollutes test output.** Many tests call it. Consider gating behind `cfg(not(test))` or downgrading to `debug!`.
- **Axum extractor ordering robustness.** `move_page` handler has `Json(body)` last (correct); a future copy-paste could insert another extractor after `Json` and silently break. Cosmetic; consider an integration test fixture that POSTs a body to verify extractor compose holds.
- **`db::permissions::TupleRow` is `pub` but only consumed by `build_from_db`.** Tighten to `pub(crate)`.
- **Race-resistance test for parallel `set_owner_on_create` on the same block.** Today the SQL `ON CONFLICT DO UPDATE` is atomic and the in-memory `add_tuple` dedupes correctly, so two parallel calls converge — but no test gates the property. Add a `tokio::join!` test in 4.3+ when Grant primitives become hot.

### Dismiss

- ~~Concurrency races on `set_owner_on_create`~~ — SQL `ON CONFLICT DO UPDATE` is atomic; the in-memory `add_tuple` dedupes on `(relation, subject_type, subject_id)`. Two parallel calls converge to the same end state.
- ~~`tokio::sync::RwLock` choice~~ — async-friendly, no `await` held under read in `can_access`. Appropriate.
- ~~Layering rule preserved~~ — `db/permissions.rs` is a pure SQL adapter; the kind-aware mapping lives in services. No new `db/` ↔ `services/` exception.
- ~~UNIQUE constraint exhaustive~~ — `(object_id, relation, subject_type, subject_id)` is the right grain (a user can have multiple distinct relations against the same block; not exclusive).
- ~~Subject-type collision (User UUID == Group UUID)~~ — astronomically unlikely with `gen_random_uuid()`; the `subject_type` discriminant disambiguates regardless.

## Deferred from: story-4-2-permission-graph-and-inheritance (2026-04-29)

- **Per-endpoint strict-auth gate on `/api/blocks/*` (Story 4.3).** Story 4.2 ships the resolver primitive (`can_access`) and the auto-owner-on-create hook, but does NOT mount the gate at the production main.rs level. Reason: without Story 4.3's Grant primitive a logged-in user has no way to give themselves access to existing blocks, so a strict gate today would 404 every page in the UI. Story 4.3 lands Grant + Sharing + cascade revoke AND the gate as one cohesive change.
- **Retroactive permission backfill for pre-4.2 blocks.** Every block created during Stories 1.x-3.x has no owner tuple (`created_by` was always None). Story 4.3's migration assigns those rows to the bootstrap user as `owner` so existing households don't lose access on the cut-over.
- **`<ShareDialog>` UI + `POST /api/permissions` + `DELETE /api/permissions/{id}` + cascade revoke (Story 4.3).** The full grant/revoke surface lands as one story; Story 4.2 ships only the resolver.
- **GraphQL `permissionsByObject(object_id)` query (Story 4.3).** Reads the current access list for the share dialog. Mirror of `db::permissions::insert_tuple` on the read side.
- **GraphQL subscription permission filtering (Story 4.3).** Closes the long-standing `back/src/api/graphql/mod.rs:513` SECURITY TODO. The graph + `can_access` exist today; the integration into the subscription fan-out lands when the strict-auth gate does.
- **`CallerIdentity::Device` ∩ Permissions intersection (Story 4.6).** Restricted devices are constrained by `allowed_databases` in `CallerIdentity`, NOT by tuples — Story 4.6 wires `effective_access = User_perms ∩ Device_allowlist`.
- **`CallerIdentity::Guest` scope resolution (Story 4.4).** Guest links carry a `scoped_blocks: Vec<Uuid>` field on the share token; the read path `can_guest_access(scoped_blocks, target_block)` is a separate primitive from the user-tuple resolver.
- **Encryption tier intersection (Story 4.7).** A user can have `Owner` on a Tier 1 (zero-knowledge) database but a restricted device with `has_zk_key = false` won't decrypt the content. The architecture's "effective access = User perms ∩ Device perms ∩ Encryption tier accessibility" math is Story 4.7's surface.
- **Audit logging of permission changes (Story 4.8).** Every `add_tuple` / `remove_tuple` call should emit an audit-log entry once the audit-log database lands. Today the `granted_by` column gives a partial trail.
- **Live `/api/admin/permissions/rebuild` endpoint.** A boot-only rebuild is the v1 posture. If operational drift between PostgreSQL and the in-memory graph is suspected, the only recovery today is to restart the backend. A live admin-only endpoint that calls `PermissionGraph::build_from_db` and atomically swaps the inner state would close that gap.
- **Multi-instance graph sync via PostgreSQL LISTEN/NOTIFY (J5).** Single backend instance per deployment in v1; once the J5 multi-device milestone introduces multi-instance backends (read replicas / blue-green deploys), tuple mutations must broadcast over a PostgreSQL `permission_changes` channel so every instance updates its in-memory graph.
- **`groups` UI + auto-creation of `group:foyer` for households (Story 4.3 / 4.5).** The `groups` and `group_members` tables exist in 4.2 but are unpopulated. Story 4.3 adds the Share dialog's "household" mode which auto-creates / reuses the foyer group; Story 4.5 hooks device pairing into household membership.
- **Cycle detection in graph mutators.** Today the `MAX_DEPTH = 64` cap is the safety belt against a future bug introducing a parent cycle. A structural validation that refuses cycle-introducing `set_block_parent` calls at write time would catch the bug at the cause site instead of the read site. Cheap insurance, not a v1 priority.
- **`object_type='view'` permissions (per-view ACL).** The schema already accepts `object_type` other than `'block'`; a future "view-level access" feature (e.g. "Lina can see the Calendar view but not the Table view of the Factures database") would consume that column. No UI today.
- **Rebuild graph on `restore_page` (currently relies on graph still holding the soft-deleted block).** Restored blocks already are in the graph because soft-delete doesn't drop them; this works today. If a future change makes soft-delete drop the graph entry, `restore_page` must re-add it.

## Deferred from: story-4-1-user-authentication-and-token-management (2026-04-29)

- **Signup UI / public registration.** Users in 4.1 are created via the env-bootstrap mechanism on first boot OR manually via `psql`. A self-service signup flow needs email verification + rate-limiting + abuse protection — out of scope. Future story can pair signup with the invite-from-shared-link flow (alongside Sharing Story 4.3).
- **Password reset / "forgot my password" flow.** Requires SMTP / email provider infrastructure that the project does not have today. Manual reset via `psql` for v1; admin-driven reset alongside the user-management UI in a later story.
- **2FA / TOTP / WebAuthn / passkey.** The architecture spec assigns YubiKey to the Vault encryption tier and biometrics to the Zero-Knowledge encryption tier — both deferred to their respective encryption stories. Email + password is the bare minimum surface for v1.
- **Biometric unlock + Tauri keychain integration for the refresh token.** Browser uses HttpOnly cookie; Tauri / native clients receive the refresh token in the JSON body and currently store it in memory only (lost on restart). A Tauri-specific story can wire `tauri-plugin-stronghold` or platform keychain (Keychain Services / Credential Manager / Secret Service) for cross-restart persistence with biometric unlock per architecture spec NFR12.
- **Per-endpoint strict-auth gate on `/api/blocks/*` (Story 4.2).** The middleware is LOOSE in 4.1; specific handlers will adopt `Extension(caller): Extension<CallerIdentity>` once the Permission Graph (Story 4.2) exists to evaluate `can_access(caller, block)`. Until then, all REST endpoints stay open to anyone on the LAN — same posture as before 4.1; Story 4.1 ships the foundation, not the enforcement.
- **`CallerIdentity::Device` arm population + device-token middleware (Story 4.5).** The `Device` enum variant exists in `services::auth` but is unreachable until the `devices` table + QR-pairing flow ships in Story 4.5. The wall route `/wall/:id` is the canonical consumer.
- **`CallerIdentity::Guest` arm + guest-token middleware (Story 4.4).** Guest links use signed URL tokens with a `scoped_blocks` field; the `Guest` enum arm + a separate signed-URL middleware land in 4.4.
- **Audit log of auth events** (login / refresh / logout / failed-login / revoke). FR76 cross-cutting; deferred until the audit-log surface lands. Each `sessions` row already has `created_at` / `revoked_at` for a partial trail.
- **Rate-limiting on `/api/auth/login`.** v1 self-hosts on a trusted LAN per the J1 milestone scope (PRD); brute-force resistance comes for free with argon2id's 100ms+ verify cost per attempt. Add a per-IP rate limit (tower-governor or similar) when WAN exposure becomes a real deployment posture.
- **Active sessions UI / per-device revoke.** The `sessions` table supports listing all of a user's active sessions but no UI exposes them yet. Pairs with the device-management story (4.5) for "see all logged-in devices, revoke this one".
- **GraphQL urql `authExchange` for the subscription / query path.** Today only the REST `request<T>` wrapper attaches `Authorization: Bearer …`. The GraphQL queries (urql) and the WebSocket subscription channel don't yet pick up the access token. Add a urql `authExchange` that reads from the same `AuthBridge` so GraphQL gets the same automatic refresh-on-401 posture. Pairs with the Permission Graph story (4.2) which is when GraphQL-side auth actually starts to matter.

## Deferred from: code review of story-4-1-user-authentication-and-token-management (2026-04-29)

- **Refresh-token theft detection — revoke entire session family on reuse (RFC 6819 / OAuth 2.1).** Today single-use rotation rejects the second use of an old refresh token but doesn't revoke the descendant lineage. An attacker who steals refresh-token N and uses it BEFORE the legit user mints N+1 silently and the legit user is the one locked out, with no notification. Implementation requires a `parent_session_id` (or `family_id`) column on `sessions` + a service-layer check on refresh: if the presented token's row is `revoked_at IS NOT NULL`, walk the lineage and revoke everything. Pairs with audit-log story (notify the user via email when family-revocation fires). [back/src/services/auth.rs::refresh]
- **Cross-tab silent-refresh stampede.** Two tabs that boot near-simultaneously share the same refresh-token cookie and both call `/api/auth/refresh` in parallel. Single-use rotation means tab 2 gets `INVALID_REFRESH_TOKEN` and false-logs out. Single-flight only handles in-tab; cross-tab needs cookie-level coordination (BroadcastChannel API to elect a leader, or a server-side grace window). [front/src/lib/auth.tsx, back/src/services/auth.rs::refresh]
- **StrictMode double-mount silent-refresh race (dev-only).** AuthProvider's mount effect runs twice in React 19 StrictMode dev; the second invocation can use the still-stale cookie before the first response's Set-Cookie applies. Doesn't manifest in prod. [front/src/lib/auth.tsx::useEffect silent refresh on mount]
- **Cookie `Path=/api/auth` is a latent foot-gun.** A future refactor that moves auth endpoints (e.g. `/api/v2/auth/...` or `/api/refresh` without the `auth/` segment) silently breaks cookie scope. Document the constraint inline OR use cookie path `/` and rely on HttpOnly + SameSite=Strict for security (current Strict already blocks cross-site send). [back/src/api/rest/auth.rs::REFRESH_COOKIE_PATH]
- **`is_https_request` only reads `x-forwarded-proto` — direct HTTPS deployments lose `Secure` cookie flag.** Backends served via axum-server's `tls_rustls` directly (no reverse proxy) drop the `Secure` flag because the function has no URI-scheme fallback. Fix via env-driven config (`DEVOTION_FORCE_SECURE_COOKIE=true`) for prod deployments OR by reading `request.uri().scheme()` instead of just headers. [back/src/api/rest/auth.rs:81]
- **Cookie parsing edge cases.** `parse_refresh_token_from_cookie` uses `cookie.split(';')` which doesn't handle: (a) duplicate `refresh_token=` cookies (different paths/domains), (b) quoted-octet RFC 6265 values some proxies add, (c) URL-encoded `;` inside the token (mitigated by base64-URL-safe encoding). Hardening: use the `cookie` crate when a real edge case surfaces. [back/src/api/rest/auth.rs:83-94]
- **Email regex rejects IDN + asymmetric (only enforced at bootstrap).** `bootstrap_from_env` rejects `admin@münchen.de` while `/api/auth/login` accepts the same form. Symmetric validation + `idna` crate for IDN normalization when i18n becomes a real surface. [back/src/services/auth.rs:50-55]
- **`last_used_at` column declared but never updated.** Dead column today. Future "active sessions UI" (deferred 4.1 main block) will display creation time as last-used. Update on every `caller_identity_for_access_token` hit (one extra UPDATE per request — defer until the UI ships). [back/migrations/007_create_users_and_sessions.sql:37]
- **Sessions table grows unbounded.** Every login + every refresh adds a row; revoked rows stay around. After 1 year of active use ≈ 17,500 revoked rows / user. Partial indexes stay small but heap + auto-vacuum costs grow. Background cleanup job: delete `WHERE revoked_at < now() - interval '90 days'` daily. [back/migrations/007]
- **`RefreshBody` returns INVALID_REFRESH_TOKEN on missing token.** First-time visitor's silent-refresh logs server-side `401 INVALID_REFRESH_TOKEN` on every cold visit. Distinguish `MISSING_REFRESH_TOKEN` (no cookie + no body) from `INVALID_REFRESH_TOKEN` (presented but bad) for cleaner observability. [back/src/api/rest/auth.rs:144-146]
- **`<LoginForm>` `noValidate` + `minLength={8}` UI hint dead.** Server enforces min-length only at bootstrap, not at login. Add server-side min-length check on signup-style flows (when signup ships). [front/src/features/auth/LoginForm.tsx:74-76]
- **`AUTH_REDIRECT_EVENT` listener only on `<Layout>` — wall + login routes don't listen.** Symmetry bug post-Story-4.5: wall route fetches that 401 dispatch the event but no listener on `/wall/:id` catches it. Move the listener to a top-level `<App>` layer. [front/src/App.tsx:117-122]
- **`tower = "0.5"` duplicate dependency.** Listed in both `[dependencies]` (production) and `[dev-dependencies]` (with `features = ["util"]`). Cargo unifies but the production entry is dead — `axum::middleware::from_fn` doesn't import `tower::*` directly. Remove the `[dependencies]` entry. [back/Cargo.toml:34]
- **Test seeder uses `Argon2::default()` instead of pinned params.** Production hash path uses `argon2_with_pinned_params()` (review patch P2); the test seeder bypasses it. If pinned params drift in the future, tests stay green even though seeded users use stale-cost hashes. Refactor `seed_user_with_password` to call `services::auth::hash_password` directly. [back/tests/auth_test.rs::seed_user_with_password]
- **`apiFetch` retry stale `options.body` on non-trivial BodyInit.** `request<T>` passes the original `options` to a second `rawFetch` on retry. `FormData` / `ReadableStream` / `Blob` get consumed by the first fetch and the retry sends empty. No current caller passes those types via `request<T>` (file uploads use a separate path), but adding a body-clone or detecting the trivial-body case would future-proof. [front/src/lib/api.ts::request]
- **`AppError::Unauthorized(code)` allowlist enforcement.** The code string is propagated verbatim to GraphQL extensions and HTTP body. Defensive: validate against an enum of known codes (`INVALID_ACCESS_TOKEN` / `INVALID_REFRESH_TOKEN` / `INVALID_CREDENTIALS`) at construction time so a future caller can't accidentally interpolate user input into the code. [back/src/error.rs::Unauthorized]

## Deferred from: code review of story-3-6-wall-display-mode (2026-04-29)

- **Keyboard a11y entry to `Open in wall mode` (and to all `<SidebarSection>` context-menu items).** The right-click context menu in the Dashboards section is the only path to `/wall/{id}`; keyboard-only users have no Tab/Enter route to it. Same gap exists for every other context-menu item in `<SidebarSection>` (Rename / favorite / Copy link / Delete) since Story 3.5 — pre-existing, but `Open in wall mode` is the first item with no alternate entry-point at all. Fix is cross-cutting: either expose a row-level kebab affordance, or wire the `Menu` / `Shift+F10` browser context-menu key into the `@base-ui/react/context-menu` primitive at the `<SidebarSection>` layer (touches all four existing menuitems too). [front/src/features/sidebar/SidebarSection.tsx:189-201]
- **Visual cue for read-only chips/rows on the wall surface.** `<CalendarWidgetBody>` chips and `<ListWidgetBody>` rows still render as clickable `<button>` elements with `cursor-pointer` + hover states when `wallMode === true`; tapping them is a no-op. UX dead-click. Cleanest fix: in wall mode render the chip/row as a non-interactive `<div>` (or `<button disabled>` with `cursor-default` and no hover bg) so the affordance signals "view-only". Touches `<CalendarGrid>` chip rendering and `<ListWidgetBody>`'s row template. [front/src/features/dashboard/CalendarWidgetBody.tsx:138-145, ListWidgetBody.tsx:165-181]
- **`<DashboardView>` `useEffect([id])` rapid route-change race (pre-existing 3.1).** No `cancelled` flag on the `getPage(id).then(setBlock(...))` chain; rapid `/dashboard/A` → `/dashboard/B` (or `/wall/A` → `/wall/B`) where A's getPage resolves AFTER B's leaves the wall surface stuck on A's title under B's URL. Pre-existing in Story 3.1, surfaced again by 3.6 because the new `Open in wall mode` context-menu entry makes wall-route flips routine. Fix: mirror the `cancelled` guard pattern from the `dataSourceIdsKey` effect at line 1492-1519 of `DashboardView.tsx`. [front/src/features/dashboard/DashboardView.tsx:104-125 — `useEffect([id])` block]
- **Wall surface error/Suspense fallback hardening.** When `/wall/{id}` cold-loads on a kiosk that loses connectivity mid-mount (lazy chunk fetch fails, or `getPage` rejects), the user sees bare muted-text "Loading dashboard…" or "Failed to load dashboard" at 24 px font with no auto-retry. For an always-on kiosk, an explicit "Reconnecting…" affordance + auto-retry via `setInterval` would be more household-friendly than the current quietly-broken state. Pairs with the Epic 4 device-token work since auto-retry has UX implications (a revoked device should NOT auto-retry). [front/src/features/dashboard/WallView.tsx:34-39]
- **`WallView.test.tsx` subscription-callback fixture fragility.** The mock at `WallView.test.tsx:39-50` captures the LAST `useBlockChangeSubscription` callback into `lastSubscriptionCallback`. Today the test fixture has zero widgets so only `<DashboardView>`'s callback is captured — the auto-refresh test passes. The day someone adds a default-non-empty layout (entries with bodies that also subscribe) the captured callback is the LAST body's, and firing an `UPDATE` event with `blockType: 'dashboard'` then no-ops because the body's filter is `event.collectionId !== sourceId`. The test would silently pass without verifying the dashboard refresh. Fix: push callbacks into an array and select the dashboard-targeting one explicitly. [front/src/features/dashboard/WallView.test.tsx:39-50]

---

## Deferred from: story-3-4-widget-drag-resize-and-layout-editing (2026-04-29)

- **Server-side `dashboardData(id)` batched resolver + SQL aggregate pushdown.** Re-deferred from Story 3.3's "Story 3.4 perf pass" annotation. Folding the resolver redesign + SQL aggregation into 3.4 alongside drag/resize/edit-mode/keyboard a11y would 2-3x scope the story. Promote to a dedicated 3.4.5 / 3.5 follow-up when Metrics widgets actually appear at >1k-entry sources in the wild — at v1 widget counts (≤ 30 widgets, ≤ 5 distinct sources) NFR5 (< 2 s widget refresh) is comfortably met.
- **Collision detection / auto-arrange on widget drag.** Story 3.4 ships free-form positioning — overlapping widgets are allowed (render order = array order; later entries stack on top via z-index implicit). The 12-col grid is large enough that overlap is a deliberate user choice, not an edge case the system needs to fix. A future "auto-arrange" affordance can land separately; optionally with a `compactType` flag on the widget surface.
- **Multi-select drag.** Drag operates on one widget at a time. Selecting multiple widgets and dragging them as a group is a polish item — depends on a multi-select primitive that does not exist today on dashboards.
- **Per-step undo inside edit-mode.** "Cancel" reverts to the pre-edit snapshot wholesale; there is no per-step undo while editing. Cmd-Z inside edit-mode is unbound. A future story can layer a per-step undo stack on top of the existing snapshot mechanic without changing the persisted layout shape.
- **Mobile drag/resize.** Below `md:` (768 px) the dashboard collapses to a single column (Story 3.1 AC5) and the "Edit layout" trigger is hidden via `hidden md:inline-flex`. A mobile-first layout editor would need a touch gesture set (long-press to enter edit-mode, tap-to-cycle-size) — revisit when the felt user need surfaces.
- **Layout PATCH permission check.** Pre-existing Gap #4 extended to layout-level mutation. When auth lands, a `PATCH /api/blocks/{id}/layout` on a dashboard the viewer cannot write MUST 403. Closes with the auth/sharing epic (the dashboard row is already kind-aware via `lock_block_in_tx(_, _, BlockType::Dashboard)`, so the permission check is a layer on top, not a re-architecture).
- **Drag-ghost overlay during gesture.** Story 3.4 commits geometry on drag-end; during the drag the widget moves via dnd-kit's `transform` only, with no separate "would-land-at" ghost rendered in the target cell. The `<DashboardGrid>` reserves the `activeDragId` state for a future ghost, but the v1 land does not render one — observed behavior is good enough at 5px PointerSensor activation distance.
- **Resize handle on the bottom-LEFT and top corners.** Story 3.4 ships only the bottom-right corner (canonical "South-East resize" gesture). Left / top resizing would require recomputing `(x, y)` alongside `(w, h)` — out of scope for the v1 land. Most users naturally resize from the bottom-right.
- **`@dnd-kit/sortable` for widget reordering inside a list view.** Story 3.4 owns positional drag on the 2D grid only. Reordering widgets in any kind of linear list (e.g., a future "Widgets" sidebar, or a "Recent dashboards" stack) is a separate concern.

## Deferred from: code review of story-3-3-widget-types-list-metrics-calendar (2026-04-29)

3-layer adversarial review (Blind Hunter + Edge Case Hunter + Acceptance Auditor). All `patch` items live as unchecked `### Review Findings` bullets in the story file; this list is the `defer` bucket — pre-existing or out-of-scope polish.

- **`widget_service::validate_config` and `block_service::validate_layout_value` duplicate ~200 lines of per-type config rules.** Defence-in-depth is the rationale (the two layers handle different write paths — locked-tx widget endpoint vs generic PATCH escape valve), but every rule edit has to land in both files or they drift. Refactor: extract a pure `fn validate_widget_config_shape(widget_type, config) -> Result<(), &'static str>` into `shared/src/models/widget.rs`; the two layers add their layer-specific concerns (DB lookup vs not) on top.
- **Validators / UX wording polish:** Metrics caption "Sum of entries" on invariant violation; Calendar picker error has no Retry; picker error not cleared on subsequent success; WidgetConfigDialog Save without aria-busy/spinner; Save disabled during `pickedSourceLoading` window with no visual signal; close-with-unsaved-changes silently discards.
- **Perf-only items:** `<WidgetConfigDialog>` re-fetches `getBlockGql(picked)` instead of reusing DashboardView's `blocksByIds` cache; `<ListWidgetBody>` double-fetches after a `<QuickAddInput>` commit (subscription fans the row back AND `await refetchEntries()` runs explicitly); CalendarWidgetBody stale subscription closure during retarget; `add_widget` calls `lock_block_in_tx` twice on the same dashboard; `patch_widget` no-op (both fields absent) still opens an empty tx.
- **Hardening:** `WidgetLayoutEntry` does not `deny_unknown_fields` — extra wire keys are silently dropped on round-trip rather than rejected. `read_layout` corruption recovery is destructive on next mutation (warn-then-overwrite).
- **In-tree markdown renderer edges (TextWidgetBody):** `&amp;amp;` rendered literally; unclosed code fence consumes the rest as a `<pre>`; nested formatting unsupported (documented limitation); link with `]` or `)` inside text/url breaks the parser; mixed `*`/`_` italic edge cases.
- **i18n / locale:** MetricsWidgetBody hardcodes `'fr-FR'`; align with the future i18n provider once it lands.
- **Number precision (finance domain!)** — MetricsWidgetBody sums via JS reduce on IEEE 754 doubles; sums approaching 2^53 lose precision silently. Closes with the Story 3.4 SQL aggregate pushdown (NUMERIC type).
- **Acceptance polish:** skeleton heights are not per-type per AC4.2 (Calendar reserves 184 px; spec called for 240 px → ~80 px shift on hydrate); multi-Date picker uses `<ul>/<button>` instead of `<select>`; empty TextWidgetBody placeholder uses `<span class="font-medium">` instead of literal quotes; AC10.2's "Text widget unchanged geometry" test missing (covered indirectly).
- **Backend NITs:** `lookup_property.to_lowercase()` not Unicode-aware (Turkish-i) — same risk profile as Stories 2.5/2.6's `find_property`; whitespace-only `property: " "` passes empty check; `validate_layout_value` duplicate-id error has no array index; `error::classify_validation` arm order brittle (current needles distinct, future-fragile); `chars().count()` called twice on same string in `validate_config`; tests use ASCII-only oversize payload (multibyte coverage gap).
- **MetricsWidgetBody — zero contributing rows renders `'—'`** — user can't distinguish "no entries" from "no values for column".
- **CalendarWidgetBody — cross-tab retarget to a source missing the configured `dateProperty` silently drops to picker** — see also the spec'd patch finding for the rename case.

---

## Deferred from: story-3-3-widget-types-list-metrics-calendar (2026-04-29)

- **Server-side `dashboardData(id)` batched resolver + SQL aggregate pushdown — Story 3.4 perf pass.** `<MetricsWidgetBody>` aggregates client-side over a 1 000-entry soft cap (renders a "first 1000" warning past that). NFR5 (< 2 s widget refresh) stays comfortably within reach at v1 widget counts but a 10-widget dashboard against a 10 k-entry collection burns N round-trips and N×10 k row payloads. The perf review at `epics.md:790-794` calls for: a single `dashboardData(dashboardId)` GraphQL resolver fanning out to per-widget data fetchers (urql normalised cache deduplicates same-source widgets); aggregation pushed into SQL (`count(*)`, `sum(values->>'Amount')::numeric`, etc.) for Metrics; `React.memo` keyed on `(widgetConfig, dataVersion)` per body (already done in 3.3 — keyed on `(entry, dataSource?.id)`). When this lands the "first 1000" warning copy goes away.
- **Per-source subscription multiplexing at the `<DashboardView>` level.** Story 3.3 has each non-Text widget body subscribe via `useBlockChangeSubscription` on its own `dataSourceId`. A 30-widget dashboard pointing at 10 distinct collections opens 30 urql `useSubscription` hooks (multiplexed at the WebSocket level — cheap in practice). If profiling flags this as a bottleneck, a centralised dispatcher in `<DashboardView>` can collect the unique source-id set, subscribe once per source, and dispatch incoming events via React context. Out of scope at v1 widget counts.
- **Plate-rendered Text widget body.** Story 3.3 ships a minimal in-tree markdown renderer (paragraphs, h1-h3, bold/italic, inline code, code blocks, lists, links with `javascript:` allowlist filter). The spec called for `@platejs/markdown.deserialize` + `<PlateStatic>` for parity with the page editor, but constructing a Plate static editor per widget drags in the editor kit (~60 components) and Plate's static rendering in vitest + jsdom is finicky. Promote to the Plate path the day a Text widget actually needs tables / footnotes / mentions. Cross-cuts the v53 migration tracked at the top of this file.
- **Inline editing inside `<TextWidgetBody>`.** Story 3.3's body is read-only; editing happens through the dialog's textarea. A future polish story can promote to inline editing (click-to-edit + autosave debounce) using the same Plate editor pattern as the page editor. Out of scope here — focused interaction wins via the dialog.
- **Per-widget viewConfig override (filter / sort / pageSize on List).** Story 3.3's List widget always shows up to 20 most-recent entries with the source's default sort. A future story can let the user narrow via filter / sort / pageSize from the config dialog OR (more likely) point the widget at a saved global view (J4-era saved-views integration) instead of a raw collection.
- **Drag-to-reschedule on `<CalendarWidgetBody>`.** ~~Resolved by Story 3.4~~ — the gesture conflict was concretely handled by `pointer-events: none` on the body in edit-mode (chip drag is impossible during layout edit). Out of edit-mode the body remains read-only on the date axis (Story 3.3's standing decision); a future polish can wire chip drag with explicit gesture priority via a nested DnDContext.
- **Widget body permission check.** Pre-existing Gap #4 (`deferred-work.md`) extended to body-level read filtering. When auth lands, a List widget showing entries from a collection the viewer can't read MUST hide the entries (or the whole widget). A Metrics aggregate over a no-read collection MUST surface a sentinel value rather than the live count. Closes with the auth/sharing epic.
- **`searchCollections` GraphQL resolver.** Inherited from Story 3.2 (List of collections in `<CollectionListPicker>` is a one-shot `listPageTree` + client-side filter). Re-deferred — still no user feedback showing ≥ 50 collections per workspace.
- **`<TextWidgetBody>` markdown caps in the body itself.** The 10 000-char limit is enforced server-side (validate_new_widget) AND in the dialog (textarea counter). The renderer trusts the input and walks line-by-line; an O(n²) backtracking pattern (`***bold and italic*** **inside** _nested_`) is theoretically possible but the input is bounded so the cost stays linear. If a future audit flags it, swap the renderer for `marked` + DOMPurify — adds ~25 kB gzip; revisit only on demand.
- **`<MetricsWidgetBody>` numeric formatting refinements.** `fr-FR` locale + 2-decimal cap is fine for monetary aggregates (the most common case) but a Metrics on a integer-typed column will render `42,00` instead of `42`. A future polish can detect integer-only inputs and drop decimals, OR expose an explicit "Format" knob in the dialog.
- **Widget endpoint auth check.** Pre-existing Gap #4 — every endpoint in the codebase is unauthenticated today. Inherited unchanged from Story 3.2's deferral list.

## Deferred from: story-3-2-add-and-configure-widgets (2026-04-28)

- **Widget body rendering — Story 3.3.** Story 3.2 ships `<WidgetFrame>` with a placeholder body slot (renders the literal string "Configured"). Story 3.3 will replace the slot with type-dispatched components (`<ListWidget>`, `<MetricsWidget>`, `<CalendarWidget>`, `<TextWidget>`) and is also where the perf-review note at `epics.md:790-794` lands: server-side `dashboardData(id)` resolver fanning out to per-widget data fetchers (NFR5 — < 2 s widget refresh on a 10-widget dashboard); per-widget `React.memo` keyed on `(config, dataVersion)`; aggregation pushed into SQL for Metrics widgets (count/sum/avg/min/max in the query).
- **Per-widget-source realtime subscriptions — Story 3.3.** Story 3.2's `<DashboardView>` subscribes only to UPDATE events on the dashboard's own id (cross-tab layout sync). Body refresh on a data-source mutation (e.g. a new entry in a collection a List widget reads from) is Story 3.3's responsibility — distinct subscription scope.
- **`searchCollections` GraphQL resolver.** `<CollectionListPicker>` reuses `listPageTree` + client-side filter (Story 2.10's `RelationTargetPicker` posture). Promote to a paginated server-side resolver only if user feedback shows ≥50 collections per workspace.
- **`<CollectionListPicker>` ↔ `<RelationTargetPicker>` DRY.** Two parallel listing primitives (Story 2.10's RelationTargetPicker has the popover wrapper + self-relation guard; Story 3.2's CollectionListPicker is bare). A future cleanup story can extract a single reusable listing primitive — out of scope here to avoid retouching Story 2.10.
- **Widget default geometry per type.** ~~Resolved by Story 3.3~~ — `default_geometry` per `WidgetType` lives in `shared/src/models/widget.rs` (Calendar 4×4, List 2×3, Metrics 1×2, Text 2×2). Story 3.4 lets the user drag/resize from the seeded defaults.
- **Widget endpoint auth check.** Pre-existing Gap #4 — every endpoint in the codebase is unauthenticated today; widgets inherit this. Closes with the auth/sharing epic.
- **Widget body permission check.** When auth lands, a List widget showing entries from a collection the viewer can't read MUST hide the entries (or the whole widget). Cross-references Gap #4.

## E2E smoke finding — sonner toast store split across chunks (surfaced 2026-04-28)

E2E test of Story 3.2 in Chrome surfaced a pre-existing bundling issue introduced by Story 3.1's route-level `React.lazy` split. `<Toaster />` is mounted in `main.tsx` (eager bundle), but `WidgetFrame` / `WidgetConfigDialog` / `WidgetPicker` live in the lazy `dashboard-*.js` chunk. Vite/rolldown emits TWO copies of `sonner` (one per chunk), each with its own internal `toastStore` — `toast.success(...)` calls from the lazy chunk write to a store the eager `<Toaster />` never reads. Net effect: every Story 3.2 success / error / Undo toast is silently dropped.

Server-side action succeeds end-to-end (verified via curl: Remove returns 204, version bumps +1 per mutation). Only the toast UX is broken. Fix requires forcing sonner into a shared chunk or hoisting `<Toaster />` into the lazy boundary. Same issue likely affects Story 3.1's title-rename failure toast and DashboardView's silent `console.warn` fallback for `getBlocksByIds` (P13 patch makes this less visible since it now console.warns instead of toasting).

**Fix candidates (pick one):**
1. `vite.config.ts`: add `optimizeDeps: { include: ['sonner'] }` + `build.rolldownOptions.output.manualChunks: { sonner: ['sonner'] }` to force a single sonner chunk shared by all routes.
2. Move `<Toaster />` from `main.tsx` into a small wrapper inside each lazy route (cheaper to ship, but means each route remounts the toaster).
3. Drop sonner in favor of a simpler in-tree `<Toaster>` that lives in the eager bundle and uses Context (no module-level singleton).

Pre-existing to Story 3.1; Story 3.2 inherits. Tracked here so the next sprint's bundle-polish or test-infra story owns it.

## Deferred from: code review of story-3-2-add-and-configure-widgets (2026-04-28)

- **`vitest-axe` integration across the test suite** — Story 3.1's AC11 and Story 3.2's AC13 both listed "axe-core pass" tests but neither delivered them; the codebase has zero existing axe-core invocations and `vitest-axe` is not in `front/package.json`. Adding the dep + integrating Jest-DOM matchers across the existing 47 vitest files is a cross-cutting test-infra concern that warrants its own story. Once landed, retrofit the three Story 3.2 component test files (`WidgetFrame`, `WidgetPicker`, `WidgetConfigDialog`).

- **`patch_widget` validates against pool while holding `lock_block_in_tx`** [back/src/services/widget_service.rs] — pool-exhaustion deadlock vector under tiny `max_connections`. Closes when the locked-tx primitives gain a `&mut tx`-aware target validator (cross-cuts `collection_service::verify_relation_target` too).
- **`applyServerBlock` autosave-skip edge** [front/src/features/dashboard/DashboardView.tsx] — when local title edit happens to match the server's old title, debounce skips the PATCH. Recovery is implicit on next keystroke; bundle into a future title-autosave hardening pass.
- **`dataSources` flicker on visible-set change** [front/src/features/dashboard/DashboardView.tsx] — A→null briefly during refetch even though A was cached. Polish pass: merge-into-prev rather than replacing.
- **`error::classify_validation` prefix-fragility on `Widget data source ` shared prefix** [back/src/error.rs] — current needles disambiguate; tighten only if a future code path muddles the prefixes.
- **DashboardView redundant `getPage` per realtime UPDATE** [front/src/features/dashboard/DashboardView.tsx] — response already applied via `applyServerBlock`. Could track just-applied version and ignore the matching realtime event.
- **`CollectionListPicker` no realtime subscription, stale list in long-lived sessions** [front/src/features/dashboard/CollectionListPicker.tsx] — matches `RelationTargetPicker` posture from Story 2.10; bundled with the DRY follow-up.
- **WidgetFrame Undo error toast choreography** [front/src/features/dashboard/WidgetFrame.tsx] — success toast can fire before the async addWidget settles; failure toast then appears after the success cleared. UX polish pass.
- **`WidgetConfigDialog` "Save disabled when no source" test is vacuous** [front/src/features/dashboard/WidgetConfigDialog.test.tsx] — WidgetFrame gates the dialog behind `!isTextKind` so the case is unreachable in production. Tighten or drop in a test-quality pass.
- **`parseDashboardLayout` lacks geometry range check** [front/src/lib/types.ts] — Story 3.4 will need x/y/w/h bounds once the grid honors stored geometry; bundled with the per-type default-geometry follow-up.

## Deferred from: code review of story-3-1-dashboard-page-and-widget-grid (2026-04-28)

- **No catch-all `*` route in App.tsx** — `/dashboard/` (trailing slash, no id) doesn't match `dashboard/:id`; same gap exists for `/page/` and `/database/`. Add a cross-cutting `<Route path="*" element={<NotFound />} />` in a routing-polish story.
- **`getBlocksByIds` (front/src/lib/api.ts) has no client-side cap mirroring the server's 200-id limit** — Story 2.10 territory; resurfaces if a future caller passes more than 200 ids in one shot. Either chunk client-side or surface the validation error with a clearer recovery path.
- **`handleDuplicatePage` (front/src/App.tsx) defends against dashboards but not collections** — the backend `duplicate_page` endpoint hard-rejects non-pages and the menu item is hidden for collections in the dropdown today, but a stray invocation surfaces a generic error toast. Pre-existing — predates 3.1; trivial follow-up to add the same toast pattern as the dashboard branch.
- **`create_dashboard` REST endpoint has no auth check** — Gap #4 (deferred-work.md 2026-04-16); every create endpoint is unauthenticated today. Closes with the auth/sharing epic.

## Deferred from: code review of story-2-10-cross-database-relations (2026-04-28)

- **`verify_relation_target` runs OUTSIDE `with_schema_locked`** [back/src/services/collection_service.rs] — TOCTOU window wider than spec AC1.1 mandates. Closing it would require locking the target row too, serialising every Relation creation against every target collection's writes. Re-opens if mass-creation contention shows up in QA.
- **TableView grouped path is NOT virtualised** [front/src/features/database/TableView.tsx] — only flat-list path engages `@tanstack/react-virtual`. VirtualRow flatten across mixed-kind rows (header / entry / inline-new) is non-trivial and the 10k+entries × groupBy combination is rare. Defer until QA flags it.
- **`TableView.perf.test.tsx` (AC5.1) NOT added** [front/src/features/database/] — perf gate scaffolding takes a separate sprint; needs `vite-bundle-visualizer` integration + CI hook.
- **`TableView.test.tsx` 3 spec-mandated tests NOT added** (chip-renders / batched-resolve / virtualizer-row-cap) [front/src/features/database/TableView.test.tsx] — TableView is dense (603 lines); existing 21 tests pass with Story 2.10 code. Explicit tests link to a dedicated test-coverage pass.
- **`relation_property_validation_blocks_creation_inside_lock` integration test NOT added** [back/tests/collections_test.rs] — the test was specced for a locked-validation flow; actual impl runs verification outside the lock, so the test would test a different invariant. Reopen if the lock-placement decision is revisited.
- **`UpdatePropertyTagsBody` keeps `deny_unknown_fields`** (spec AC7 said "verify NOT have") [back/src/api/rest/collections.rs] — deliberate dev-vs-spec disagreement: hard 400 on retarget is safer than silent no-op while no UX exists for the destructive cell-orphan flow. Revisit when the auth/sharing epic surfaces a real retarget flow.
- **RelationCell Backspace clear → momentary flicker** between resolved chip and empty cell while parent state catches up [front/src/features/database/cells/RelationCell.tsx::commit] — needs optimistic UI in `TableView::handleCellCommit`; cross-cutting (every cell editor has the same pattern). Bundle with the `localDirty` retry/recovery story already on the roadmap.
- **No optimistic UI in `handleCellCommit`** — chip stays after Backspace until network round-trip completes [front/src/features/database/TableView.tsx::handleCellCommit] — same root as above; cross-cutting.
- **`RelationTargetPicker` shows "Selected" placeholder** when `value` is set but `collections` not yet fetched (popover never opened on this mount) [front/src/features/database/RelationTargetPicker.tsx] — edit-mode view is intentionally read-only on the target field (AC7); pre-fetching on mount would chase a niche case.
- **Inline "Create new entry" race** — `commit(created)` can fire on a popover the user already dismissed via Escape/outside-click [front/src/features/database/cells/RelationCell.tsx::handleCreate] — race window narrow (network round-trip + dismiss in <50 ms); needs an in-flight cancellation flag.
- **`searchCollectionEntries` DB helper silently `clamp(1, 50)`s** instead of hard-rejecting [back/src/db/blocks.rs::search_collection_entries] — consistent with `search_pages`'s convention; pre-existing project pattern. Future internal caller bypassing the resolver would get truncation without notice.
- **Frontend `parseSchema` does NOT validate `targetCollectionId` shape** [front/src/features/database/schema.ts] — corrupted `null` / `42` / `""` would silently downgrade to PlaceholderCell or produce a runtime error in RelationCell. Backend is the schema authority; defensive frontend guard would duplicate the validation.

## Deferred from: code review (2026-04-26 — Calendar Notion-style + cross-cutting fixes)

- **Drag-and-drop reschedule has no keyboard alternative** [front/src/features/database/CalendarGrid.tsx::EntryChip] — pointer-only path; mouse-only users get a feature their keyboard peers cannot use (WCAG 2.1.1 Keyboard, 2.5.7 Dragging Movements AAA). Add a "Move…" affordance reachable via Enter that opens a date-picker, or arrow-key day shift with `aria-grabbed` + live region announcements. Out of scope for this pass; non-trivial UX flow.
- **`network-only` GraphQL request policy is a blanket fix; should be cache-and-network with typename-based invalidation** [front/src/lib/api.ts:228-368] — the current pin trades stale-after-back-navigation for one extra round-trip per mount. Long-term fix: keep `cache-first` (or `cache-and-network`) and invalidate touched typenames in the urql exchange after each REST mutation. Requires a custom exchange or a small reactive layer over the existing exchanges.
- **`pickPreviews` cap regression test missing** [front/src/features/database/cardPreviews.ts, KanbanCard.tsx] — KanbanCard switched from a positional `(entry, schema, groupProperty, cap)` signature to an options-object shared helper (`{ excludeProperty }`). No test asserts "Kanban still caps at 3 visible properties". Add one in KanbanCard.test.tsx.
- **`setPointerCapture` silent failure breaks drag past chip bounding box** [front/src/features/database/CalendarGrid.tsx::EntryChip handlePointerDown] — the `try/catch {}` swallows the exception; if capture fails, pointer events stop firing the moment the pointer leaves the chip. Real browsers rarely fail capture, but a hardened fallback would attach `pointermove`/`pointerup` to `window` after a failed capture. Niche.
- **Mixed Date+Select schema integration test missing** [back/tests/collections_test.rs] — Gallery / Calendar / Timeline tests use either `setup_collection_with_select` OR `setup_collection_with_date`, never both. Add a fixture that has both columns to catch a regression where a view's `validate_group_by` arm picks the wrong column.
- **`colorBy` is hardcoded to "first declared Select column"** [front/src/features/database/CalendarGrid.tsx::colorByProperty useMemo] — same auto-pick heuristic used by Notion's default, but no explicit `viewConfig.colorBy: string | null` override. Adding a second Select column today silently changes the visual semantics of every existing calendar. Surface a "Color by" picker in the toolbar; will require a new ViewConfig field (Rust struct + TS parser + strip list + round-trip tests, mirroring Story 2.6's `groupBy` extension).
- **`visibleProperties` auto-pick is not configurable** [front/src/features/database/CalendarGrid.tsx::visibleSecondaryProperties useMemo] — currently picks the first 2 non-Date / non-color-by properties. Notion lets users toggle each property explicitly via "Properties shown". Add `viewConfig.visibleProperties: string[] | null` and a popover UI in DatabaseToolbar.
- **Hardcoded English announcements in CalendarView and TimelineView** [`Moved {title} to {date}`, `Move cancelled, {title} returned`] — codebase displays dates in `fr` locale via `formatUtcDate(..., 'd MMMM yyyy')` but SR announcements stay English. Either commit to English-only UI announcements or thread these through the project's i18n layer (none today).
- **Timeline `handleBarDrag` invoked without prior `handleBarDragStart` leaves no rollback snapshot** [front/src/features/database/TimelineView.tsx:362-451] — pre-existing from Story 2.8. The current order is "set snapshot inside handleBarDrag" rather than "in onDragStart". Same fix needed as the Calendar `preDragEntriesRef` patch in this review pass; defer to a follow-up TimelineView hardening sprint.
- **Timeline second drag of same entry overwrites in-flight pre-drag snapshot** [front/src/features/database/TimelineView.tsx:339] — pre-existing equivalent of the CalendarView Bug-1 fixed in this pass. Add the same `if (preDragSnapshots.current.has(entryId)) return` guard to TimelineView's drag handler.
- **Gallery cover URL not sanitised — XSS exposure via `javascript:` scheme** [front/src/features/database/GalleryCard.tsx:42-46] — `<img src>` accepts whatever string is on `properties.cover`. Same exposure called out in Story 2.7's deferred work; reaffirmed here. Centralised URL allowlist or scheme-filter at the boundary; address with the auth/sharing epic.
- **`localDirty.current` permanently blocks subscription overrides if PATCH fails** — already noted in Stories 2.6 / 2.7 / 2.8; reaffirmed here in CalendarView's new `handleChipDrop` rollback path. Cross-cutting; needs a retry/recovery UX.

## Deferred from: code review of story-2-8-timeline-view (2026-04-25)

- **`Math.max(1, ...placements.map(...))` spread fragility** [front/src/features/database/TimelineGrid.tsx::usedRows] — unreachable under the 200-tick visible viewport cap (placements ≤ visible bars ≪ JS argument-count limit); refactor to `placements.reduce((max, p) => Math.max(max, p.row + 1), 1)` if the cap is ever lifted.
- **"+N more" overflow indicator for entries beyond the row-cap** [front/src/features/database/TimelineGrid.tsx:242] — current implementation collapses entries beyond `MAX_VISIBLE_ROWS = 8` onto row 7 silently. Code comment already acknowledges this as deferred polish. Add a Popover-driven overflow pill listing the collapsed entries (mirror the CalendarGrid `+N more` pattern). Standalone effort; not blocking Story 2.8.

## Deferred from: code review of story-2-7-gallery-view (2026-04-25)

- **Subscription `page` event refetches on ANY page change in ANY collection** — pre-existing architectural limitation: `BlockChangeEvent` exposes no `parent_id`. Already tracked from Stories 2.4 / 2.6. [front/src/features/database/GalleryView.tsx::useBlockChangeSubscription]
- **`loadingEntries` not reset on collection.id change** — previous collection's cards remain visible during the new fetch because `loadingEntries` initialises to `true` only at mount and `entries` is not cleared on prop swap. Pre-existing in CalendarView and KanbanView. Cross-cutting fix in dispatcher data-flow restructure (Story 2.9).
- **Cover URL not validated / sanitised in `<img src>`** — `blockCover()` returns whatever string is on `properties.cover`; no URL allowlist, no `https?:` scheme filter. Same exposure exists in `PageCover` and any future cover-rendering widget. Address with a centralised allowlist or signed-URL gate at the boundary (auth epic).
- **`localDirty.current` permanently blocks subscription overrides if PATCH fails** — no `.catch` clears the flag. Pre-existing pattern across CalendarView, KanbanView, GalleryView. Would require a retry/recovery UX.
- **`refetchEntries` re-fires un-debounced on every `viewConfig` keystroke** — every filter character → fresh `refetchEntries` callback → useEffect fires another GET. Bug-D guard handles ordering; the request flood remains. Same in CalendarView / KanbanView; debounce GET fetches in a follow-up perf pass.
- **Multi-tab `viewType` race** — child force-coerces persisted viewType to `'gallery'` (per Story 2.5/2.6 precedent) and the debounced PATCH writes it back, silently overwriting another tab's flip to a different view. Pre-existing across all view children; closes with the auth/sharing epic's optimistic-concurrency token.
- **`[grid-template-columns:repeat(auto-fill,minmax(220px,1fr))]` Tailwind arbitrary value duplicated 4× in `GalleryView.tsx`** — drift risk. Extract to a Tailwind utility or CSS variable in a future refactor sweep.
- **viewConfig changes during in-flight initial view load → flash of unfiltered content** — `refetchEntries` fires with `emptyViewConfig()` before `getDefaultCollectionView` resolves. Pre-existing in CalendarView / KanbanView; the fix gates `refetchEntries` on `viewBlock !== null`.

## Deferred from: code review of story-2-6-calendar-view (2026-04-25)

- **Calendar viewType + `groupBy: null` passes backend validation** — intentional carve-out: the frontend's auto-pick or empty-state UI handles the no-Date case; the backend can't know if a Date property exists yet. Document in `validate_group_by` service-layer comment, not a fix. [back/src/services/view_service.rs::validate_group_by]
- **`groupBy` stored by canonical property NAME is fragile to rename** — pre-existing pattern called out in Story 2.5's deferred work; Calendar inherits the same exposure. Revisit with the property-id system.
- **Optimistic insert phantom on view-type switch during in-flight `createEntry`** — if the user clicks an empty cell, the request is sent, the user switches to Table view before the response, the server creates the entry but the user is never navigated to it; the optimistic UI never lands. Out of scope for v1; revisit with the sharing/concurrency epic. [front/src/features/database/CalendarView.tsx::handleCellClick]
- **`currentMonth` derived from UTC, not user local time** — users in negative-UTC offsets (or just past midnight in positive zones) see "today" highlighted on the wrong-side-of-midnight day relative to their wall clock. Intentional per Dev Notes "UTC-vs-local matching"; per-user timezone setting is deferred to architecture J3+.
- **`parseISO` accepts truncated / malformed ISO fragments and silently mis-buckets** — e.g., `'2026-04-15'` (no `Z`, no time) is treated as local-midnight by `parseISO`, then `getUTCDate()` shifts by the local offset sign. `DateCell.tsx` always emits canonical `Z`-terminated form, so no live data triggers this. Theoretical risk; tighten parsing only when shown to fail. [front/src/features/database/CalendarGrid.tsx::entriesByDay]
- **`viewType` missing on the wire defaults serde to `Table`** — a Calendar PATCH that omits `viewType` would be validated as Table semantics, rejecting valid Date `groupBy`. Frontend always sends `viewType` (Story 2.5 wire-discipline gate); document the contract. [back/src/services/view_service.rs, front/src/lib/api.ts::updateViewConfig]
- **6-row CalendarGrid renders 2 fully-muted rows when the visible month is short** — e.g., February 2026 starts Sunday → cells 28-41 are next month → 2 grey rows. UX polish; consider dynamic 5/6-row layout (Notion does this).
- **`title=` hint on Calendar / Kanban radios invisible to keyboard + screen-reader users** — pre-existing pattern from Story 2.5; needs proper `aria-disabled` + `aria-describedby` overhaul. Inherited.
- **`DatabaseToolbar` disabled fallback renders 6 sibling spans (no nested radiogroup) — ARIA tree mismatch with the live toolbar** — pre-existing Story 2.5 pattern.
- **No backend integration test for Calendar auto-pick path (Calendar viewType + single Date property + `groupBy: null`)** — acknowledged in Story 2.6 Completion Notes; current unit tests cover the validation contract by construction.

## Deferred from: code review of story-2-5-kanban-view (2026-04-25)

- **PATCH `/property-options` has no auth check** — pre-existing cross-cutting auth gap (Epic 4). Same pattern as every other REST mutation in the project.
- **No CSRF protection on REST mutation endpoints** — pre-existing across all REST routes; closes with the auth epic.
- **`to_lowercase()` is locale-blind / Unicode NFC vs NFD normalization** — pre-existing pattern across `find_property`, option-name canonicalization, and entry-value matching. Revisit when user-facing i18n lands.
- **Validator misses Unicode C1 controls (U+0080-U+009F)** in option names — spec is silent; the byte-scan only rejects ASCII control bytes. C1 chars survive but render as visually-invisible separators. Defer.
- **`groupBy` stored by canonical property name (not id)** — fragile to property rename; spec explicitly chose name in Data Model section ("Why `groupBy` is stored by canonical property name"). Property-id system would reshape every prior story.
- **Rename cascade is N+1 sequential UPDATEs per renamed option** — spec §Scope Boundaries: "No performance gate for Kanban." Revisit if multi-rename perf becomes a real complaint.
- **`handleDragEnd` no version token / last-writer-wins on concurrent drag** — no version system in app yet; revisit with the auth/sharing epic.
- **`crypto.randomUUID()` polyfill missing for older WebViews** — Tauri ships a modern WebView; defer until shown to fail in the field.
- **`localDirty.current` permanent block on repeated PATCH failure** — pre-existing Story 2.4 pattern; would require a retry/recovery UX.
- **`KanbanCard` — same `<button>` for drag listener + navigation; touch heuristic unreliable** — touch is out of scope per spec §Scope Boundaries.
- **DatabaseView silently falls back to Table on `getDefaultCollectionView` failure** — pre-existing flaky-network pattern across the dispatch layer.
- **`KanbanColumn` orphan dnd-kit id collision risk** on identical labels — extremely unlikely; the `col-orphan-static-` prefix mitigates the realistic case (and orphans are no longer droppable, so even a collision is harmless).
- **`updatePropertyOptions` API client trusts caller (no client-side cap)** — server validates with the new deserialize-time + service-layer caps; defer the client mirror.
- **Dual fetch of `getDefaultCollectionView` (DatabaseView preloads + KanbanView/TableView re-fetch on mount)** — fix would require restructuring data ownership and inverting the children's `localDirty` ref pattern. The N+1 subscription storm (the worse half of the issue) is closed by the M10 fix. Revisit when the multi-view + tabbed switcher (Story 2.9) reshapes the data flow.

## Deferred from: code review of story-2-4-table-view-filter-sort-group (2026-04-24)

- **Groupby case-drift between schema casing and entry-value casing** — two-pass re-check (2026-04-24 Round 2 review). When entries store property values under a different casing than the schema declares (e.g. schema `Status`, rows persisted via raw SQL under `status`), the server-side ORDER BY groups them together but the frontend's forward-walk aggregation (`TableView.tsx`) emits two distinct group rows because `last.value === label` compares the raw key. Triggered only by external/raw-SQL writes outside the REST path. Revisit with i18n / case-normalization story. [front/src/features/database/TableView.tsx::group-aggregation loop]
- **Items re-raised but matching prior deferrals (no new scope)** — view-config PATCH lacks ETag check, `useDebouncedEffect` reset-on-render, JSON `f64` precision loss, `blockChanged` has no `parent_id`, `COLLATE "C"` missing on text sort — all already in the 2026-04-20 deferred-work section; noted here for review traceability only, no new action.

## Deferred from: code review of story-2-4-table-view-filter-sort-group (2026-04-20)

- **Multi-tab lost-update γ on concurrent PATCH (decision 2c accepted the risk)** — two tabs PATCHing `view-config` in the same <100ms window can silently lose the earlier write. `update_view_config` has no `expected_version` check, and the REST body schema does not accept one. Rare in single-user usage, but the fix is an API contract change best bundled with the auth/sharing epic that re-opens the PATCH semantics. See review finding *"`update_view_config` has no version/ETag check"* in the 2-4 story file. [back/src/services/view_service.rs, back/src/db/blocks.rs::set_view_config, back/src/api/rest/collections.rs]
- **`useDebouncedEffect` timer resets on every parent re-render** — the `effect` callback is a fresh closure each render, which reschedules the timer even for re-renders unrelated to the deps. The dirty-flag pattern in `TableView.tsx` masks this (every tick without a user edit short-circuits), but new consumers with different semantics may re-surface the bug. Fix when a second consumer appears, not before. [front/src/lib/useDebouncedEffect.ts]
- **`collection.id` swap mid-load can stash the wrong view block** — the existing `cancelled` unmount guard in `TableView.tsx` covers route-away navigation but not an in-place `collection.id` prop swap. No current UX flow triggers it; revisit when sidebar drag-reorder (which can swap the active collection without remount) lands. [front/src/features/database/TableView.tsx]
- **`update_view_config` has no permission check (Gap #13)** — the REST PATCH route and service layer accept any caller who knows the view id. Explicitly deferred to the auth epic per the spec's scope guard. [back/src/services/view_service.rs, back/src/api/rest/collections.rs]
- **`blockChanged` subscription event has no `parent_id`** — every page/entry change anywhere triggers a refetch on every open TableView (N×M fan-out). Pre-existing architectural limitation consumed by 2.4, not introduced by it. [back/src/api/graphql/mod.rs]
- **`find_property` uses ASCII `to_lowercase` for case-insensitive match** — Turkish `İ`/`i` and German `ß`/`SS` don't fold as expected; `validate_new_property` rejects case collisions at create-time so the blast radius is tiny. Revisit if/when user-facing i18n lands. [back/src/db/blocks.rs:477-480]
- **Soft-deleted default view → second view created on next access; stale id returns 404 on PATCH** — rare edge; user-visible flows don't soft-delete views. Decide policy (undelete in tx vs surface warning) when multi-view support ships. [back/src/services/view_service.rs:41-73]
- **JSON integer > 2^53 silent `f64` precision loss in Number filter bind** — pre-existing `serde_json::Value::as_f64` coercion used across the codebase. Fix once, crate-wide, not per-site. [back/src/db/blocks.rs:~572-578]
- **`parseViewConfig` silently drops malformed filter/sort entries** — graceful degradation is acceptable for 2.4; add a UI warning (toast: "N filters from saved view were dropped as invalid") in a future polish pass. [front/src/lib/types.ts]
- **`COLLATE "C"` missing on text-column sort** — spec mentioned case-sensitive deterministic ordering; current impl uses server locale. Acceptable for 2.4; revisit if locale-dependent ordering surfaces in QA. [back/src/db/blocks.rs:~838-852]
- **`#[ignore]`-gated perf test is not wired into CI** — spec explicitly chose manual gating ("CI stays fast"). Add to a nightly perf job when one exists. [back/tests/collections_test.rs:~2227-2279]

## Deferred from: code review of story-2-2-semantic-tags-decorators-behavioral-tags (2026-04-16)

- **All REST endpoints (pages, blocks, collections, files, properties) are unauthenticated — IDOR risk** — no auth infrastructure exists. Creating properties/tags requires no session/token. Applies to ALL routes, not just Story 2.2. Requires a dedicated auth epic (JWT/session extractor + middleware + user model). [back/src/main.rs, all REST handlers]
- **Controlled `<details>` race + `onToggle` stray events on popover unmount** — React 19 controlled `<details>` is fragile; the current `advancedOpen` state + `onToggle` workaround is acknowledged in Dev Notes. No concrete reproduction yet; revisit if test flakes appear. [front/src/features/database/PropertyEditor.tsx:243-250, 1536-1543]
- **`TagChipField` `onChange(next)` cannot use functional updater — stale closure on rapid back-to-back chip toggles** — speculative under React 19 batching; convert `onChange` to accept `(prev) => next` if a real-world drop-tag bug surfaces. [front/src/features/database/TagChipField.tsx:35-41]
- **Mid-air collision: another tab deletes/renames a property while `editingProperty` is open → 404 with no UI affordance to recover** — multi-tab concurrency outside MVP scope; today the popover stays open and Save 404s repeatedly. Belongs with the broader optimistic-concurrency story. [front/src/features/database/PropertyEditor.tsx:148-156, TableView.tsx]
- **No optimistic-concurrency token (ETag/version) on schema mutations** — cross-cutting concern broader than this story; the same gap exists for Story 2.1's POST. Add when sharing/multi-tab editing arrives. [back/src/api/rest/collections.rs]
- **Removing `tabIndex={0}` from `<th>` regresses Story 2.1's "header reachable for read-only screen-reader scan"** — every column header now promises an Edit action via the new `<button>`; users wanting to just read the column name still have to tab through the action button. Needs UX/a11y design discussion. [front/src/features/database/TableView.tsx]
- **`<legend>` inside `border-0` fieldset may be inconsistently announced by some AT despite axe-core passing** — speculative; revisit if VoiceOver QA surfaces it. [front/src/features/database/TagChipField.tsx:44]
- **No `max-h` / overflow on the chip flex container — overflows the popover when FR74 plugin tags arrive** — paired with FR74 (plugin-contributed tags), itself deferred. Add when the plugin-tag epic lands. [front/src/features/database/TagChipField.tsx:46]

## Deferred from: code review of story-2-1-create-database-with-schema (2026-04-13)

- **Rename `db::list_page_tree` to reflect that it returns pages AND collections** — the function name is acknowledged-wrong in its own doc comment. Renaming touches the REST handler, GraphQL resolver, frontend client, and several tests. File when the next refactor sweep on the sidebar tree happens.
- **Real concurrency test for `add_property`** — the current `add_property_round_trip_preserves_order` test runs sequential `oneshot` calls. A genuine race test needs `tokio::join!` with two parallel adds against the same collection. Belongs with whichever fix lands for the schema race window decision item.
- **Byte-length cap on property names (currently character cap only)** — `chars().count() > 128` accepts up to ~512 bytes for wide codepoints. No current downstream byte-length constraint, so this is purely future-proofing. Add when we ship CSV/iCal export or any text-typed downstream that cares about byte length.

## Page Features (post-MVP)

- **Page history / version history** — timestamped snapshots, browse & restore previous versions. Requires backend versioning infrastructure (append-only log or snapshot table). Target: J3+ milestone.
- **Page analytics** — word count, view count, last viewed/edited timestamps. Requires analytics tracking infrastructure. Target: post-MVP.
- **Full-width / small text toggle** — per-page setting to toggle between narrow (720px) and full-width content layout, and between normal and small font size. Minor UX polish.
- **Font selection** — per-page font choice (Default/Serif/Mono). Minor UX polish.

## Multi-User Features (requires auth system)

- **@mention person** — `@name` inline mention that notifies the mentioned user. Requires user authentication and notification system (Epic 3+).
- **Real-time collaboration cursors** — show other users' cursor positions. Plate CursorOverlayKit is installed but needs Yjs backend. Target: Story 1.12 + Yjs infrastructure.
- **Sharing & permissions** — share pages with specific users, permission levels, public sharing. Requires Zanzibar permission system (architecture spec). Target: J2 milestone.
- **Page lock** — prevent accidental edits. Requires permission system.

## Infrastructure (future milestones)

- **Web clipper** — browser extension to clip web pages into Devotion. Requires browser extension development. Target: post-MVP.
- **Mobile-specific UI** — bottom nav, FAB capture, swipe actions, simplified toolbar. Target: J3 (mobile milestone).
- **Notion-style automations** — database triggers + actions. Target: J5+ (automation milestone).
- **Connections / integrations** — Slack, GitHub, Google Drive, etc. Target: post-MVP plugin system.

## Deferred from: story-4-3-permission-sharing-grant-and-cascade-revocation (2026-05-12)

Story 4.3 ships in four phases (4.3a/b/c/d) due to scope. The
following deltas are recognised at story-close but not in the merged
implementation; each is tracked here so the next story (or session)
can pick it up directly.

### 4.3b' — Strict-auth gate flip on `/api/blocks/*` + per-existing-resolver GraphQL gate

Story 4.3's spec requires every handler under `/api/blocks/*` AND
every read-side GraphQL resolver (`block`, `pages`,
`collectionEntries`, `defaultCollectionView`, `collectionViews`,
`collectionViewByViewType`, `searchCollectionEntries`,
`blocksByIds`) to gate on `Extension(caller): Extension<CallerIdentity>`
+ `ensure_can_read` / `ensure_can_write`. The mechanical work was
deferred because flipping the gate forces a refactor of ~110 existing
tests in `back/tests/blocks_test.rs` + `back/tests/collections_test.rs`:
every test router needs to mount `Extension<CallerIdentity>` +
`Extension<PermissionGraphExt>`; every fixture block created via the
service layer needs an owner tuple for the test caller so subsequent
GET/PATCH/DELETE round-trips don't 404. The new
`back/tests/common/auth.rs` helper (`mount_router_with_auth`) lands
alongside the gate flip.

The `permission_service::ensure_can_read` /
`ensure_can_write` helpers ship in 4.3a flagged `#[allow(dead_code)]`
specifically so the gate flip is a one-shot when 4.3b' starts: add
the call sites + the test refactor in one cohesive landing. Keep
the `Option<Extension<CallerIdentity>>` posture on the handler
extractors (paired with `caller_or_unauthorized`) — strict
`Extension<CallerIdentity>` would 500 on missing data instead of
401, and the loose-Option-then-helper shape is the project precedent
established in `back/src/api/rest/permissions.rs` (4.3a).

### Last-owner protection — parent-chain-aware variant

Story 4.3's `revoke` refuses to remove the only User-Owner tuple
DIRECTLY attached to a block. The parent-chain-aware variant — "any
owner anywhere up the parent chain via inheritance" — is intentionally
deferred. The v1 posture is conservative: a direct-owner tuple is
always required at the level it was created. Inheritance from a
parent does NOT grant orphan protection. A future story can extend
the check to walk the chain.

### 4.3 cascade — pathological-case tests

The cascade visit cap (`MAX_CASCADE_VISITS = 256`) and the cycle-
defence visited-set are not exercised by an engineered pathological
test in 4.3a. The code path is covered defensively in the cascade
loop; a dedicated test that builds a 257-deep granted_by chain via
SQL fixtures lands when 4.3b' refactors the test surface.

### Subscription `block_changed` DELETE-event v1 gap

Per the `block_changed` filter, DELETE events for a block the caller
could formerly see are NOT delivered (the block is gone from the
graph; `can_access` returns false). The frontend recovers via the
next page reload. A future story can extend `BlockChangeEvent` with
the block's `parent_id` (recorded at delete time) so subscribers with
access to the parent still receive the DELETE notification.

### Permission-change live subscription (`permissionChanged`)

The `<ShareDialog>` v1 cross-tab grant/revoke sync uses a 5-second
poll while the dialog is open. A dedicated `permissionChanged`
subscription channel (filtered by the same `can_access` gate as
`block_changed`) is deferred to a future story focused on the
sharing UX.

### `pages` resolver — SQL-pushdown of the permission filter

The per-existing-resolver gating (Task 9.3, deferred to 4.3b') filters
the `pages` resolver result in-memory after the SQL fetch. For the v1
workspace sizes (≤ 1k blocks) this is sub-millisecond. The SQL
pushdown — an `EXISTS` join against `permissions` + the inheritance
walk encoded as a recursive CTE — is the perf-pass deferred until
workspaces grow past ~10k blocks.

### `move_page` cross-permission validation

Moving a page under a parent the caller can't see still works today
if the caller has Admin on both source and target. A future story
can tighten this if cross-permission moves prove confusing in
practice.

### `<GuestView>` + time-limited sharing links

The `<ShareDialog>` section 3 ("Share via link") is a placeholder
naming Story 4.4 as the owner. Story 4.4 adds `signed_share_token`
minting + `/api/share-tokens` endpoints + `CallerIdentity::Guest` +
the read-only `<GuestView>` component.

### Device-token auth for the wall

The wall surface (`/wall/:id`) is unauthenticated in v1; anyone with
the URL can render the dashboard read-only. Story 4.5 introduces the
`devices` table + QR pairing + `CallerIdentity::Device` arm. Story
4.6 adds `User_perms ∩ Device_allowlist`.

### `effectiveRoleOnBlock` — caching

The `useEffectiveRole(blockId)` hook fires one GraphQL query per
mount with no caching. Each view that mounts a ShareDialog trigger
makes one round-trip on every navigation. Acceptable in v1 (query
latency ≪ 50ms on a LAN). A urql-cached version can land when the
sharing UX matures.

### Admin endpoint `/api/admin/permissions/rebuild`

The `PermissionGraph::build_from_db` boot-time loader is idempotent
and can be re-run on demand to recover from operational drift. A
future admin endpoint `POST /api/admin/permissions/rebuild` would
expose it without a server restart.
