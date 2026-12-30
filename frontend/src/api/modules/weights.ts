import { request } from '../request'

export interface Options {
  version: number | null
  groups: { id: string, name: string }[]
  planTypes: string[]
  weightPolicy: {
    minWeight: number
    maxWeight: number
    rankingAfterDays: number
    initialWeight: number
  }
}

export interface Settings {
  groupIds: string[]
  planTypes: string[]
  excludedAccountIds: string
  minWeight: number
  maxWeight: number
  rankingAfterDays: number
  initialWeight?: number
}

interface SettingsForm {
  version: number | null
  settings: Settings
  groups: Options['groups']
  plans: Record<string, string>
}

export type Order = 'startsAt' | 'expiresAt'
export type Status = 'active' | 'initial' | 'expired' | 'unknown' | 'excluded' | 'disabled' | 'unsupported'

export interface Row {
  id: string
  label: string
  planType: string | null
  currentWeight: number
  suggestedWeight: number | null
  startsAt: string | null
  expiresAt: string | null
  isActive: boolean | null
  isDelinquent: boolean | null
  delinquentSince: string | null
  graceEndsAt: string | null
  status: Status
}

export interface Preview {
  rows: Row[]
  previewId: string | null
}

export const getOptions = () => request<Options>('options')
export const getSettings = () => request<SettingsForm>('settings')
export const saveSettings = (version: number | null, settings: Settings) =>
  request<{ changed: boolean }>('settings', { version, settings })

export const queryPreview = (version: number | null, groupIds: string[], planTypes: string[], order: Order) =>
  request<Preview>('preview', { version, groupIds, planTypes, order })

export const applyPreview = (previewId: string, accountIds: string[]) =>
  request<{ applied: number }>('apply', { previewId, accountIds })
