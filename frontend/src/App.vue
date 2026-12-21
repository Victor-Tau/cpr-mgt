<script setup lang="ts">
import type { Mode } from './api/modules/policies'
import { ZButton } from '@codex-proxy/ui/button'
import { ZInput } from '@codex-proxy/ui/input'
import { Check, ChevronLeft, ChevronRight, CircleAlert, Gauge, Info, RefreshCw, Search, UsersRound, Zap, ZapOff } from '@lucide/vue'
import { computed, onMounted, ref, watch } from 'vue'
import AccountRow from './components/AccountRow.vue'
import { usePolicies } from './usePolicies'

const { rows, snapshot, changes, loading, saving, saved, error, reset, load, save } = usePolicies()
const query = ref('')
const filter = ref<Mode | 'all'>('all')
const page = ref(1)
const pageSize = 15
const busy = computed(() => loading.value || saving.value)
const metrics = [
  { mode: 'all', label: '全部账号', icon: UsersRound },
  { mode: 'fast', label: 'Fast', icon: Zap },
  { mode: 'ultrafast', label: 'Ultrafast', icon: Gauge },
  { mode: 'disabled', label: '禁用加速', icon: ZapOff },
] as const

// 按已保存的模式筛选，切换档位时保留正在编辑的行
const counts = computed(() => {
  const result = { all: rows.value.length, fast: 0, ultrafast: 0, disabled: 0, inherit: 0 }
  for (const row of rows.value)
    result[snapshot.value.rules[row.id]?.mode ?? 'inherit']++
  return result
})
const results = computed(() => {
  const term = query.value.trim().toLowerCase()
  return rows.value.filter(row =>
    (filter.value === 'all' || (snapshot.value.rules[row.id]?.mode ?? 'inherit') === filter.value)
    && [row.name, row.id, row.email].some(value => value?.toLowerCase().includes(term)))
})
const pages = computed(() => Math.max(1, Math.ceil(results.value.length / pageSize)))
const visible = computed(() => results.value.slice((page.value - 1) * pageSize, page.value * pageSize))
watch([query, filter], () => { page.value = 1 })
watch(pages, n => { page.value = Math.min(page.value, n) })
watch(changes, () => { if (changes.value.size) saved.value = false })
onMounted(load)
</script>

<template>
  <main :aria-busy="busy">
    <nav aria-label="按已保存的模式筛选" class="metrics">
      <button
        v-for="item in metrics" :key="item.mode" type="button" class="metric surface"
        :class="item.mode" :aria-pressed="filter === item.mode" @click="filter = item.mode"
      >
        <span class="symbol"><component :is="item.icon" :size="19" /></span>
        <span>{{ item.label }}</span>
        <strong>{{ loading ? '–' : counts[item.mode] }}</strong>
      </button>
    </nav>
    <section class="surface list" aria-label="账号规则">
      <header class="toolbar">
        <div class="search">
          <ZInput v-model="query" :prefix-icon="Search" clearable aria-label="搜索账号" placeholder="搜索名称、邮箱或账号 ID" />
        </div>
        <button type="button" class="inherit-filter" :aria-pressed="filter === 'inherit'" @click="filter = filter === 'inherit' ? 'all' : 'inherit'">
          仅继承 · {{ counts.inherit }}
        </button>
        <div class="actions">
          <span class="status" role="status">
            <template v-if="changes.size">{{ changes.size }} 项待保存</template>
            <template v-else-if="saved"><Check :size="15" /> 已保存</template>
          </span>
          <ZButton v-if="changes.size" :disabled="busy" @click="reset">撤销更改</ZButton>
          <ZButton v-else :icon="RefreshCw" :loading="loading" :disabled="busy" aria-label="刷新账号" @click="load" />
          <ZButton type="primary" :loading="saving" :disabled="busy || !changes.size" @click="save">保存更改</ZButton>
        </div>
      </header>
      <div v-if="error" class="message" role="alert">
        <CircleAlert :size="17" /> {{ error }}
        <ZButton :disabled="busy" size="small" @click="load">{{ changes.size ? '放弃更改并重新加载' : '重新加载' }}</ZButton>
      </div>
      <div v-if="loading" class="empty" role="status">正在加载账号…</div>
      <template v-else-if="visible.length">
        <ol>
          <AccountRow
            v-for="row in visible" :key="row.id" :row="row" :dirty="changes.has(row.id)"
            :disabled="busy" @mode="row.mode = $event" @models="row.modelText = $event"
          />
        </ol>
        <footer v-if="pages > 1">
          <span>共 {{ results.length }} 个账号</span>
          <ZButton aria-label="上一页" :icon="ChevronLeft" :disabled="page === 1" @click="page--" />
          {{ page }} / {{ pages }}
          <ZButton aria-label="下一页" :icon="ChevronRight" :disabled="page === pages" @click="page++" />
        </footer>
      </template>
      <div v-else-if="!error" class="empty">
        <UsersRound :size="28" />
        {{ rows.length ? '没有匹配的账号' : '暂无 OpenAI 账号' }}
        <ZButton v-if="rows.length" text @click="query = ''; filter = 'all'">清除筛选</ZButton>
      </div>
    </section>
    <p class="note">
      <Info :size="15" />
      <span>继承保留宿主策略，禁用加速会将快速请求降至标准档。Fast 和 Ultrafast 会覆盖分组选择，模型不支持时不会自动降档，可能增加费用或导致请求失败</span>
    </p>
  </main>
</template>
