# Landing guide

This package contains the TwirChat landing page (Nuxt). Follow the [root AGENTS](../../AGENTS.md) rules that apply to TypeScript/Vue work.

## Code style

- Keep functions short (max 4 lines). Extract logic into small, focused helpers when a function grows.
- Use clear, explicit names that make the function's purpose obvious at the call site.
- Prefer simple, predictable control flow over clever or compact code.

## Composables

- Place hooks/composables in `packages/landing/app/composables/`.
- Group composables by logical domain directory (for example `composables/app/`, `composables/pages/home/`), not as flat unrelated files.

## Structure

- Split large/logical UI blocks into dedicated directories instead of keeping them as single monolithic files.
- Inside a logical directory, separate concerns into focused files when needed: `types.ts`, `consts.ts`, `utils.ts`, composables, and child components.
- Group components by meaning (`ui/`, `app/`, `pages/`, `layouts/`, `features/`, `brand/`, etc.) and keep related files close to their domain.
