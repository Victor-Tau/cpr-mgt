import { request } from '../request'

export interface BucketSettings {
  limitPercent: number | null
  warmup: { model: string } | null
}

interface QuotaWindow {
  key: string
  accountWide: boolean
  limitName: string | null
  windowLabelDisplay: string
}

export interface AccountQuota {
  capabilities: {
    quotaSettingsSupported: boolean
    resetCredits: boolean
    consumeResetCredit: boolean
  }
  quota: { windows: QuotaWindow[] }
  quotaSettings: Record<string, BucketSettings>
}

export interface ResetCredits {
  availableCount: number
  credits: { title: string | null, expiresAtDisplay: string | null }[]
}

export interface ResetCreditAutomation {
  enabled: boolean
  alsoOnExpiry: boolean
  weeklyTriggerRemainingPercent: number | null
}

export type BatchResult<T> = { accountId: string } & ({ data: T } | { error: string })

async function batch<T>(
  path: string,
  ids: string[],
  action: unknown,
  receive: (results: BatchResult<T>[]) => void,
) {
  const batchSize = 16
  for (let offset = 0; offset < ids.length; offset += batchSize) {
    const accountIds = ids.slice(offset, offset + batchSize)
    let results: BatchResult<T>[]
    try {
      results = await request<BatchResult<T>[]>(path, { accountIds, action })
    }
    catch (e) {
      const error = e instanceof Error ? e.message : '宿主操作失败'
      results = accountIds.map(accountId => ({ accountId, error }))
    }
    receive(results)
  }
}

export const queryResetCredits = (ids: string[], receive: (results: BatchResult<ResetCredits>[]) => void) =>
  batch('reset-credits', ids, { type: 'credits' }, receive)

export const resetCreditAutomation = (
  ids: string[],
  enabled: boolean | undefined,
  receive: (results: BatchResult<ResetCreditAutomation>[]) => void,
) => batch('reset-credit-automation', ids, { type: 'automation', enabled }, receive)

export const saveQuotaSettings = (
  ids: string[],
  changes: Record<string, Partial<BucketSettings>>,
  receive: (results: BatchResult<AccountQuota['quotaSettings']>[]) => void,
) => batch('quota-settings', ids, { type: 'quota', changes }, receive)
