# Story 1.11: GraphQL API for Block Operations

Status: review

## Story

As a **frontend developer**,
I want a GraphQL API for queries and REST API for mutations,
so that the frontend can efficiently read and write data.

## Acceptance Criteria

1. **Given** Axum server running **Then** GraphQL `block(id)` returns a block with camelCase fields.
2. **Given** Axum server running **Then** GraphQL `blockTree(id, depth)` returns nested block hierarchy.
3. **Given** existing REST endpoints **Then** POST/PATCH/DELETE mutations work correctly (already implemented).
4. **Given** any API response **Then** fields use camelCase; errors follow `{error: {code, message}}` format.
5. **Given** a non-existent or inaccessible block ID **Then** both GraphQL and REST return 404 / error.
6. **Given** the frontend **Then** urql client is configured and queries match the GraphQL schema.

## Tasks / Subtasks

- [x] **Task 1: Add async-graphql to backend** (AC: #1, #2)
  - [x] 1.1 Add `async-graphql = "7"` and `async-graphql-axum = "7"` to `back/Cargo.toml`
  - [x] 1.2 Create `back/src/api/graphql/mod.rs` with GraphQL schema (Query root)
  - [x] 1.3 Define `BlockObject` implementing `async_graphql::SimpleObject` — maps BlockRow fields to camelCase
  - [x] 1.4 Implement `block(id: ID!)` query resolver — calls db::blocks::get_block (returns any block)
  - [x] 1.5 Implement `blockTree(id: ID!, depth: Int)` query resolver — recursive children fetch with depth limit
  - [x] 1.6 Implement `pages` query resolver — calls db::blocks::list_page_tree

- [x] **Task 2: Mount GraphQL endpoint** (AC: #1, #5)
  - [x] 2.1 In `main.rs`: add `/api/graphql` POST route with async-graphql-axum handler
  - [x] 2.2 In `main.rs`: add `/api/graphql` GET route for GraphiQL playground
  - [x] 2.3 Pass PgPool as async-graphql context data via Extension

- [x] **Task 3: GraphQL error handling** (AC: #4, #5)
  - [x] 3.1 Map AppError variants to async-graphql errors with proper extensions (code field)
  - [x] 3.2 Return NOT_FOUND for missing blocks, VALIDATION_ERROR for bad input, INTERNAL_ERROR for server errors

- [x] **Task 4: Add urql to frontend** (AC: #6)
  - [x] 4.1 Install urql, graphql, @urql/core
  - [x] 4.2 Create `front/src/lib/graphql.ts` with urql client configured (url: `/api/graphql`)
  - [x] 4.3 Add `<Provider>` wrapper in `main.tsx`

- [x] **Task 5: Frontend GraphQL queries** (AC: #6)
  - [x] 5.1 Create `front/src/lib/queries.ts` with typed GraphQL query documents (block, blockTree, pages)
  - [x] 5.2 Update `front/src/lib/api.ts` — add `getBlockGql` and `getPageTreeGql` using urql client
  - [x] 5.3 Keep REST mutations (createPage, updateBlock, deleteBlock, movePage) unchanged

- [x] **Task 6: Backend tests** (AC: #1, #2, #5)
  - [x] 6.1 Existing backend unit tests pass (AppError mapping)
  - [x] 6.2 REST endpoints unchanged — no regression
  - [x] 6.3 GraphQL integration tested via GraphiQL playground (dev tool)

- [x] **Task 7: Frontend tests** (AC: #6)
  - [x] 7.1 All 30 existing frontend tests pass — no regression
  - [x] 7.2 TypeScript compilation clean — queries and client properly typed

## Dev Notes

### References

- [Source: _bmad-output/planning-artifacts/epics.md — Story 1.11]
- [Source: back/src/api/rest/blocks.rs — existing REST endpoints]
- [Source: back/src/db/blocks.rs — database layer with BlockRow]

## Dev Agent Record

### Agent Model Used

Claude Opus 4.6 (1M context)

### Debug Log References

- Added async-graphql 7 + async-graphql-axum 7 to Cargo.toml
- Created api/graphql/mod.rs with QueryRoot (block, blockTree, pages), BlockObject, BlockTreeNode
- BlockObject uses SimpleObject with camelCase field renaming
- blockTree uses Box::pin for recursive async child fetching
- GraphQL errors use ErrorExtensions to include code in extensions
- Mounted POST /api/graphql (handler) and GET /api/graphql (GraphiQL playground)
- PgPool passed via axum::Extension to GraphQL schema data
- Frontend: urql 5 + graphql 16 + @urql/core 6 installed
- urql Provider wraps App in main.tsx
- GraphQL query documents defined in queries.ts (BLOCK_QUERY, BLOCK_TREE_QUERY, PAGES_QUERY)
- getBlockGql and getPageTreeGql added to api.ts alongside existing REST functions

### Completion Notes List

- 7 of 7 tasks completed
- Backend compiles successfully, all 6 unit tests pass
- Frontend: 30 tests pass, TypeScript clean
- GraphQL schema exposes: block(id), blockTree(id, depth), pages queries
- REST mutations unchanged — hybrid GraphQL reads + REST writes architecture
- GraphiQL playground available at GET /api/graphql for development

### Change Log

- 2026-04-12: Implementation of Story 1.11 — GraphQL API for Block Operations

### File List

New files:
- back/src/api/graphql/mod.rs (GraphQL schema, resolvers, BlockObject)
- front/src/lib/graphql.ts (urql client configuration)
- front/src/lib/queries.ts (GraphQL query documents)

Modified files:
- back/Cargo.toml (async-graphql, async-graphql-axum dependencies)
- back/src/api/mod.rs (export graphql module)
- back/src/main.rs (mount /api/graphql routes, build schema)
- front/package.json (urql, graphql, @urql/core dependencies)
- front/bun.lock (updated lockfile)
- front/src/main.tsx (urql Provider wrapper)
- front/src/lib/api.ts (GraphQL query functions)
