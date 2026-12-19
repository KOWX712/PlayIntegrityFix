import type { GLOBAL_CONFIG_TYPES, MASTER_CONFIG_TYPES } from './constant'

export type GlobalConfigType = (typeof GLOBAL_CONFIG_TYPES)[number]
export type MasterConfigType = (typeof MASTER_CONFIG_TYPES)[number]

export interface DeviceInfo {
  model: string
  product: string
}

export interface PifPropMap {
  [key: string]: string | number | boolean
}

export interface OutputLine {
  content: string
  error: boolean
}

export interface AppMasterEntry {
  enabled: boolean
  subEntries: Record<string, string>
}

export interface AppConfig {
  packageName: string
  masters: Partial<Record<MasterConfigType, AppMasterEntry>>
}

export interface GlobalOverrides {
  BUILD: Record<string, string>
  PROP: Record<string, string>
}

export interface UserConfigData {
  globals: GlobalOverrides
  apps: AppConfig[]
}

export interface InstalledApp {
  packageName: string
  appName: string
  isSystem: boolean
}

export type ParsedModuleStatus =
  | { kind: 'working'; injectedCount: number }
  | { kind: 'script_only' }
  | { kind: 'updated' }
  | { kind: 'no_config' }
  | { kind: 'inject_failure' }
  | { kind: 'inactive' }

export interface ModuleInfo {
  version: string
  versionCode: string
  description: string
  status: ParsedModuleStatus
}
