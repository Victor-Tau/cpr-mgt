import { request } from '../request'

export interface Options {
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
  groupIds: string
  planTypes: string
  excludedAccountIds: string
  minWeight: number
  maxWeight: number
  rankingAfterDays: number
  initialWeight?: number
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
  status: Status
}

export interface Preview {
  rows: Row[]
  previewId: string | null
}

export const getOptions = () => request<Options>('options')
export const getSettings = () => request<Settings>('settings')
export const saveSettings = (settings: Settings) => request<{ changed: boolean }>('settings', settings)

export const queryPreview = (groupIds: string[], planTypes: string[], order: Order) =>
  request<Preview>('preview', { groupIds, planTypes, order })

export const applyPreview = (previewId: string, accountIds: string[]) =>
  request<{ applied: number }>('apply', { previewId, accountIds })
