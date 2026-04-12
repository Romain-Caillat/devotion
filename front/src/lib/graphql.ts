import { Client, cacheExchange, fetchExchange } from 'urql'

export const graphqlClient = new Client({
  url: '/api/graphql',
  exchanges: [cacheExchange, fetchExchange],
})
