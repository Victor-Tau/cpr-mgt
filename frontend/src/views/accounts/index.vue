<script setup lang="ts">
import { ZButton } from '@codex-proxy/ui/button'
import { ZIconButton } from '@codex-proxy/ui/icon-button'
import { ZInput } from '@codex-proxy/ui/input'
import { ZPagination } from '@codex-proxy/ui/pagination'
import { ZSelect } from '@codex-proxy/ui/select'
import { defineTableColumns, ZTable } from '@codex-proxy/ui/table'
import { Gauge, Pencil, RefreshCw, Search, ShieldCheck, TriangleAlert, Users } from '@lucide/vue'
import { onMounted, useTemplateRef } from 'vue'
import AccountEditor from './AccountEditor.vue'
import { category, modes, statuses, useAccounts } from './useAccounts'
import type { Row } from './useAccounts'

const { counts, groups, plans, loading, error, notice, selected, query, status, group, plan, tier, page, size, sort, results, visible, targets, load, save } = useAccounts()
defineOptions({ name: 'AccountList' })

const editor = useTemplateRef('editor')
const metrics = [
  { key: 'all', label: '总账号', icon: Users },
  { key: 'normal', label: '可用账号', icon: ShieldCheck },
  { key: 'limited', label: '额度受限', icon: Gauge },
  { key: 'pending', label: '待处理', icon: TriangleAlert },
] as const
const statusOptions = [
  ...Object.entries(statuses).map(([value, label]) => ({ value, label })),
  { value: 'limited', label: '额度受限' }, { value: 'pending', label: '待处理' },
]
const columns = defineTableColumns<Row>([
  { key: 'selection', type: 'selection', reserveSelection: true, label: '选择当前页', formatter: (_, r) => '选择 ' + (r.name || r.id) },
  { key: 'name', label: '账号', kind: 'identity', minWidth: 190, size: 'xl', sortable: true },
  { key: 'status', label: '状态', kind: 'status', width: 100, sortable: true },
  { key: 'planTypeDisplay', label: '套餐', kind: 'meta', size: 'sm', sortable: true },
  { key: 'groups', label: '账号分组', kind: 'text', size: 'lg' },
  { key: 'weight', label: '权重', kind: 'numeric', width: 76, sortable: true },
  { key: 'mode', label: '服务档位', kind: 'meta', width: 124, sortable: true },
  { key: 'actions', label: '操作', kind: 'actions', align: 'center', width: 68 },
])
onMounted(load)
</script>

<template>
  <nav class="metrics" aria-label="账号概览">
    <button v-for="item in metrics" :key="item.key" class="surface metric" :class="item.key"
      :aria-pressed="(status || 'all') === item.key" @click="status = item.key === 'all' ? undefined : item.key">
      <span>{{ item.label }}</span>
      <strong>{{ loading ? '–' : counts[item.key] }}</strong>
      <span class="symbol"><component :is="item.icon" :size="20" /></span>
    </button>
  </nav>
  <section class="surface panel" aria-label="账号列表">
    <div class="toolbar">
      <ZInput v-model="query" class="search" :prefix-icon="Search" clearable aria-label="搜索账号" placeholder="搜索名称、邮箱或账号 ID" />
      <ZSelect v-model="group" :options="groups" clearable filterable placeholder="全部分组" aria-label="账号分组" />
      <ZSelect v-model="status" :options="statusOptions" clearable placeholder="全部状态" aria-label="账号状态" />
      <ZSelect v-model="plan" :options="plans" clearable placeholder="全部套餐" aria-label="订阅套餐" />
      <ZSelect v-model="tier" :options="modes" clearable placeholder="全部档位" aria-label="服务档位筛选" />
      <ZButton :icon="RefreshCw" :loading="loading" :disabled="loading" aria-label="刷新账号" @click="load" />
      <ZButton type="primary" :icon="Pencil" :disabled="!targets.length || loading" @click="editor?.edit(targets)">批量编辑</ZButton>
    </div>
    <div v-if="targets.length" class="selection">
      已选 {{ targets.length }} 个账号
      <ZButton v-if="targets.length < results.length" text @click="selected = results.map(r => r.id)">选择全部 {{ results.length }} 个筛选结果</ZButton>
      <ZButton text @click="selected = []">取消选择</ZButton>
    </div>
    <p v-if="error" role="alert" class="message">{{ error }}</p>
    <p v-if="notice" role="status" class="success">{{ notice }}</p>
    <ZTable v-model:selected-row-keys="selected" :columns="columns" :data="visible" :sort="sort" :loading="loading"
      empty-text="暂无匹配的 OpenAI 账号" @sort-change="sort = $event">
      <template #name="{ row }">
        <div class="identity">
          <strong>{{ row.name || row.email || row.id }}</strong>
          <small>{{ row.email && row.email !== row.name ? row.email : row.id }}</small>
          <small class="compact-meta">{{ row.planTypeDisplay }} · {{ statuses[row.status] ?? row.status }} · {{ modes.find(m => m.value === row.mode)?.label }}</small>
        </div>
      </template>
      <template #status="{ row }">
        <span class="badge" :class="category(row.status)">{{ statuses[row.status] || row.status }}</span>
      </template>
      <template #groups="{ row }">
        <span v-if="!row.groups.length" class="muted">未分组</span>
        <span v-for="g in row.groups" :key="g.id" class="group-tag">{{ g.name }}</span>
      </template>
      <template #mode="{ row }">
        <span :class="row.mode">{{ modes.find(m => m.value === row.mode)?.label }}</span>
        <small v-if="row.models.length" class="block">{{ row.models.length }} 个模型</small>
      </template>
      <template #actions="{ row }">
        <ZIconButton text type="primary" :disabled="loading" :aria-label="'编辑 ' + (row.name || row.id)" @click="editor?.edit([row])"><Pencil /></ZIconButton>
      </template>
    </ZTable>
    <ZPagination v-model:current-page="page" v-model:page-size="size" :page-sizes="[10, 20, 50, 100]" :total="results.length" :disabled="loading" />
  </section>
  <AccountEditor ref="editor" :save="save" />
</template>
