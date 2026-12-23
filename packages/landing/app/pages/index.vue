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
        <div class="relative overflow-hidden">
          <div
            class="pointer-events-none absolute top-24 right-0 h-28 w-28 translate-x-1/3 lg:top-28"
          >
            <span class="feature-wave feature-wave-7" />
            <span class="feature-wave feature-wave-6" />
            <span class="feature-wave feature-wave-5" />
            <span class="feature-wave feature-wave-4" />
            <span class="feature-wave feature-wave-3" />
            <span class="feature-wave feature-wave-2" />
            <span class="feature-wave feature-wave-1" />
          </div>
          <FeaturesSection />
          <WorkspacesSection />
        </div>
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

<style scoped>
.feature-wave {
  position: absolute;
  border-radius: 9999px;
  border: 3px solid rgb(132 75 255 / 0.45);
  pointer-events: none;
}

.feature-wave-1 {
  inset: 28%;
  opacity: 0.58;
}

.feature-wave-2 {
  inset: 0%;
  opacity: 0.42;
}

.feature-wave-3 {
  inset: -35%;
  opacity: 0.3;
}

.feature-wave-4 {
  inset: -75%;
  opacity: 0.22;
}

.feature-wave-5 {
  inset: -125%;
  opacity: 0.15;
}

.feature-wave-6 {
  inset: -185%;
  opacity: 0.1;
}

.feature-wave-7 {
  inset: -255%;
  opacity: 0.06;
}
</style>
