<script setup lang="ts">
import type { BatchResult, BucketSettings, ResetCreditAutomation } from '../../api/modules/accountSettings'
import type { Row } from './useAccounts'
import { ZButton } from '@codex-proxy/ui/button'
import { ZDialog } from '@codex-proxy/ui/dialog'
import { ZInput } from '@codex-proxy/ui/input'
import { ZSegmented } from '@codex-proxy/ui/segmented'
import { computed, ref, shallowRef } from 'vue'
import { resetCreditAutomation, saveQuotaSettings } from '../../api/modules/accountSettings'

const emit = defineEmits<{ quotaSaved: [results: BatchResult<Record<string, BucketSettings>>[]] }>()
const open = ref(false)
const batch = ref(false)
const targets = shallowRef<Row[]>([])
const tab = ref('quota')
const busy = ref(false)
const automation = ref('keep')
const states = shallowRef(new Map<string, BatchResult<ResetCreditAutomation>>())
const feedback = ref('')
const failures = ref<{ accountId: string, error: string }[]>([])
const keep = { value: 'keep', label: '不修改' }
const tabs = [{ value: 'quota', label: '额度桶' }, { value: 'automation', label: '自动使用重置卡' }]
const limitOptions = [keep, { value: 'set', label: '设置上限' }, { value: 'clear', label: '不限额' }]
const warmupOptions = [keep, { value: 'set', label: '启用' }, { value: 'clear', label: '关闭' }]
const automationOptions = [keep, { value: 'on', label: '启用' }, { value: 'off', label: '关闭' }]
const quotaTargets = computed(() => targets.value.filter(row => row.capabilities?.quotaSettingsSupported))
const automationTargets = computed(() => targets.value.filter(row => row.capabilities?.consumeResetCredit))

function bucketLabels(row: Row) {
  const labels = new Map(Object.keys(row.quotaSettings ?? {}).map(key => [key, key]))
  for (const window of row.quota?.windows ?? []) {
    if (window.accountWide)
      labels.set(window.key, [window.limitName, window.windowLabelDisplay].filter(Boolean).join(' · ') || window.key)
    else
      labels.delete(window.key)
  }
  return labels
}

const accountBuckets = computed(() => new Map(quotaTargets.value.map(row => [row.id, bucketLabels(row)])))
const buckets = computed(() => {
  const result = new Map<string, { label: string, ids: Set<string> }>()
  for (const [id, labels] of accountBuckets.value) {
    for (const [key, label] of labels) {
      const bucket = result.get(key) ?? { label, ids: new Set() }
      bucket.ids.add(id)
      result.set(key, bucket)
    }
  }
  return result
})

function quotaDraft() {
  const single = batch.value ? undefined : quotaTargets.value[0]
  return [...buckets.value]
    .map(([key, { label }]) => ({
      key,
      label,
      limitAction: 'keep',
      limit: String(single?.quotaSettings?.[key]?.limitPercent ?? ''),
      warmupAction: 'keep',
      model: single?.quotaSettings?.[key]?.warmup?.model ?? '',
    }))
}

const drafts = ref<ReturnType<typeof quotaDraft>>([])
const modified = computed(() => drafts.value.filter(row => row.limitAction !== 'keep' || row.warmupAction !== 'keep'))
const invalid = computed(() => drafts.value.some((row) => {
  const model = row.model.trim()
  return (row.limitAction === 'set' && !/^(?:[1-9]\d?|100)$/.test(row.limit))
    || (row.warmupAction === 'set' && (!model || new TextEncoder().encode(model).length > 128 || /\p{Cc}/u.test(model)))
}))
const canSave = computed(() => !busy.value && (tab.value === 'quota'
  ? modified.value.length > 0 && !invalid.value
  : automationTargets.value.length > 0 && automation.value !== 'keep'))

function bucketValue(key: string, field: 'limitPercent' | 'warmup') {
  const values = new Set(quotaTargets.value.filter(row => buckets.value.get(key)?.ids.has(row.id)).map((row) => {
    const current = row.quotaSettings?.[key]
    if (field === 'warmup') return current?.warmup?.model ?? '关闭'
    return current?.limitPercent == null ? '不限额' : `${current.limitPercent}%`
  }))
  return values.size === 1 ? [...values][0] : '各账号设置不同'
}

function storeAutomation(items: BatchResult<ResetCreditAutomation>[]) {
  states.value = new Map([...states.value, ...items.map(item => [item.accountId, item] as const)])
}

async function switchTab(value: string | number | undefined) {
  if (busy.value || (value !== 'quota' && value !== 'automation')) return
  tab.value = value
  failures.value = []
  feedback.value = ''
  if (value === 'automation' && automationTargets.value.length && !states.value.size) {
    busy.value = true
    try {
      await resetCreditAutomation(automationTargets.value.map(row => row.id), undefined, storeAutomation)
    }
    finally {
      busy.value = false
    }
  }
}

function edit(accounts: Row[], isBatch = false) {
  targets.value = accounts
  batch.value = isBatch
  drafts.value = quotaDraft()
  automation.value = 'keep'
  states.value = new Map()
  open.value = true
  void switchTab(quotaTargets.value.length ? 'quota' : 'automation')
}

