# Filter inline chat image previews

Inline chat image previews previously parsed Open Graph and Twitter metadata (`og:image` /
`twitter:image`) from any HTML page, causing non-image websites such as DonatePay and plain
Telegram channel/profile links (`t.me/<channel>`) to render inline preview cards in chat.

Direct image responses (`Content-Type: image/png`, `image/jpeg`, `image/gif`, `image/webp`) still
preview from any public host, while HTML metadata scraping is now restricted to dedicated
image/GIF hosting wrapper pages and public Telegram posts (`t.me/<channel>/<postId>`).

## Before

DonatePay (`og:image`) and plain Telegram channel links (`https://t.me/durov`) render inline
previews alongside Telegram posts and direct images.

![Inline previews before filtering](before.png)

## After

DonatePay and plain Telegram channel links stay plain links, while Telegram posts
(`https://t.me/durov/568`) and direct images (`https://i.imgur.com/cat.png`) keep their previews.

![Inline previews after filtering](after.png)

## Checks

- `bun run fix`, `bun run check`, `bun run test`: passed.
- `bun run --cwd packages/desktop qa:gui --timeout 60 -- bun scripts/qa-chat-image-preview.tsx`:
  passed.
- Before/after screenshots captured through the isolated GUI QA launcher at 1280×900.
