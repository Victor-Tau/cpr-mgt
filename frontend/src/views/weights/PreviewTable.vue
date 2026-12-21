<script setup lang="ts">
import type { Row, Status } from '../../api/modules/weights'
import { defineTableColumns, ZTable } from '@codex-proxy/ui/table'
import PlanBadge from '../accounts/PlanBadge.vue'

const props = defineProps<{ rows: Row[], disabled: boolean }>()
const selected = defineModel<string[]>({ required: true })

const columns = defineTableColumns<Row>([
  { key: 'selection', type: 'selection', label: '全选可应用的账号', formatter: (_, row) => '应用 ' + row.label,
    selectable: row => !props.disabled && row.suggestedWeight !== null && row.suggestedWeight !== row.currentWeight },
  { key: 'label', label: '账号', kind: 'identity', size: 'xl' },
  { key: 'planType', label: '套餐', kind: 'meta', width: 82 },
  { key: 'startsAt', label: '订阅开始', kind: 'datetime', width: 168 },
  { key: 'expiresAt', label: '订阅到期', kind: 'datetime', width: 168 },
  { key: 'currentWeight', label: '当前权重', kind: 'numeric', width: 90 },
  { key: 'suggestedWeight', label: '建议权重', kind: 'numeric', width: 90 },
  { key: 'status', label: '状态', kind: 'status', width: 138 },
])

const labels: Record<Status, string> = {
  active: '订阅有效',
  initial: '未满排序天数',
  expired: '周期已结束',
  unknown: '订阅信息不足',
  excluded: '已停用编排',
  disabled: '账号已停用',
  unsupported: '不支持订阅查询',
}
</script>

<template>
  <ZTable :columns="columns" :data="rows" :selected-row-keys="selected" @update:selected-row-keys="selected = $event.map(String)">
    <template #label="{ row }">
      <div class="identity"><strong>{{ row.label }}</strong><small>{{ row.id }}</small></div>
    </template>
    <template #planType="{ row }"><PlanBadge v-if="row.planType" :label="row.planType" class="capitalize" /><span v-else>—</span></template>
    <template #suggestedWeight="{ row }">
      <strong :class="{ fast: row.suggestedWeight !== null && row.suggestedWeight !== row.currentWeight }">{{ row.suggestedWeight ?? '—' }}</strong>
    </template>
    <template #status="{ row }">
      <span class="badge" :class="row.status === 'active' ? 'normal' : row.status === 'expired' ? 'limited' : ''">{{ labels[row.status] }}</span>
    </template>
  </ZTable>
</template>
