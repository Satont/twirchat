import { fileURLToPath } from 'node:url'

import react from '@astrojs/react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'astro/config'

const rawBase = process.env.ASTRO_BASE_URL ?? process.env.NUXT_APP_BASE_URL ?? '/'
const base = rawBase.replace(/\/?$/, '/')

export default defineConfig({
  base,
  output: 'static',
  integrations: [react()],
  vite: {
    plugins: [tailwindcss()],
    resolve: {
      alias: [
        {
          find: '@',
          replacement: fileURLToPath(new URL('./src', import.meta.url)),
        },
        {
          find: '@ui',
          replacement: fileURLToPath(new URL('./src/components/ui', import.meta.url)),
        },
        {
          find: '@desktop-gpuix',
          replacement: fileURLToPath(new URL('../desktop/src/gpuix', import.meta.url)),
        },
        {
          find: '@desktop-shared',
          replacement: fileURLToPath(new URL('../desktop/src/shared', import.meta.url)),
        },
        {
          find: '@desktop-views-shared',
          replacement: fileURLToPath(new URL('../desktop/src/views/shared', import.meta.url)),
        },
        {
          find: /^@gpuix\/react\/jsx-(?:dev-)?runtime$/,
          replacement: fileURLToPath(
            new URL('./src/lib/gpuix-web/gpuix-jsx-runtime.ts', import.meta.url),
          ),
        },
        {
          find: /^@gpuix\/react$/,
          replacement: fileURLToPath(
            new URL('./src/lib/gpuix-web/gpuix-react-shim.tsx', import.meta.url),
          ),
        },
      ],
    },
  },
})
