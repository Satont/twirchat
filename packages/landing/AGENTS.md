# Landing guide

This package contains the TwirChat landing page (Astro + React TSX islands). Follow the [root AGENTS](../../AGENTS.md) rules that apply to TypeScript/React work.

## Desktop TSX reuse

- Interactive previews live in `packages/landing/src/components/app/` as React `.tsx` islands.
- Import desktop theme tokens, icons, and GPUIX TSX components directly from `@twirchat/desktop/preview` (re-exported with `DesktopThemeProvider` through `@/lib/gpuix-web`).

## Code style

- Keep functions short and focused. Extract logic into small helpers when a function grows.
- Use clear, explicit names that make the function's purpose obvious at the call site.
- Prefer simple, predictable control flow over clever or compact code.

## Hooks

- Place React hooks in `packages/landing/src/hooks/`.
- Group hooks by logical domain directory (for example `hooks/app/`, `hooks/pages/home/`), not as flat unrelated files.

## Structure

- Keep static sections and layouts as `.astro` components and hydrate interactive sections/previews via Astro islands (`client:load`, `client:visible`).
- Inside a logical directory, separate concerns into focused files when needed: `types.ts`, `consts.ts`, `utils.ts`, and child components.
- Group components by meaning (`ui/`, `app/`, `pages/`, `layouts/`, `features/`, `brand/`) and keep related files close to their domain.
