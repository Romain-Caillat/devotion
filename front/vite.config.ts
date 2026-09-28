import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import path from 'path'
import { buildInfo } from './build-plugins/buildInfo'
import { componentNames } from './build-plugins/componentNames'

export default defineConfig({
  // platform/report-ui-feedback — debug reports name the build they come
  // from and the components under the pointer (build-plugins/).
  plugins: [react(), tailwindcss(), buildInfo(__dirname), componentNames()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
    },
  },
  server: {
    port: 3334,
    strictPort: true,
    proxy: {
      // HTTP + WebSocket proxy — ws: true forwards upgrade requests to the
      // backend so /api/collab/{id} (y-websocket) and /api/graphql/ws
      // (GraphQL subscriptions) work in dev.
      '/api': {
        target: 'http://localhost:3333',
        changeOrigin: true,
        ws: true,
      },
      // calendar-server/serve-caldav — calendar apps talk to the CalDAV
      // routes, which live outside /api (RFC 6764 discovery included).
      '/dav': { target: 'http://localhost:3333', changeOrigin: true },
      '/.well-known/caldav': { target: 'http://localhost:3333', changeOrigin: true },
      '/.well-known/carddav': { target: 'http://localhost:3333', changeOrigin: true },
    },
  },
})
