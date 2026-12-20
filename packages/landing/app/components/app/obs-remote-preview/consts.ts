import type { ObsScene, ObsSource } from './types'
import { SceneId } from './types'

export const DEFAULT_SCENE: ObsScene = {
  id: SceneId.Lighthouse,
  name: 'Lighthouse Build',
  eyebrow: 'PIXELHARBOR STUDIO',
  subtitle: 'Lighthouse Build',
  glowClass: 'from-[#0d2d35] via-[#0c1f27] to-[#0a131a]',
  borderClass: 'border-[#2dd4bf]/35',
  accentText: 'text-[#5eead4]',
}

export const SCENES: ObsScene[] = [
  {
    id: SceneId.Intermission,
    name: 'Intermission',
    eyebrow: 'PIXELHARBOR STUDIO',
    subtitle: 'Be right back · Chatting',
    glowClass: 'from-[#231938] via-[#171226] to-[#0f0e16]',
    borderClass: 'border-[#a78bfa]/35',
    accentText: 'text-[#c4b5fd]',
  },
  {
    id: SceneId.Starting,
    name: 'Starting Soon',
    eyebrow: 'LIVE IN 02:45',
    subtitle: 'Starting Soon',
    glowClass: 'from-[#16213e] via-[#11182c] to-[#0c101b]',
    borderClass: 'border-[#60a5fa]/35',
    accentText: 'text-[#93c5fd]',
  },
  DEFAULT_SCENE,
]

export const SCENE_ORDER: SceneId[] = [SceneId.Lighthouse, SceneId.Starting, SceneId.Intermission]

export const DEFAULT_SOURCES: ObsSource[] = [
  { id: 'chat-overlay', name: 'Chat Overlay', visible: true },
  { id: 'webcam', name: 'Camera', visible: true },
  { id: 'capture', name: 'Game Capture', visible: true },
]
