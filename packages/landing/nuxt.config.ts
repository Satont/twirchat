import { fileURLToPath } from 'node:url'

import tailwindcss from '@tailwindcss/vite'

const baseURL = (process.env.NUXT_APP_BASE_URL ?? '/').replace(/\/?$/, '/')

export default defineNuxtConfig({
  compatibilityDate: '2025-05-15',
  devtools: { enabled: false },
  future: {
    compatibilityVersion: 4,
  },
  alias: {
    '@': fileURLToPath(new URL('./app', import.meta.url)),
    '@ui': fileURLToPath(new URL('./app/components/ui', import.meta.url)),
  },
  components: [
    {
      path: '@/components',
      pathPrefix: false,
      ignore: ['**/types.ts', '**/consts.ts', '**/utils.ts', '**/hooks.ts', '**/index.ts'],
    },
  ],
  css: ['@/assets/css/main.css'],
  vite: {
    plugins: [tailwindcss()],
  },
  app: {
    head: {
      title: 'TwirChat — Native Desktop Chat for Twitch, Kick, VK Video Live & YouTube',
      meta: [
        { charset: 'utf-8' },
        { name: 'viewport', content: 'width=device-width, initial-scale=1' },
        {
          name: 'description',
          content:
            'A desktop chat client for Twitch, YouTube, Kick, and VK Play Live. Lightweight chat app for Linux, macOS and Windows',
        },
      ],
      link: [
        {
          rel: 'icon',
          type: 'image/vnd.microsoft.icon',
          href: `${baseURL}favicon.ico`,
          sizes: '64x64',
        },
        { rel: 'icon', type: 'image/svg+xml', href: `${baseURL}twir.svg` },
        { rel: 'preconnect', href: 'https://fonts.googleapis.com' },
        { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' },
        {
          rel: 'stylesheet',
          href: 'https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700&family=JetBrains+Mono:wght@400;500;600;700&display=swap',
        },
      ],
    },
  },
})
