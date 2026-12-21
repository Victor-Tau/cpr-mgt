<script setup lang="ts">
import type { Rule } from '../../api/modules/policies'
import type { Row } from './useAccounts'
import { ZButton } from '@codex-proxy/ui/button'
import { ZDialog } from '@codex-proxy/ui/dialog'
import { ZSegmented } from '@codex-proxy/ui/segmented'
import { ZTextarea } from '@codex-proxy/ui/textarea'
import { computed, ref, shallowRef } from 'vue'
import { modes } from './useAccounts'

const props = defineProps<{ save: (changes: Record<string, Rule | null>) => Promise<void> }>()
const open = ref(false)
const targets = shallowRef<Row[]>([])
const mode = ref('')
const scope = ref('keep')
const text = ref('')
const saving = ref(false)
const error = ref('')
const batch = computed(() => targets.value.length > 1)
const scopeOptions = computed(() => [
  ...(batch.value ? [{ value: 'keep', label: '保留各自范围' }] : []),
  { value: 'all', label: '全部模型' },
  { value: 'list', label: '指定模型' },
])
const models = computed(() => [...new Set(text.value.split(/[\s,，]+/u).filter(Boolean))].sort())
const changes = computed(() => {
  const result: Record<string, Rule | null> = Object.create(null)
  if (!mode.value) return result
  for (const row of targets.value) {
    if (mode.value === 'inherit') {
      if (row.mode !== 'inherit') result[row.id] = null
      continue
    }
    const ids = scope.value === 'keep' ? row.models : scope.value === 'list' ? models.value : []
    if (mode.value !== row.mode || ids.join('\n') !== row.models.join('\n'))
      result[row.id] = { mode: mode.value as Rule['mode'], models: ids }
  }
  return result
})
const count = computed(() => Object.keys(changes.value).length)
const invalid = computed(() => mode.value !== 'inherit' && scope.value === 'list'
  && (!models.value.length || models.value.some(id => id.includes('*'))))

function edit(accounts: Row[]) {
  targets.value = accounts
  const first = accounts[0]!
  mode.value = accounts.every(row => row.mode === first.mode) ? first.mode : ''
  scope.value = batch.value ? 'keep' : first.models.length ? 'list' : 'all'
  text.value = batch.value ? '' : first.models.join('\n')
  error.value = ''
  open.value = true
}

async function submit() {
  if (invalid.value || !count.value || saving.value) return
  saving.value = true
  error.value = ''
  try {
    await props.save(changes.value)
    open.value = false
  }
  catch (e) {
    error.value = e instanceof Error ? e.message : '保存失败'
  }
  finally {
    saving.value = false
  }
}
defineExpose({ edit })
</script>

<template>
  <ZDialog v-model="open" :draggable="false" :title="batch ? '批量编辑账号' : '编辑账号'" :before-close="() => !saving" width="34rem">
    <div class="form-stack">
      <div class="muted break-all">
        {{ batch ? '已选择 ' + targets.length + ' 个账号' : targets[0]?.name || targets[0]?.email }}
        <span v-if="!batch"> · {{ targets[0]?.id }}</span>
        <details v-else>
          <summary>核对所选账号</summary>
          <p v-for="row in targets" :key="row.id">{{ row.name || row.email }} · {{ row.id }}</p>
        </details>
      </div>
      <div class="field">
        <strong>服务档位</strong>
        <ZSegmented v-model="mode" :options="modes" :disabled="saving" aria-label="服务档位" />
        <small v-if="!mode">所选账号当前档位不同，请选择要应用的档位</small>
        <small v-else-if="mode === 'inherit'">移除账号规则，跟随宿主策略</small>
        <small v-else-if="mode === 'disabled'">仅将加速请求降至标准档，保留其他档位</small>
        <small v-else>覆盖分组策略，不自动降档。模型不支持时可能请求失败或产生额外费用</small>
      </div>
      <div v-if="mode && mode !== 'inherit'" class="field">
        <strong>模型范围</strong>
        <ZSegmented v-model="scope" :options="scopeOptions" :disabled="saving" aria-label="模型范围" />
        <small v-if="scope === 'keep'">已有规则保留各自的模型范围，原先继承的账号将应用到全部模型</small>
        <template v-if="scope === 'list'">
          <ZTextarea v-model="text" :rows="3" :disabled="saving" aria-label="上游模型 ID" placeholder="每行一个完整的上游模型 ID" />
          <small>按上游模型 ID 精确匹配，不支持通配符。未列出的模型跟随宿主</small>
        </template>
      </div>
      <p v-if="error" class="message" role="alert">{{ error }}</p>
    </div>
    <template #footer>
      <ZButton :disabled="saving" @click="open = false">取消</ZButton>
      <ZButton type="primary" :loading="saving" :disabled="invalid || !count || saving" @click="submit">
        {{ batch ? '保存更改（' + count + '）' : '保存更改' }}
      </ZButton>
    </template>
  </ZDialog>
</template>
