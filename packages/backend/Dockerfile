# syntax=docker/dockerfile:1

# Stage 1: Build the ahead-of-time compiled binary
FROM oven/bun:1.5.0@sha256:01967713f1169462f5d7a800801b3371a1061262bb44b9425a9049cee5d8eed8 AS builder

WORKDIR /app

# Copy package files
COPY package.json bun.lock ./
COPY packages/backend/package.json ./packages/backend/
COPY packages/shared/package.json ./packages/shared/
COPY packages/desktop/package.json ./packages/desktop/
COPY packages/landing/package.json ./packages/landing/

# Install dependencies
RUN bun install --frozen-lockfile --filter '!@twirchat/desktop' --filter '!@twirchat/landing'

# Copy source code
COPY packages/backend ./packages/backend
COPY packages/shared ./packages/shared

# Build the AOT-compiled, trimmed binary
WORKDIR /app/packages/backend
RUN NODE_ENV=production bun run build:prod

# Stage 2: Minimal distroless runtime image (glibc + ca-certificates + tzdata, no shell)
FROM gcr.io/distroless/base-debian12:nonroot@sha256:7f0c72cd138b442ae0deeb69c08b1acf5525439ba251a49ad93c320a061567e5 AS runner

WORKDIR /app

# Copy the compiled binary from builder
COPY --from=builder --chown=10001:10001 /app/packages/backend/.out/backend /app/backend

ENV NODE_ENV=production PORT=3000
USER 10001:10001

# Expose the port your backend listens on
EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD ["/app/backend", "--healthcheck"]

# Run the binary
ENTRYPOINT ["/app/backend"]
