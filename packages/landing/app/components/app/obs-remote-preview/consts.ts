import type { ObsScene, ObsSource } from './types'
import { SceneId } from './types'

export const DEFAULT_SCENE: ObsScene = {
  id: SceneId.Lighthouse,
  name: 'Main Desktop',
  image: 'scene-main.png',
}

export const SCENES: ObsScene[] = [
  {
    id: SceneId.Intermission,
    name: 'AFK / Intermission',
    image: 'scene-intermission.png',
  },
  {
    id: SceneId.Starting,
    name: 'Starting Soon',
    image: 'scene-starting.png',
  },
  DEFAULT_SCENE,
]

export const SCENE_ORDER: SceneId[] = [SceneId.Lighthouse, SceneId.Starting, SceneId.Intermission]

export const DEFAULT_SOURCES: ObsSource[] = [
  { id: 'chat-overlay', name: 'Chat Overlay', visible: true },
  { id: 'webcam', name: 'Camera', visible: true },
  { id: 'capture', name: 'Game Capture', visible: true },
]
