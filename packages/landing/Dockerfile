# syntax=docker/dockerfile:1

# Stage 1: Build the static Astro site on the builder host architecture.
# The output is platform-independent HTML/CSS/JS/images, avoiding QEMU overhead on arm64 builds.
FROM --platform=$BUILDPLATFORM oven/bun:1.5.0@sha256:01967713f1169462f5d7a800801b3371a1061262bb44b9425a9049cee5d8eed8 AS builder

WORKDIR /app

COPY package.json bun.lock ./
COPY packages/backend/package.json ./packages/backend/
COPY packages/shared/package.json ./packages/shared/
COPY packages/desktop/package.json ./packages/desktop/
COPY packages/landing/package.json ./packages/landing/

RUN bun install --frozen-lockfile --ignore-scripts --filter '@twirchat/landing'

COPY packages/shared ./packages/shared
COPY packages/desktop/src/gpuix/theme ./packages/desktop/src/gpuix/theme
COPY packages/desktop/src/gpuix/icons.ts ./packages/desktop/src/gpuix/icons.ts
COPY packages/desktop/src/gpuix/components/ui ./packages/desktop/src/gpuix/components/ui
COPY packages/desktop/src/gpuix/components/user-card/format.ts ./packages/desktop/src/gpuix/components/user-card/format.ts
COPY packages/desktop/src/shared ./packages/desktop/src/shared
COPY packages/desktop/src/views/shared ./packages/desktop/src/views/shared
COPY packages/landing ./packages/landing

WORKDIR /app/packages/landing
RUN NODE_ENV=production bun run build

# Stage 2: Minimal unprivileged static web server
FROM nginxinc/nginx-unprivileged:1.28-alpine-slim@sha256:47288214e27cc88b5b3c5277f4fcdb58bc29059f86121b59b9c1e1171938216e AS runner

COPY packages/landing/nginx.conf /etc/nginx/nginx.conf
COPY --from=builder --chown=101:101 /app/packages/landing/dist /usr/share/nginx/html

USER 101:101
EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8080/healthz"]

ENTRYPOINT ["nginx", "-g", "daemon off;"]
