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

