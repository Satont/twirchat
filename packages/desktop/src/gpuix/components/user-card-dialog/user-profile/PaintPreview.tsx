import { PaintedTextImage } from '@gpuix/components/CosmeticAuthor'
import { memo } from 'react'

import type { PaintPreviewProps } from './types'

export const PaintPreview = memo(function PaintPreview({ paintImage }: PaintPreviewProps) {
  if (!paintImage) return null
  return <PaintedTextImage image={paintImage} />
})
