import type { BunPlugin } from 'bun'

// `@grpc/grpc-js` lazily `require('@grpc/proto-loader')` inside its server-side
// `channelz` and `orca` helpers. This backend only opens YouTube gRPC clients using
// pre-generated `ts-proto` stubs, so stubbing `@grpc/proto-loader` keeps `protobufjs`,
// `lodash.camelcase`, `long`, and `@protobufjs/codegen` out of the bundle and lets
// Bun's AOT `--trim` pass strip unused runtime subsystems.
const stubGrpcProtoLoader: BunPlugin = {
  name: 'stub-grpc-proto-loader',
  setup(build) {
    build.onResolve({ filter: /^@grpc\/proto-loader$/ }, () => ({
      namespace: 'stub',
      path: '@grpc/proto-loader',
    }))
    build.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({
      contents:
        'export function loadSync() { throw new Error("@grpc/proto-loader is not bundled in the backend binary"); }',
      loader: 'js',
    }))
  },
}

const result = await Bun.build({
  compile: {
    aot: true,
    // Disabling runtime `new Function()` removes the JS parser/interpreter from the
    // binary and makes Zod v4 use its plain validator loop, which AOT compiles to
    // native code instead of interpreting generated functions.
    disallowCodeGenerationFromStrings: 'strict',
    execArgv: ['--smol'],
    functionSource: false,
    outfile: '.out/backend',
    trim: {
      locales: ['en'],
      remove: [
        'sqlite',
        'bundler',
        'http3',
        'bun-info',
        'temporal',
        'profiler',
        'redis',
        's3',
        'image',
      ],
    },
  },
  entrypoints: ['./src/index.ts'],
  plugins: [stubGrpcProtoLoader],
})

if (!result.success) {
  for (const log of result.logs) {
    process.stderr.write(`${String(log)}\n`)
  }
  process.exit(1)
}
