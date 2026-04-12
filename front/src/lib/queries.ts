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

export const BLOCK_TREE_QUERY = gql`
  query BlockTree($id: ID!, $depth: Int) {
    blockTree(id: $id, depth: $depth) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdAt
      updatedAt
      children {
        id
        type
        parentId
        sortOrder
        version
        properties
        encryptionTier
        alive
        createdAt
        updatedAt
        children {
          id
          type
          parentId
          sortOrder
          version
          properties
          createdAt
          updatedAt
        }
      }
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

export const PAGES_QUERY = gql`
  query Pages {
    pages {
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
