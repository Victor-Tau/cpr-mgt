<script setup lang="ts">
import { ZConfigProvider } from '@codex-proxy/ui/config-provider'
import { zhHans } from '@codex-proxy/ui/locale'
import Accounts from './views/accounts/index.vue'
import Weights from './views/weights/index.vue'

// 页面导航、标题和主题由宿主提供
const pages = { accounts: Accounts, 'subscription-weights': Weights }
const pageId = window.codexProxyPlugin?.page.id
</script>

<template>
  <ZConfigProvider :locale="zhHans">
    <main>
      <component :is="pages[pageId]" v-if="pageId && Object.hasOwn(pages, pageId)" />
      <p v-else role="alert">请从 Codex Proxy 的账号配置页面打开</p>
    </main>
  </ZConfigProvider>
</template>
