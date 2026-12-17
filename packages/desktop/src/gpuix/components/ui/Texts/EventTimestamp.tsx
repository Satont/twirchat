import { useTheme } from '../../../theme-context'
import { timestampSize } from '../../../timestamp-format'
import { ChatText } from './Text'

/** Leading time label for event rows. */
export function EventTimestamp({
  time,
  fontSize,
  testId,
}: {
  time: string
  fontSize: number
  testId?: string
}) {
  const theme = useTheme()
  return (
    <ChatText
      testId={testId}
      style={{
        color: theme.text2,
        fontSize: timestampSize(fontSize),
        whiteSpace: 'nowrap',
        flexShrink: 0,
        marginRight: 3,
      }}
    >
      {`${time} `}
    </ChatText>
  )
}
