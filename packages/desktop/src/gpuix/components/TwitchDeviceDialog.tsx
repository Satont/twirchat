import { useState } from 'react'

import { useBackend, useBackendEvent } from '../backend-context'
import type { DesktopEventMap } from '../backend/events'
import { runUiTask } from '../hooks/run-ui-task'
import { useT } from '../hooks/use-translation'
import { useWindowScope } from '../state/window-scope'
import { useTheme } from '../theme/context'
import { ActionButton } from './ui/Forms/Form'
import { Modal } from './ui/Modals/Modal'
import { Text } from './ui/Texts/Text'

export function TwitchDeviceDialog() {
  const { api } = useBackend()
  const theme = useTheme()
  const { t } = useT()
  const windowScope = useWindowScope()
  const [prompt, setPrompt] = useState<DesktopEventMap['twitch_device_code']>(null)
  const [copiedCode, setCopiedCode] = useState<string | null>(null)
  useBackendEvent('twitch_device_code', (next) => {
    setPrompt(next?.windowScope === windowScope ? next : null)
  })

  if (!prompt) return null
  const { url, userCode, purpose } = prompt
  const channelPoints = purpose === 'channel-points'
  const cancel = () => runUiTask(api.cancelTwitchAuth({ userCode, windowScope }))
  const copy = () => runUiTask(api.copyText({ text: userCode }).then(() => setCopiedCode(userCode)))

  return (
    <Modal width={460} onClose={cancel} closeOnOutsideClick={false}>
      <div
        testId="twitch-device-sign-in"
        style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 20 }}
      >
        <Text style={{ color: theme.text, fontSize: 18, fontWeight: 700 }}>
          {t(
            channelPoints
              ? 'twitchSessionSettings.connectPoints'
              : 'app.platforms.twitchDevice.title',
          )}
        </Text>
        <Text style={{ color: theme.text2, fontSize: 13 }}>
          {t(
            channelPoints
              ? 'app.platforms.twitchDevice.pointsDescription'
              : 'app.platforms.twitchDevice.description',
          )}
        </Text>
        <Text
          testId="twitch-device-code"
          style={{ color: theme.text, fontSize: 24, fontWeight: 700 }}
        >
          {userCode}
        </Text>
        <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
          <ActionButton
            testId="twitch-device-open"
            primary
            onClick={() => runUiTask(api.openExternalUrl({ url }))}
          >
            {t('app.platforms.twitchDevice.open')}
          </ActionButton>
          <ActionButton testId="twitch-device-copy" onClick={copy}>
            {copiedCode === userCode
              ? t('common.copied')
              : t('app.platforms.twitchDevice.copyCode')}
          </ActionButton>
          <ActionButton testId="twitch-device-cancel" onClick={cancel}>
            {t('common.cancel')}
          </ActionButton>
        </div>
      </div>
    </Modal>
  )
}
