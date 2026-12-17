import { useActionToast } from '@gpuix/components/action-toast'
import { runUiTask } from '@gpuix/hooks/run-ui-task'
import { useT } from '@gpuix/hooks/use-translation'
import { useTheme } from '@gpuix/theme-context'
import { memo } from 'react'

import { GhostButton } from '../UserCardUI'
import { BadgeInventory } from './BadgeInventory'
import { PaintPreview } from './PaintPreview'
import type { ProfileCosmeticsBodyProps } from './types'

export const ProfileCosmeticsBody = memo(function ProfileCosmeticsBody({
  cosmetics,
  paintImage,
  badgesEnabled,
  paintsEnabled,
  openSevenTvProfile,
  compact = false,
}: ProfileCosmeticsBodyProps) {
  const theme = useTheme()
  const { t } = useT()
  const { showToast } = useActionToast()

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 10,
        width: '100%',
        marginTop: 16,
        paddingTop: 14,
        borderTopWidth: 1,
        borderColor: theme.hairline,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: compact ? 'column' : 'row',
          alignItems: 'center',
          justifyContent: compact ? 'center' : 'space-between',
          flexWrap: compact ? undefined : 'wrap',
          width: '100%',
          gap: 10,
        }}
      >
        <div
          testId="user-profile-cosmetics-row"
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: compact ? 'center' : 'flex-start',
            flexWrap: 'wrap',
            flexGrow: compact ? undefined : 1,
            flexShrink: compact ? undefined : 1,
            flexBasis: compact ? undefined : 240,
            width: compact ? '100%' : undefined,
            gap: 8,
            minWidth: 0,
          }}
        >
          {paintsEnabled ? <PaintPreview paintImage={paintImage} /> : null}
          {badgesEnabled ? (
            <BadgeInventory badges={cosmetics.badges} inventoryBadges={cosmetics.inventoryBadges} />
          ) : null}
        </div>
        <GhostButton
          icon="externalLink"
          justify="center"
          style={{
            alignSelf: compact ? 'stretch' : undefined,
          }}
          onClick={(event) =>
            runUiTask(
              openSevenTvProfile().then(() => showToast(t('userCard.feedback.opened'), event)),
            )
          }
        >
          {t('userCard.profile.openSevenTv')}
        </GhostButton>
      </div>
    </div>
  )
})
