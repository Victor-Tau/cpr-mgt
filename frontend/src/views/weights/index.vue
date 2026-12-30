<script setup lang="ts">
import { computed, onMounted, shallowRef, useTemplateRef } from 'vue'
import { applyPreview, getOptions, queryPreview } from '../../api/modules/weights'
import type { Options, Order, Preview } from '../../api/modules/weights'
import { ZButton } from '@codex-proxy/ui/button'
import { ZSelect } from '@codex-proxy/ui/select'
import { ZSegmented } from '@codex-proxy/ui/segmented'
import { Settings2, CalendarClock } from '@lucide/vue'
import PreviewTable from './PreviewTable.vue'
import SettingsDialog from './SettingsDialog.vue'

defineOptions({ name: 'SubscriptionWeights' })

const settingsDialog = useTemplateRef('settingsDialog')
const options = shallowRef<Options>()
const groupIds = shallowRef<string[]>([])
const planTypes = shallowRef<string[]>([])
const order = shallowRef<Order>('startsAt')
const preview = shallowRef<Preview>()
const selected = shallowRef<string[]>([])
const pending = shallowRef<'load' | 'query' | 'apply'>()
const failure = shallowRef('')
const notice = shallowRef('')
const planOptions = computed(() => options.value?.planTypes.map(plan => ({ value: plan, label: plan })) ?? [])
const groups = computed(() => options.value?.groups.map(g => ({ value: g.id, label: g.name })) ?? [])
const ordering = [{ label: '开始时间优先', value: 'startsAt' }, { label: '到期时间优先', value: 'expiresAt' }]
const canQuery = computed(() => Boolean(groupIds.value.length && planTypes.value.length && !pending.value))
const canApply = computed(() => Boolean(preview.value?.previewId && selected.value.length && !pending.value))

function clearPreview() {
  preview.value = undefined
  selected.value = []
  failure.value = ''
  notice.value = ''
}

async function load() {
  pending.value = 'load'
  failure.value = ''
  try {
    const result = await getOptions()
    options.value = result
    groupIds.value = groupIds.value.filter(id => result.groups.some(group => group.id === id))
    const availablePlans = planTypes.value.filter(plan => result.planTypes.includes(plan))
    const defaultPlan = result.planTypes.includes('plus') ? 'plus' : result.planTypes[0]
    planTypes.value = availablePlans.length || !defaultPlan ? availablePlans : [defaultPlan]
  }
  catch (error) {
    options.value = undefined
    failure.value = error instanceof Error ? error.message : '加载分组失败'
  }
  finally {
    pending.value = undefined
  }
}

async function query() {
  if (!canQuery.value || !options.value) return
  clearPreview()
  pending.value = 'query'
  try {
    const result = await queryPreview(options.value.version, groupIds.value, planTypes.value, order.value)
    preview.value = result
    selected.value = result.rows.filter(row => row.suggestedWeight !== null && row.suggestedWeight !== row.currentWeight).map(row => row.id)
    if (result.rows.length === 0) notice.value = '所选分组中没有匹配所选套餐的账号'
    else if (!selected.value.length) notice.value = '当前没有可应用的权重变更'
  }
  catch (error) {
    failure.value = error instanceof Error ? error.message : '查询订阅失败'
  }
  finally {
    pending.value = undefined
  }
}

async function apply() {
  const id = preview.value?.previewId
  if (!id || !canApply.value) return
  failure.value = ''
  notice.value = ''
  pending.value = 'apply'
  try {
    const result = await applyPreview(id, selected.value)
    notice.value = `已更新 ${result.applied} 个账号的权重`
  }
  catch (error) {
    failure.value = error instanceof Error ? error.message : '应用结果未确认，请重新查询当前权重'
  }
  finally {
    preview.value = undefined
    selected.value = []
    pending.value = undefined
  }
}

async function settingsSaved() {
  clearPreview()
  await load()
  if (!failure.value) notice.value = '已保存设置，请重新查询'
}

onMounted(load)
</script>

<template>
  <section class="panel surface" aria-label="编排条件">
    <div class="toolbar weights">
      <template v-if="options">
        <ZSelect v-model="groupIds" multiple filterable clearable collapse-tags aria-label="账号分组"
          placeholder="选择账号分组" :options="groups" :disabled="!!pending" @change="clearPreview">
          <template #header>
            <ZButton text type="primary" @click="groupIds = groups.map(g => g.value); clearPreview()">选择全部分组</ZButton>
          </template>
        </ZSelect>
        <ZSelect v-model="planTypes" multiple clearable collapse-tags aria-label="选择套餐" placeholder="选择订阅套餐"
          :options="planOptions" :disabled="!!pending" @change="clearPreview" />
        <ZSegmented v-model="order" :options="ordering" :disabled="!!pending" aria-label="排序依据" @change="clearPreview" />
        <ZButton type="primary" :loading="pending === 'query'" :disabled="!canQuery" @click="query">查询预览</ZButton>
      </template>
      <ZButton v-if="!options && failure" @click="load">重新加载</ZButton>
      <ZButton :icon="Settings2" :disabled="!!pending" @click="settingsDialog?.open()">编排设置</ZButton>
    </div>
    <p v-if="options" class="muted">
      建议权重 {{ options.weightPolicy.minWeight }}–{{ options.weightPolicy.maxWeight }} · 到期时间优先取宽限截止时间，否则取本期结束时间 · 已到期使用最低权重
      <template v-if="options.weightPolicy.rankingAfterDays">
        · 订阅未满 {{ options.weightPolicy.rankingAfterDays }} 天时使用 {{ options.weightPolicy.initialWeight }}
      </template>
    </p>
    <p v-if="failure" role="alert" class="message">{{ failure }}</p>
    <p v-if="notice" role="status" class="success">{{ notice }}</p>
    <div v-if="preview?.rows.length" class="results">
      <div class="selection">
        <strong>预览 {{ preview.rows.length }} 个账号</strong>
        <span>已选 {{ selected.length }} 个 · 权重变更对所有分组生效</span>
        <ZButton type="primary" :loading="pending === 'apply'" :disabled="!canApply" @click="apply">应用权重（{{ selected.length }}）</ZButton>
      </div>
      <PreviewTable v-model="selected" :rows="preview.rows" :disabled="pending === 'apply'" />
    </div>
    <div v-else-if="!notice && !failure" class="empty" role="status">
      <CalendarClock :size="30" />
      <span v-if="pending">{{ pending === 'load' ? '正在加载分组…' : '正在查询订阅…' }}</span>
      <span v-else-if="!groups.length">暂无可用的启用分组</span>
      <span v-else>选择分组和套餐后查询预览，确认前不会修改权重</span>
    </div>
  </section>
  <SettingsDialog ref="settingsDialog" @saved="settingsSaved" />
</template>
