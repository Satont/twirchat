export enum SceneId {
  Lighthouse = 'lighthouse',
  Starting = 'starting',
  Intermission = 'intermission',
}

export interface ObsScene {
  id: SceneId
  name: string
  image: string
}

export interface ObsSource {
  id: string
  name: string
  visible: boolean
}
