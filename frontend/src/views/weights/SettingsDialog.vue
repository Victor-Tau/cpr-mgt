<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { ZButton } from '@codex-proxy/ui/button'
import { ZDialog } from '@codex-proxy/ui/dialog'
import { ZSelect } from '@codex-proxy/ui/select'
import { getSettings, saveSettings } from '../../api/modules/weights'
import type { Settings } from '../../api/modules/weights'

type Draft = Omit<Settings, 'initialWeight'> & { initialWeight: number | '' }
type Option = { value: string, label: string }

const emit = defineEmits<{ saved: [] }>()
const opened = ref(false)
const draft = ref<Draft>()
const groups = shallowRef<Option[]>([])
const plans = shallowRef<Option[]>([])
const pending = shallowRef<'load' | 'save'>()
const failure = shallowRef('')
let version: number | null = null
let loadId = 0

// 保留暂时不可用的旧选择，避免保存其他字段时意外放开分组限制
function withSaved(options: Option[], selected: string[]) {
  const known = new Set(options.map(option => option.value))
  for (const value of selected) {
    if (!known.has(value)) options.push({ value, label: `${value}（当前不可用）` })
  }
  return options
}

async function load() {
  const id = ++loadId
  draft.value = undefined
  pending.value = 'load'
  failure.value = ''
  try {
    const result = await getSettings()
    if (id !== loadId) return
    const { settings } = result
    version = result.version
    groups.value = withSaved(result.groups.map(g => ({ value: g.id, label: g.name })), settings.groupIds)
    plans.value = withSaved(Object.entries(result.plans).map(([value, label]) => ({ value, label })), settings.planTypes)
    draft.value = { ...settings, initialWeight: settings.initialWeight ?? '' }
  }
  catch (error) {
    if (id === loadId) failure.value = error instanceof Error ? error.message : '加载设置失败'
  }
  finally {
    if (id === loadId) pending.value = undefined
  }
}

function open() {
  if (opened.value) return
  opened.value = true
  void load()
}

async function save() {
  if (!draft.value?.planTypes.length || pending.value) return
  const { initialWeight, ...settings } = draft.value
  pending.value = 'save'
  failure.value = ''
  try {
    const { changed } = await saveSettings(version, { ...settings, initialWeight: initialWeight === '' ? undefined : initialWeight })
    opened.value = false
    if (changed) emit('saved')
  }
  catch (error) {
    failure.value = error instanceof Error ? error.message : '保存设置失败'
  }
  finally {
    pending.value = undefined
  }
}

defineExpose({ open })
</script>

<template>
  <ZDialog v-model="opened" :draggable="false" title="编排设置" :before-close="() => pending !== 'save'">
    <form id="weight-settings" @submit.prevent="save">
      <div class="dialog-body">
        <p v-if="pending === 'load'" class="status" role="status">正在加载设置…</p>
        <fieldset v-if="draft" class="form-stack" :disabled="Boolean(pending)">
          <div class="field">
            <span id="group-label">可编排的分组</span>
            <ZSelect v-model="draft.groupIds" multiple filterable clearable collapse-tags :max-collapse-tags="2"
              :options="groups" :disabled="!!pending" :reserve-keyword="false" aria-labelledby="group-label"
              placeholder="全部启用分组" no-data-text="CPR 暂无启用分组" aria-describedby="group-help" />
            <small id="group-help">留空时可选择 CPR 中的所有启用分组</small>
          </div>
          <div class="field">
            <span id="plan-label">可编排的订阅套餐</span>
            <ZSelect v-model="draft.planTypes" multiple filterable clearable collapse-tags :max-collapse-tags="2"
              :options="plans" :disabled="!!pending" :reserve-keyword="false" aria-labelledby="plan-label"
              placeholder="选择订阅套餐" no-data-text="CPR 暂无可用的订阅套餐" aria-describedby="plan-help" />
            <small id="plan-help">从 CPR 的 OpenAI 账号中选择至少一个套餐</small>
          </div>
          <label>
            停用编排的账号 ID
            <textarea v-model.trim="draft.excludedAccountIds" rows="2" spellcheck="false" placeholder="acct_…" aria-describedby="exclude-help" />
            <small id="exclude-help">填写完整 ID，用逗号或换行分隔，删除 ID 即可恢复</small>
          </label>

          <div class="settings-pair">
            <label>
              最低权重
              <input v-model="draft.minWeight" type="number" min="1" :max="draft.maxWeight || 100" required>
            </label>
            <label>
              最高权重
              <input v-model="draft.maxWeight" type="number" :min="draft.minWeight || 1" max="100" required>
            </label>
          </div>
          <div class="settings-pair">
            <label>
              订阅满多少天后排序
              <input v-model="draft.rankingAfterDays" type="number" min="0" max="65535" required aria-describedby="days-help">
              <small id="days-help">每 24 小时算一天，0 表示立即排序</small>
            </label>
            <label>
              未满天数时的权重
              <input v-model="draft.initialWeight" type="number" :min="draft.rankingAfterDays > 0 ? draft.minWeight : 1" :max="draft.rankingAfterDays > 0 ? draft.maxWeight : 100" aria-describedby="initial-help">
              <small id="initial-help">留空使用最低权重</small>
            </label>
          </div>
        </fieldset>
        <p v-if="failure" class="message" role="alert">{{ failure }}</p>
        <ZButton v-if="!draft && failure" @click="load">重新加载</ZButton>
      </div>

    </form>
    <template #footer>
      <ZButton :disabled="pending === 'save'" @click="opened = false">取消</ZButton>
      <ZButton type="primary" native-type="submit" form="weight-settings" :disabled="!draft?.planTypes.length || !!pending" :loading="pending === 'save'">保存设置</ZButton>
    </template>
  </ZDialog>
</template>
