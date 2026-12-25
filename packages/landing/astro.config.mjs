import { fileURLToPath } from 'node:url'

import react from '@astrojs/react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'astro/config'

const rawBase = process.env.ASTRO_BASE_URL ?? process.env.NUXT_APP_BASE_URL ?? '/'
const base = rawBase.replace(/\/?$/, '/')

const gpuixJsxRuntimePath = fileURLToPath(
  new URL('./src/lib/gpuix-web/gpuix-jsx-runtime.ts', import.meta.url),
)

/** @type {import('vite').Plugin} */
const gpuixDesktopJsxPlugin = {
  name: 'gpuix-desktop-jsx-runtime',
  enforce: 'pre',
  resolveId(source, importer) {
    if (
      importer &&
      importer !== gpuixJsxRuntimePath &&
      (source === 'react/jsx-runtime' || source === 'react/jsx-dev-runtime')
    ) {
      return gpuixJsxRuntimePath
    }
    return null
  },
}

export default defineConfig({
  base,
  output: 'static',
  integrations: [react()],
  vite: {
    define: {
      'process.env': {},
    },
    plugins: [tailwindcss(), gpuixDesktopJsxPlugin],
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
          find: /^@gpuix\/react\/jsx-(?:dev-)?runtime$/,
          replacement: gpuixJsxRuntimePath,
        },
        {
          find: /^@gpuix\/react$/,
          replacement: fileURLToPath(
            new URL('./src/lib/gpuix-web/gpuix-react-shim.tsx', import.meta.url),
          ),
        },
        {
          find: /^@gpuix\/(.+)$/,
          replacement: `${fileURLToPath(new URL('../desktop/src/gpuix', import.meta.url))}/$1`,
        },
        {
          find: /^@views\/(.+)$/,
          replacement: `${fileURLToPath(new URL('../desktop/src/views', import.meta.url))}/$1`,
        },
        {
          find: /^@desktop\/(.+)$/,
          replacement: `${fileURLToPath(new URL('../desktop/src', import.meta.url))}/$1`,
        },
      ],
    },
  },
})
