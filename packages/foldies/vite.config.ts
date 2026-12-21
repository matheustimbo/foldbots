import { defineConfig } from 'vite';

export default defineConfig({
  root: 'gallery',
  build: { outDir: '../dist-gallery', emptyOutDir: true },
  server: { host: '127.0.0.1', port: 5199 },
  preview: { host: '127.0.0.1', port: 5199 },
});
