# Permission & Security Gaps Registry

**Version:** 1.0
**Date:** 2026-04-11
**Status:** Living document — gaps resolved before each milestone

This document tracks all identified permission and security gaps. Before starting each milestone (J1-J7), the relevant gaps MUST be resolved and their solutions documented here.

**Note:** This list is not exhaustive. Before each milestone, actively search for additional gaps related to the features being built.

---

## Gap Status Legend

- **OPEN** — Identified, not yet resolved
- **RESOLVED** — Solution defined and documented
- **IMPLEMENTED** — Solution coded and tested
- **DEFERRED** — Explicitly postponed to a later milestone

---

## Gaps by Milestone

### J1 — Core Editor (RESOLVE BEFORE IMPLEMENTATION)

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 1 | Who can modify permissions on an object | High | OPEN |
| 13 | Error messages reveal existence of hidden objects | Low | OPEN |
| 18 | File attachments accessible by URL without permission check | High | OPEN |
| 20 | Two access paths (Tauri commands vs HTTP) must enforce permissions identically | High | OPEN |

### J2 — Global Views + CalDAV/CardDAV

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 5 | Cross-database relations: visibility of links to inaccessible objects | Medium | OPEN |
| 12 | Formulas/rollups that aggregate across permission boundaries | Medium | OPEN |
| 15 | CalDAV/CardDAV: identity model for external clients | Medium | OPEN |

### J3 — Finance Plugin + Capture Pipeline

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 4 | Capture pipeline: ownership attribution and write permission checks | Medium | OPEN |
| 7 | Plugins: Zanzibar identity, scope, and sandboxed permissions | High | OPEN |
| 16 | Export: bypasses encryption and permissions — needs specific rights and audit | High | OPEN |

### J4 — AI + Automations

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 2 | Workflow/automation identity: whose permissions does a workflow run with | High | OPEN |
| 3 | LLM: write permissions and cross-user data correlation rules | High | OPEN |
| 6 | Event bus: events must be filtered by receiver's permissions | High | OPEN |
| 14 | Notifications: content must be generated per-receiver based on permissions | High | OPEN |
| 19 | Scheduled jobs (daily briefing, bank sync): identity and permissions | Medium | OPEN |
| 23 | LLM vector embeddings: semantic leakage of encrypted content | Medium | OPEN |

### J5 — Offline & Multi-device Sync

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 17 | Offline cache: ghost data after permission revocation, cache purge on sync | High | OPEN |
| 21 | WebSocket/SSE subscriptions: filter by permissions, invalidate on permission change | Medium | OPEN |
| 24 | Group membership change: immediate cascade to graph, sessions, subscriptions, cache | High | OPEN |

### J6 — Domain Plugins + Dashboards

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 7 | (Expanded) Plugin permission escalation and manifest validation | High | OPEN |

### Cross-Milestone (resolve incrementally)

| # | Gap | Criticality | Status |
|---|-----|-------------|--------|
| 8 | Audit log: who can read it, visibility of other users' actions | Low | OPEN |
| 9 | Structural operations: move/duplicate/delete permission rules, encryption tier changes | Medium | OPEN |
| 10 | Multi-admin and recovery: what if the sole admin loses access | Medium | OPEN |
| 11 | Version history: filtered by permissions at consultation time, not creation time | Medium | OPEN |
| 22 | Trash/archive: permissions on deleted items, restore rights, permanent purge | Low | OPEN |

---

## Resolution Template

When resolving a gap, document the solution using this format:

```markdown
### Gap #N: [Title]

**Milestone:** JX
**Status:** RESOLVED
**Date resolved:** YYYY-MM-DD

**Problem:**
[What could go wrong without this being addressed]

**Solution:**
[The rule/mechanism that solves it]

**Zanzibar check:**
[The specific permission check(s) needed]

**Implementation notes:**
[Any technical details for the developer]
```

---

## Resolved Gaps

(Solutions will be appended here as gaps are resolved)

