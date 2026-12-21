import type { TableRowKey, TableSort } from '@codex-proxy/ui/table'
import type { Account, Mode, Rule, Snapshot } from '../../api/modules/policies'
import { computed, ref, shallowRef, watch } from 'vue'
import { loadAccounts, saveRules } from '../../api/modules/policies'

export interface Row extends Account {
  mode: Mode
  models: string[]
}

export const modes = [
  { value: 'inherit', label: '继承' },
  { value: 'disabled', label: '禁用加速' },
  { value: 'fast', label: 'Fast' },
  { value: 'ultrafast', label: 'Ultrafast' },
]
export const statuses: Record<string, string> = {
  normal: '正常', rate_limited: '限流', quota_paused: '额度暂停',
  quota_exhausted: '额度耗尽', disabled: '已停用', error: '异常',
}
export function category(status: string) {
  if (status === 'normal') return 'normal'
  if (['rate_limited', 'quota_paused', 'quota_exhausted'].includes(status)) return 'limited'
  return 'pending'
}

export function useAccounts() {
  const data = shallowRef<Snapshot & { accounts: Account[] }>({ accounts: [], version: null, rules: {} })
  const rows = computed<Row[]>(() => data.value.accounts.map((account) => {
    const rule = data.value.rules[account.id]
    return { ...account, mode: rule?.mode ?? 'inherit', models: rule?.models ?? [] }
  }))
  const loading = ref(false)
  const error = ref('')
  const notice = ref('')
  const selected = ref<TableRowKey[]>([])
  const query = ref('')
  const status = ref<string>()
  const group = ref<string>()
  const tier = ref<string>()
  const plan = ref<string>()
  const page = ref(1)
  const size = ref(10)
  const sort = ref<TableSort>()
  const counts = computed(() => {
    const result = { all: rows.value.length, normal: 0, limited: 0, pending: 0 }
    for (const row of rows.value)
      result[category(row.status)]++
    return result
  })
  const groups = computed(() => {
    const names = new Map(rows.value.flatMap(row => row.groups.map(g => [g.id, g.name] as const)))
    return [{ value: 'ungrouped', label: '未分组' }, ...Array.from(names, ([value, label]) => ({ value, label }))]
  })
  const plans = computed(() => Array.from(new Set(rows.value.map(r => r.planTypeDisplay)), value => ({ value, label: value })))
  const results = computed(() => {
    const term = query.value.trim().toLowerCase()
    const filtered = rows.value.filter(row =>
      (!status.value || row.status === status.value || category(row.status) === status.value)
      && (!plan.value || row.planTypeDisplay === plan.value)
      && (!tier.value || row.mode === tier.value)
      && (!group.value || (group.value === 'ungrouped' ? !row.groups.length : row.groups.some(g => g.id === group.value)))
      && [row.name, row.id, row.email].some(value => value?.toLowerCase().includes(term)))
    const order = sort.value
    if (order) {
      const by = (r: Row) => String(r[order.key as keyof Row] ?? '')
      const sign = order.direction === 'asc' ? 1 : -1
      filtered.sort((a, b) => sign * by(a).localeCompare(by(b), 'zh-CN', { numeric: true }))
    }
    return filtered
  })
  const visible = computed(() => results.value.slice((page.value - 1) * size.value, page.value * size.value))
  const targets = computed(() => {
    const ids = new Set(selected.value)
    return rows.value.filter(r => ids.has(r.id))
  })
  watch([query, status, group, plan, tier], () => {
    page.value = 1
    selected.value = []
  })
  watch([size, sort], () => { page.value = 1 })
  watch(results, rows => { page.value = Math.min(page.value, Math.max(1, Math.ceil(rows.length / size.value))) })

  async function load() {
    loading.value = true
    error.value = notice.value = ''
    try {
      data.value = await loadAccounts()
      selected.value = []
    }
    catch (e) {
      error.value = e instanceof Error ? e.message : '无法加载账号'
    }
    finally {
      loading.value = false
    }
  }

  async function save(changes: Record<string, Rule | null>) {
    const saved = await saveRules(data.value.version, changes)
    data.value = { ...data.value, ...saved }
    selected.value = []
    notice.value = '已更新 ' + Object.keys(changes).length + ' 个账号'
  }

  return { rows, counts, groups, plans, loading, error, notice, selected, query, status, group, plan, tier, page, size, sort, results, visible, targets, load, save }
}