async function submit() {
  if (!canSave.value) return
  busy.value = true
  feedback.value = ''
  failures.value = []
  let count = 0
  function record<T>(items: BatchResult<T>[]) {
    for (const item of items) {
      if ('error' in item) failures.value.push(item)
      else count++
    }
  }
  try {
    if (tab.value === 'quota') {
      const changes = Object.fromEntries(modified.value.map((row) => {
        const change: Partial<BucketSettings> = {}
        if (row.limitAction !== 'keep')
          change.limitPercent = row.limitAction === 'clear' ? null : Number(row.limit)
        if (row.warmupAction !== 'keep')
          change.warmup = row.warmupAction === 'clear' ? null : { model: row.model.trim() }
        return [row.key, change]
      }))
      const groups = new Map<string, { ids: string[], changes: typeof changes }>()
      for (const [id, labels] of accountBuckets.value) {
        const entries = Object.entries(changes).filter(([key]) => labels.has(key))
        if (!entries.length) continue
        const key = JSON.stringify(entries.map(([bucket]) => bucket))
        const group = groups.get(key) ?? { ids: [], changes: Object.fromEntries(entries) }
        group.ids.push(id)
        groups.set(key, group)
      }
      for (const group of groups.values()) {
        await saveQuotaSettings(group.ids, group.changes, (items) => {
          record(items)
          const updated = new Map(items.flatMap(item => 'data' in item ? [[item.accountId, item.data] as const] : []))
          targets.value = targets.value.map(row => updated.has(row.id) ? { ...row, quotaSettings: updated.get(row.id) } : row)
          emit('quotaSaved', items)
        })
      }
      if (!failures.value.length) drafts.value = quotaDraft()
    }
    else {
      await resetCreditAutomation(automationTargets.value.map(row => row.id), automation.value === 'on', (items) => {
        record(items)
        storeAutomation(items)
      })
      if (!failures.value.length) automation.value = 'keep'
    }
    feedback.value = `已保存 ${count} 个账号`
  }
  finally {
    busy.value = false
  }
}

function accountLabel(row?: Row) {
  return row?.name || row?.email || row?.id
}

function automationLabel(id: string) {
  const result = states.value.get(id)
  if (!result) return '查询中'
  if ('error' in result) return result.error
  const { enabled, alsoOnExpiry, weeklyTriggerRemainingPercent } = result.data
  if (!enabled) return '已关闭'
  if (alsoOnExpiry) return '已启用（混合触发）'
  return weeklyTriggerRemainingPercent === null ? '已启用（临期触发）' : '已启用（周额度触发）'
}

defineExpose({ edit })
</script>

<template>
  <ZDialog v-model="open" :draggable="false" :title="batch ? '批量编辑额度与重置卡' : '编辑额度与重置卡'"
    :before-close="() => !busy" width="38rem">
    <div class="form-stack">
      <div class="muted">{{ batch ? '已选择 ' + targets.length + ' 个账号' : accountLabel(targets[0]) }}</div>
      <ZSegmented :model-value="tab" :options="tabs" :disabled="busy" aria-label="账号配置项目" @update:model-value="switchTab" />

      <template v-if="tab === 'quota'">
        <p v-if="quotaTargets.length < targets.length" class="muted">有 {{ targets.length - quotaTargets.length }} 个账号不支持额度桶设置</p>
        <p v-if="!drafts.length" class="muted">暂无可编辑的通用额度桶</p>
        <section v-for="row in drafts" :key="row.key" class="field quota-bucket">
          <div>
            <strong :title="row.key">{{ row.label }}</strong>
            <small v-if="batch" class="block">适用于 {{ buckets.get(row.key)?.ids.size }} / {{ targets.length }} 个所选账号</small>
          </div>
          <div class="settings-pair">
            <div class="field">
              <small>使用上限 · 当前 {{ bucketValue(row.key, 'limitPercent') }}</small>
              <ZSegmented v-model="row.limitAction" :options="limitOptions" :disabled="busy" :aria-label="row.label + '使用上限'" />
              <ZInput v-if="row.limitAction === 'set'" v-model="row.limit" :disabled="busy" type="number"
                min="1" max="100" step="1" :aria-label="row.label + '使用上限百分比'" placeholder="1–100%" />
            </div>
            <div class="field">
              <small>到期预热 · 当前 {{ bucketValue(row.key, 'warmup') }}</small>
              <ZSegmented v-model="row.warmupAction" :options="warmupOptions" :disabled="busy" :aria-label="row.label + '到期预热'" />
              <ZInput v-if="row.warmupAction === 'set'" v-model="row.model" :disabled="busy"
                :aria-label="row.label + '预热模型 ID'" placeholder="输入模型 ID" />
            </div>
          </div>
        </section>
        <p v-if="invalid" class="message" role="alert">使用上限须为 1–100 的整数，启用预热时须填写有效的模型 ID</p>
      </template>

      <template v-else>
        <p v-if="automationTargets.length < targets.length" class="muted">有 {{ targets.length - automationTargets.length }} 个账号不支持自动使用重置卡</p>
        <p v-if="automationTargets.length" class="muted">启用后，CPR 按宿主策略自动使用重置卡。</p>
        <details v-if="automationTargets.length" :open="!batch">
          <summary>当前状态</summary>
          <p v-for="row in automationTargets" :key="row.id">{{ accountLabel(row) }} · {{ automationLabel(row.id) }}</p>
        </details>
        <ZSegmented v-model="automation" :options="automationOptions" :disabled="busy || !automationTargets.length" aria-label="自动使用重置卡" />
      </template>

      <p v-if="feedback" class="success" role="status">{{ feedback }}</p>
      <details v-if="failures.length" open class="message" role="alert">
        <summary>{{ failures.length }} 个账号保存失败或结果未确认</summary>
        <p v-for="item in failures" :key="item.accountId">
          {{ accountLabel(targets.find(row => row.id === item.accountId)) }} · {{ item.error }}
        </p>
      </details>
    </div>
    <template #footer>
      <ZButton :disabled="busy" @click="open = false">关闭</ZButton>
      <ZButton type="primary" :disabled="!canSave" :loading="busy" @click="submit">保存更改</ZButton>
    </template>
  </ZDialog>
</template>
