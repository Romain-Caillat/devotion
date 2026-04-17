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

