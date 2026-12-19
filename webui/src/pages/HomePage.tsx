import { useEffect, useState } from 'react'
import {
  Block,
  ChevronRight,
  Description,
  History,
  Rule,
  Translate,
  Tune,
} from '../components/Icon'
import Layout from '../components/Layout'
import SegmentedListItem from '../components/SegmentedListItem'
import StatusCard from '../components/StatusCard'
import SwitchItem from '../components/SwitchItem'
import TopAppBar from '../components/TopAppBar'
import HelpDialog from '../components/dialog/HelpDialog'
import LanguageDialog from '../components/dialog/LanguageDialog'
import { useI18n } from '../hooks/useI18n'
import { useNavigation } from '../hooks/useNavigation'
import type { ModuleInfo } from '../types'

interface HomePageProps {
  moduleInfo: ModuleInfo | null
  onRefreshModuleInfo: () => Promise<void>
  scriptOnly: boolean
  onToggleScriptOnly: (enabled: boolean) => void | Promise<void>
}

function ChevronEnd() {
  return <ChevronRight className="w-5 h-5 fill-on-surface-variant rtl:rotate-180" />
}

export default function HomePage({
  moduleInfo,
  onRefreshModuleInfo,
  scriptOnly,
  onToggleScriptOnly,
}: HomePageProps) {
  const { navigate } = useNavigation()
  const [helpOpen, setHelpOpen] = useState(false)
  const [langOpen, setLangOpen] = useState(false)

  useEffect(() => {
    let cancelled = false
    let timer: ReturnType<typeof setTimeout> | null = null

    const poll = async () => {
      if (cancelled) return
      if (document.visibilityState === 'visible') {
        await onRefreshModuleInfo().catch(() => {})
      }
      if (!cancelled) {
        timer = setTimeout(poll, 2000)
      }
    }

    const handleVisibilityChange = () => {
      if (cancelled || document.visibilityState !== 'visible') return
      if (timer !== null) {
        clearTimeout(timer)
        timer = null
      }
      poll()
    }

    poll()
    document.addEventListener('visibilitychange', handleVisibilityChange)

    return () => {
      cancelled = true
      if (timer !== null) clearTimeout(timer)
      document.removeEventListener('visibilitychange', handleVisibilityChange)
    }
  }, [onRefreshModuleInfo])

  const { t, savedLang, availableLangs } = useI18n()
  const currentLangLabel =
    savedLang === 'system'
      ? t('language_system', 'Follow system')
      : availableLangs[savedLang] ?? savedLang

  return (
    <Layout header={<TopAppBar title="Play Integrity Fix" />}>
      <StatusCard moduleInfo={moduleInfo} />

      {/* Group 1: Configuration pages */}
      <div className="segmented-list-item-group">
        <SegmentedListItem
          onClick={() => navigate({ name: 'global' })}
          className="py-4"
          leading={<Rule className="w-6 h-6 fill-on-surface-variant" />}
          trailing={<ChevronEnd />}
        >
          <span className="truncate">{t('home_global_config', 'Global configuration')}</span>
        </SegmentedListItem>

        <SegmentedListItem
          onClick={() => navigate({ name: 'custom' })}
          className="py-4"
          leading={<Tune className="w-6 h-6 fill-on-surface-variant" />}
          trailing={<ChevronEnd />}
        >
          <span className="truncate">{t('home_custom_config', 'Custom configuration')}</span>
        </SegmentedListItem>
      </div>

      {/* Standalone: Script only mode */}
      <SwitchItem
        label={t('action_script_only_mode', 'Script only mode')}
        selected={scriptOnly}
        onChange={onToggleScriptOnly}
        className="py-4"
        leading={<Block className="w-6 h-6 fill-on-surface-variant" />}
      />

      {/* Group 2: Documentation, Logs, Language */}
      <div className="segmented-list-item-group">
        <SegmentedListItem
          onClick={() => setHelpOpen(true)}
          className="py-4"
          leading={<Description className="w-6 h-6 fill-on-surface-variant" />}
          trailing={<ChevronEnd />}
        >
          <span className="truncate">{t('home_documentation', 'Documentation')}</span>
        </SegmentedListItem>

        <SegmentedListItem
          onClick={() =>
            navigate({
              name: 'terminal',
              title: t('home_logs', 'Logs'),
              task: { kind: 'logs' },
            })
          }
          className="py-4"
          leading={<History className="w-6 h-6 fill-on-surface-variant" />}
          trailing={<ChevronEnd />}
        >
          <span className="truncate">{t('home_logs', 'Logs')}</span>
        </SegmentedListItem>

        <SegmentedListItem
          onClick={() => setLangOpen(true)}
          className="py-4"
          leading={<Translate className="w-6 h-6 fill-on-surface-variant" />}
          supportingText={currentLangLabel}
          trailing={<ChevronEnd />}
        >
          <span className="truncate">{t('home_language', 'Language')}</span>
        </SegmentedListItem>
      </div>

      <HelpDialog open={helpOpen} onClose={() => setHelpOpen(false)} />
      <LanguageDialog open={langOpen} onClose={() => setLangOpen(false)} />
    </Layout>
  )
}
