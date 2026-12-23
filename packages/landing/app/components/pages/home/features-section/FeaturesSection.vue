<template>
  <section id="features" class="relative overflow-hidden pt-6 pb-2 lg:pt-10 lg:pb-4">
    <div
      class="pointer-events-none absolute top-1/2 right-0 h-28 w-28 -translate-y-1/2 translate-x-1/3"
    >
      <span class="feature-wave feature-wave-7" />
      <span class="feature-wave feature-wave-6" />
      <span class="feature-wave feature-wave-5" />
      <span class="feature-wave feature-wave-4" />
      <span class="feature-wave feature-wave-3" />
      <span class="feature-wave feature-wave-2" />
      <span class="feature-wave feature-wave-1" />
    </div>
    <div class="mx-auto max-w-7xl">
      <h2
        data-circuit-anchor
        class="reveal-item reveal-d1 ml-6 text-4xl font-bold tracking-tight text-white sm:text-5xl lg:text-6xl"
      >
        Features
      </h2>
      <p class="reveal-item reveal-d2 mt-4 ml-6 max-w-2xl text-base leading-relaxed text-ink-muted">
        Everything you need to read chat, moderate channels, and run your stream from one native
        app.
      </p>
    </div>
  </section>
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
