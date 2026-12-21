<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ plan?: string | null, label: string }>()
const colors = new Map([
  ['api', 'cyan'], ['free', 'cyan'], ['go', 'cyan'],
  ['plus', 'blue'], ['enterprise', 'blue'], ['enterprise (automation)', 'blue'],
  ['prolite', 'purple-soft'], ['pro', 'purple'], ['promax', 'purple-strong'],
  ['team', 'orange'], ['business', 'orange'], ['business premium', 'orange'],
  ['edu', 'green'], ['edu plus', 'green'], ['edu pro', 'green'],
  ['academic researchers', 'cyan'], ['academic researchers plus', 'cyan'],
])
const color = computed(() => colors.get(props.label.trim().toLowerCase()) ?? colors.get(props.plan?.trim().toLowerCase() ?? ''))
</script>

<template>
  <span class="badge plan-badge" :data-color="color" :title="label">{{ label }}</span>
</template>
