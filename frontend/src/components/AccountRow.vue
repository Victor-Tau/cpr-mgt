<script setup lang="ts">
import type { Mode } from '../api/modules/policies'
import type { Row } from '../usePolicies'
import { ZSegmented } from '@codex-proxy/ui/segmented'
import { ZTextarea } from '@codex-proxy/ui/textarea'
import { ChevronDown, Layers, UserRound } from '@lucide/vue'
import { computed, ref } from 'vue'
import { models } from '../usePolicies'

const props = defineProps<{ row: Row, dirty: boolean, disabled: boolean }>()
const emit = defineEmits<{ mode: [mode: Mode], models: [text: string] }>()
const open = ref(false)
const options = [
  { value: 'inherit', label: '继承' },
  { value: 'disabled', label: '禁用加速' },
  { value: 'fast', label: 'Fast' },
  { value: 'ultrafast', label: 'Ultrafast' },
]
const name = computed(() => props.row.name || props.row.email || props.row.id)
const count = computed(() => models(props.row.modelText).length)
</script>

<template>
  <li class="account" :class="row.mode">
    <div class="line">
      <div class="identity">
        <span class="avatar" aria-hidden="true">
          <UserRound :size="19" />
        </span>
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <strong class="truncate">{{ name }}</strong>
            <span v-if="!row.enabled" class="shrink-0 text-z-xs text-z-text-secondary">已停用</span>
            <span v-if="dirty" class="shrink-0 text-z-xs text-z-primary-text">待保存</span>
          </div>
          <div class="truncate text-z-xs text-z-text-secondary">
            {{ row.email && row.email !== name ? row.email : row.id }}
          </div>
        </div>
      </div>
      <ZSegmented
        :model-value="row.mode" :options="options" :aria-label="name + ' 的快速模式'"
        :disabled="disabled" @update:model-value="emit('mode', $event as Mode)"
      />
      <button
        class="scope" type="button" :aria-expanded="open"
        :aria-label="name + ' 的模型范围'" @click="open = !open"
      >
        <Layers :size="14" />
        {{ row.mode === 'inherit' ? '跟随宿主' : count ? count + ' 个模型' : '全部模型' }}
        <ChevronDown class="chevron" :size="14" />
      </button>
    </div>
    <Transition name="expand">
      <div v-if="open" class="details">
        <div>
          <div class="editor">
            <div class="explanation">
              <strong>模型范围</strong>
              <p>{{ row.mode === 'inherit' ? '继承宿主处理后的请求档位，选择其他模式可设置模型范围' : '填写上游模型 ID，每行一个，留空表示全部模型。范围外保持宿主档位' }}</p>
              <p class="break-all">账号 ID · {{ row.id }}</p>
            </div>
            <ZTextarea
              v-if="row.mode !== 'inherit'" :model-value="row.modelText" :rows="3"
              :aria-label="name + ' 的上游模型 ID'" :disabled="disabled"
              placeholder="输入完整模型 ID" @update:model-value="emit('models', $event)"
            />
          </div>
        </div>
      </div>
    </Transition>
  </li>
</template>
