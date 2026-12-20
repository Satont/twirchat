export enum SceneId {
  Lighthouse = 'lighthouse',
  Starting = 'starting',
  Intermission = 'intermission',
}

export interface ObsScene {
  id: SceneId
  name: string
  eyebrow: string
  subtitle: string
  glowClass: string
  borderClass: string
  accentText: string
}

export interface ObsSource {
  id: string
  name: string
  visible: boolean
}
