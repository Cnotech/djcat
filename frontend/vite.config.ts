import process from 'node:process';
import { fileURLToPath } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const target = process.env.DJCAT_DEV_BACKEND || 'http://127.0.0.1:3000';
// Axum's WebSocket origin check uses the browser-facing Host.
const proxy = { target, changeOrigin: false };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  build: {
    license: { fileName: 'assets/licenses.md' },
    rollupOptions: { output: { manualChunks: { leaflet: ['leaflet'] } } },
  },
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    proxy: {
      '/api/': proxy,
      '/artists': proxy,
      '/settings/': proxy,
      '/images/': proxy,
      '/media-status': { ...proxy, ws: true },
    },
  },
});
