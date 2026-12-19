import type { ComponentType } from 'react'
import { useI18n } from '../hooks/useI18n'
import type { ModuleInfo } from '../types'
import {
  ArrowCircleUp,
  CheckCircle,
  Error,
  Info,
  PauseCircle,
  Warning,
  type IconProps,
} from './Icon'

interface StatusCardProps {
  moduleInfo: ModuleInfo | null
}

export default function StatusCard({ moduleInfo }: StatusCardProps) {
  const { t } = useI18n()
  const status = moduleInfo?.status ?? { kind: 'inactive' as const }

  let containerClass: string
  let inverseContainerClass: string
  let title: string
  let detail: string
  let StatusIcon: ComponentType<IconProps>

  switch (status.kind) {
    case 'working':
      containerClass = 'bg-primary-container text-on-primary-container'
      inverseContainerClass = 'bg-on-primary-container text-primary-container'
      title = t('status_working', 'Working')
      detail =
        status.injectedCount === 0
          ? t('status_working_none', 'No target app is running')
          : status.injectedCount === 1
            ? t('status_injected_one', 'Injected into 1 app')
            : t('status_injected_many', 'Injected into {} apps', status.injectedCount)
      StatusIcon = CheckCircle
      break

    case 'script_only':
      containerClass = 'bg-secondary-container text-on-secondary-container'
      inverseContainerClass = 'bg-on-secondary-container text-secondary-container'
      title = t('status_script_only', 'Script-only mode')
      detail = t('status_script_only_detail', 'Not injecting')
      StatusIcon = PauseCircle
      break

    case 'updated':
      containerClass = 'bg-tertiary-container text-on-tertiary-container'
      inverseContainerClass = 'bg-on-tertiary-container text-tertiary-container'
      title = t('status_updated', 'Module updated')
      detail = t('status_updated_detail', 'Reboot to take effect')
      StatusIcon = ArrowCircleUp
      break

    case 'no_config':
      containerClass = 'bg-error-container text-on-error-container'
      inverseContainerClass = 'bg-on-error-container text-error-container'
      title = t('status_no_config', 'Config not found')
      detail = t('status_no_config_detail', 'Ensure pif.prop and pif.config.prop exist')
      StatusIcon = Warning
      break

    case 'inject_failure':
      containerClass = 'bg-error-container text-on-error-container'
      inverseContainerClass = 'bg-on-error-container text-error-container'
      title = t('status_inject_failed', 'Injection failed')
      detail = t('status_inject_failed_detail', 'Check logs for details')
      StatusIcon = Error
      break

    default:
      containerClass = 'bg-surface-container-highest text-on-surface-variant'
      inverseContainerClass = 'bg-on-surface-variant text-surface-container-highest'
      title = t('status_inactive', 'Not active')
      detail = t('status_inactive_detail', 'Zygisk module is not running')
      StatusIcon = Info
      break
  }

  const versionLine =
    moduleInfo?.version && moduleInfo?.versionCode
      ? `${moduleInfo.version} (${moduleInfo.versionCode})`
      : moduleInfo?.version || moduleInfo?.versionCode || ''

  return (
    <div className={`rounded-full px-4 py-4 flex items-center gap-4 select-none ${containerClass}`}>
      <StatusIcon className="w-7 h-7 shrink-0" />
      <div className="flex-1 min-w-0 flex flex-col gap-0.5">
        <div className="text-base font-bold leading-snug truncate">{title}</div>
        <div className="text-xs leading-normal opacity-90 truncate">{detail}</div>
      </div>
      {versionLine && (
        <div className={`text-xs leading-normal opacity-75 truncate px-1.5 py-0.5 rounded-full ${inverseContainerClass}`}>{versionLine}</div>
      )}
    </div>
  )
}
