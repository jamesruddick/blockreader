import path from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': path.resolve(import.meta.dirname, 'src') } },
  server: {
    port: 5173,
    strictPort: true,
    // The server accepts changes only from its own address.
    proxy: {
      '/api': {
        target: process.env.BLOCKREADER_API ?? 'http://localhost:8400',
        changeOrigin: true,
        headers: { origin: process.env.BLOCKREADER_API ?? 'http://localhost:8400' },
      },
    },
  },
  build: { assetsInlineLimit: 0 },
  test: { include: ['src/**/*.test.ts'] },
});
