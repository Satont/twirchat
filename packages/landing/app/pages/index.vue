<script setup lang="ts">
import { useSectionReveal } from '@/composables/app/useSectionReveal'
import { useHomePage } from '@/composables/pages/home/useHomePage'

useSectionReveal()

useHead({
  title: 'TwirChat — Native Desktop Chat for Twitch, Kick, VK Video Live & YouTube',
})

const {
  activeThemePreset,
  heroDownloadHref,
  heroDownloadLabel,
  selectDensityMode,
  selectOs,
  selectTheme,
  selectedDensityMode,
  selectedOs,
  selectedThemeId,
} = useHomePage()
</script>

<template>
  <div class="min-h-screen bg-canvas text-white">
    <SiteHeader />
    <main>
      <HeroSection
        :download-href="heroDownloadHref"
        :download-label="heroDownloadLabel"
        :selected-os="selectedOs"
        @select-os="selectOs"
      />
      <MetricsSection />
      <PeripheralCircuitNav>
        <FeaturesSection />
        <WorkspacesSection />
        <UserCardsSection />
        <ObsSection />
        <BotsSection />
        <ChatDensitySection :selected-mode="selectedDensityMode" @select="selectDensityMode" />
        <ChatAppearanceSection />
        <ThemesSection
          :active-theme-preset="activeThemePreset"
          :selected-theme-id="selectedThemeId"
          @select="selectTheme"
        />
        <ComparisonSection />
        <DownloadSection />
      </PeripheralCircuitNav>
    </main>
  </div>
</template>
