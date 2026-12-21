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
  plugins: [
    vue(),
    tailwindcss(),
    {
      name: 'plugin-classic-script',
      apply: 'build',
      // 宿主只接收经典脚本，保留 Vite 生成的资源路径并在页面解析后挂载
      transformIndexHtml: {
        order: 'post',
        handler(html) {
          const page = html.replace('type="module" crossorigin', 'defer')
          if (!page.includes('<script defer src="./app.js">') || /<script\b[^>]*\btype=["']?module\b/i.test(page))
            throw new Error('插件管理页必须使用单个延迟加载的经典脚本 app.js')
          return page
        },
      },
    },
  ],
  resolve: {
    alias: { '@codex-proxy/ui/styles.css': fileURLToPath(new URL(stylesheet, uiRoot)) },
    conditions: ['codex-proxy-source', 'module', 'browser', 'development|production'],
  },
  optimizeDeps: { exclude: ['@codex-proxy/ui'] },
  build: {
    modulePreload: false,
    cssCodeSplit: false,
    rolldownOptions: {
      output: { format: 'iife', entryFileNames: 'app.js', assetFileNames: 'app[extname]', codeSplitting: false },
    },
  },
})
