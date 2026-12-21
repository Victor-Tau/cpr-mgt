import { request } from '../request'

export type Mode = 'inherit' | 'fast' | 'ultrafast' | 'disabled'
export interface Rule {
  mode: Exclude<Mode, 'inherit'>
  models: string[]
}
export interface Account {
  id: string
  name: string
  email: string | null
  enabled: boolean
  planTypeDisplay: string
  status: string
  groups: { id: string, name: string }[]
  weight: number
}
export interface Snapshot {
  version: number | null
  rules: Record<string, Rule>
}

export const loadAccounts = () => request<Snapshot & { accounts: Account[] }>('policies')
export const saveRules = (version: Snapshot['version'], changes: Record<string, Rule | null>) =>
  request<Snapshot>('policies', { version, changes })
