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

/**
 * Story 2.4: fetch (or lazy-create) the default `collection-view` for
 * a collection. Single-view-per-collection in this story.
 */
export const DEFAULT_COLLECTION_VIEW_QUERY = gql`
  query DefaultCollectionView($collectionId: ID!) {
    defaultCollectionView(collectionId: $collectionId) {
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

