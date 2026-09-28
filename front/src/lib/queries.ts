import { gql } from 'urql'

export const BLOCK_QUERY = gql`
  query Block($id: ID!) {
    block(id: $id) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

export const BLOCK_CHANGED_SUBSCRIPTION = gql`
  subscription BlockChanged {
    blockChanged {
      id
      eventType
      blockType
      parentId
      collectionId
    }
  }
`

/**
 * Story 2.3: fetch the direct page-typed children (entries) of a collection.
 * Ordered by sort_order ASC, created_at ASC.
 */
export const COLLECTION_ENTRIES_QUERY = gql`
  query CollectionEntries($collectionId: ID!) {
    collectionEntries(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/** databases/embed-linked-views — a linked view and the database it
 *  shows. NOT_FOUND unless the reader can read the page and the source. */
export const LINKED_VIEW_QUERY = gql`
  query LinkedView($id: ID!) {
    linkedView(id: $id) {
      view {
        id
        type
        parentId
        sortOrder
        version
        properties
        encryptionTier
        alive
        createdBy
        updatedBy
        createdAt
        updatedAt
      }
      source {
        id
        type
        parentId
        sortOrder
        version
        properties
        encryptionTier
        alive
        createdBy
        updatedBy
        createdAt
        updatedAt
      }
    }
  }
`

/**
 * Every view of a collection, in tab order (lazy default "Table" view
 * when there is none).
 */
export const COLLECTION_VIEWS_QUERY = gql`
  query CollectionViews($collectionId: ID!) {
    collectionViews(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`


/**
 * Story 2.10 — title-prefix search over a collection's entries for the
 * Relation cell's popover picker. Server-side paginated; cap at 50.
 * Empty `query` returns the most-recently-updated 50 entries. The
 * `excludeEntryId` optional argument is the self-relation guard —
 * passed when the picker renders inside a row of the same target
 * collection so the source row's id is dropped from the results.
 */
export const SEARCH_COLLECTION_ENTRIES_QUERY = gql`
  query SearchCollectionEntries(
    $collectionId: ID!
    $query: String!
    $limit: Int = 50
    $excludeEntryId: ID
  ) {
    searchCollectionEntries(
      collectionId: $collectionId
      query: $query
      limit: $limit
      excludeEntryId: $excludeEntryId
    ) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.10 — batched id-resolver for Relation chip titles. Caller
 * (TableView's batched useEffect) issues one query per visible-relation
 * set change instead of N per-cell `block(id)` queries. Soft-deleted
 * ids drop silently — caller renders an "Unresolved" chip. Server caps
 * at 200 ids per request; clients should never approach that limit
 * under realistic visible-row counts.
 */
export const BLOCKS_BY_IDS_QUERY = gql`
  query BlocksByIds($ids: [ID!]!) {
    blocksByIds(ids: $ids) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.4: fetch entries with optional filter / sort / group-by.
 * When all three args are empty arrays / null groupBy, the server
 * short-circuits to the Story 2.3 fast path.
 *
 * `$filters` / `$sorts` are non-null lists with default `[]` —
 * matches the server's `Vec<T>` + `#[graphql(default)]` which
 * generates `[FilterInput!]! = []` in the schema. Passing a nullable
 * variable here would be a type mismatch.
 */
export const FILTERED_COLLECTION_ENTRIES_QUERY = gql`
  query FilteredCollectionEntries(
    $collectionId: ID!
    $filters: [FilterInput!]! = []
    $sorts: [SortInput!]! = []
    $groupBy: String
  ) {
    collectionEntries(
      collectionId: $collectionId
      filters: $filters
      sorts: $sorts
      groupBy: $groupBy
    ) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`


/**
 * `databases/compute-columns` — footer totals of a Table view, computed
 * by the server over the rows `filters` keep.
 */
export const COLLECTION_TOTALS_QUERY = gql`
  query CollectionTotals($collectionId: ID!, $filters: [FilterInput!]! = []) {
    collectionTotals(collectionId: $collectionId, filters: $filters)
  }
`

/**
 * `databases/compute-columns` — the databases (readable by the caller)
 * holding a relation column that points at this one: rollup sources.
 */
export const INCOMING_RELATIONS_QUERY = gql`
  query IncomingRelations($collectionId: ID!) {
    incomingRelations(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 4.3 — direct-attached permission tuples for a block. Caller
 * must have ≥ Viewer; otherwise the server returns NOT_FOUND.
 */
export const PERMISSIONS_BY_OBJECT_QUERY = gql`
  query PermissionsByObject($objectId: ID!) {
    permissionsByObject(objectId: $objectId) {
      id
      relation
      subjectType
      subjectId
      subjectLabel
      grantedBy
      createdAt
    }
  }
`

/**
 * Story 4.3 — caller's effective relation on a block. Returns the
 * wire string ('viewer'..'owner') or 'none' when no access.
 */
export const EFFECTIVE_ROLE_ON_BLOCK_QUERY = gql`
  query EffectiveRoleOnBlock($blockId: ID!) {
    effectiveRoleOnBlock(blockId: $blockId)
  }
`

/**
 * Story 4.4 — anchor + scope for the current guest session. The
 * request carries the `X-Share-Token` header; the resolver reads the
 * share token row keyed by the guest's pseudo-identity and returns
 * the anchor block id + type so `<GuestView>` can dispatch.
 */
export const SHARE_TOKEN_CONTEXT_QUERY = gql`
  query ShareTokenContext {
    shareTokenContext {
      objectId
      blockType
      scopedBlocks
      expiresAt
    }
  }
`

/** platform/work-offline — one page of a database's changes (entries
 *  and views, trashed ones with `alive: false`), for the catch-up. */
export const CHANGED_SINCE_QUERY = gql`
  query ChangedSince($collectionId: ID!, $after: ChangeCursorInput, $limit: Int) {
    changedSince(collectionId: $collectionId, after: $after, limit: $limit) {
      blocks {
        id
        type
        parentId
        sortOrder
        version
        properties
        encryptionTier
        alive
        createdBy
        updatedBy
        createdAt
        updatedAt
      }
      nextCursor {
        updatedAt
        id
      }
      resumeFrom {
        updatedAt
        id
      }
    }
  }
`

/** platform/work-offline — ids of a database's alive entries, for the
 *  reconcile pass. */
export const ENTRY_IDS_QUERY = gql`
  query EntryIds($collectionId: ID!) {
    entryIds(collectionId: $collectionId)
  }
`
