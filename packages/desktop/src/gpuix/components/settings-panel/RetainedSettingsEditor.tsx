import { memo, type ComponentType } from 'react'

export const RetainedSettingsEditor = memo(function RetainedSettingsEditor({
  component: Editor,
}: {
  component: ComponentType
}) {
  return <Editor />
})
