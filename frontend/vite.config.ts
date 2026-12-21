import { fileURLToPath } from 'node:url'
import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vite'
import ui from './node_modules/@codex-proxy/ui/package.json' with { type: 'json' }

// Tailwind 的 CSS 解析器不会自动使用 Vite 的源码条件
const uiRoot = new URL('./node_modules/@codex-proxy/ui/', import.meta.url)
const stylesheet = ui.exports['./styles.css']['codex-proxy-source']

export default defineConfig({
  base: './',
  plugins: [vue(), tailwindcss()],
  resolve: {
    alias: { '@codex-proxy/ui/styles.css': fileURLToPath(new URL(stylesheet, uiRoot)) },
    conditions: ['codex-proxy-source', 'module', 'browser', 'development|production'],
  },
  optimizeDeps: { exclude: ['@codex-proxy/ui'] },
  build: {
    modulePreload: false,
    rolldownOptions: {
      output: { entryFileNames: 'app.js', assetFileNames: 'app[extname]', codeSplitting: false },
    },
  },
})
