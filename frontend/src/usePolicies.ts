import type { Account, Mode, Rule, Snapshot } from './api/modules/policies'
import { computed, ref, shallowRef } from 'vue'
import { loadAccounts, saveRules } from './api/modules/policies'

export interface Row extends Account {
  mode: Mode
  modelText: string
}

export function models(text: string) {
  return [...new Set(text.split(/[\s,，]+/u).filter(Boolean))].sort()
}

function serialize(row: Row): Rule | null {
  return row.mode === 'inherit' ? null : { mode: row.mode, models: models(row.modelText) }
}

export function usePolicies() {
  const accounts = shallowRef<Account[]>([])
  const snapshot = shallowRef<Snapshot>({ version: null, rules: {} })
  const rows = ref<Row[]>([])
  const loading = ref(false)
  const saving = ref(false)
  const error = ref('')
  const saved = ref(false)
  const changes = computed(() => {
    const result = new Map<string, Rule | null>()
    for (const row of rows.value) {
      const rule = serialize(row)
      const previous = snapshot.value.rules[row.id] ?? null
      if (rule?.mode !== previous?.mode || rule?.models.join('\n') !== previous?.models.join('\n'))
        result.set(row.id, rule)
    }
    return result
  })

  function reset() {
    error.value = ''
    saved.value = false
    rows.value = accounts.value.map((account) => {
      const rule = snapshot.value.rules[account.id]
      return { ...account, mode: rule?.mode ?? 'inherit', modelText: rule?.models.join('\n') ?? '' }
    })
  }

  async function load() {
    loading.value = true
    error.value = ''
    try {
      const data = await loadAccounts()
      accounts.value = data.accounts
      snapshot.value = data
      reset()
    }
    catch (e) {
      error.value = e instanceof Error ? e.message : '无法加载账号'
    }
    finally {
      loading.value = false
    }
  }

  async function save() {
    saving.value = true
    error.value = ''
    try {
      snapshot.value = await saveRules(snapshot.value.version, Object.fromEntries(changes.value))
      reset()
      saved.value = true
    }
    catch (e) {
      error.value = e instanceof Error ? e.message : '保存失败'
    }
    finally {
      saving.value = false
    }
  }

  return { rows, snapshot, changes, loading, saving, saved, error, reset, load, save }
}
