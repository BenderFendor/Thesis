# 2026-10-21: UI audit phase 3 dead code and one source page

Phase 3 of `docs/plans/ui-audit-2026-10-21.md`.

Source pages are one page. `/wiki/source/[sourceName]` is the outlet profile and
now opens with "Latest Coverage": stored articles, newest first, twelve at a time,
with the article reader, a favorite toggle, a link to the outlet site, and a feed
debug link in debug mode. `/source/[sourceId]` resolves the catalog id and
replaces the URL with the profile; an unknown id shows a not-found message. Grid
cards, source groups, the source sidebar, and article headers link to the profile
directly.

The old `/source/[sourceId]` page never listed articles. It filtered the index by
the lowercase catalog id (`cnn`) while `/news/index` filters by name (`CNN`), so
every outlet showed "0 stories". It also rendered a `<main>` inside the app shell's
`<main>`. Cards without an image now show text only instead of an empty
placeholder block, and "Visit site" renders as one inline button.

knip reports no unused files, exports, types, or dependencies. Removed: five
unused files (old reporter wiki shell, panels and types, `confidence-badge`,
`theme-toggle`), the unused reporter list and dossier endpoints with their
schemas and types, four verification display helpers, the mobile view tabs, and
export entries that only their own module used. `@barney-media/crap-typescript`
stays: `scripts/check-crap.mjs` runs its binary, so it is listed in knip's
`ignoreDependencies`.

Frontend lint now reports 0 errors and 0 warnings. The remaining findings were in
files the phase 2 codemods touched: the funding-bias analysis, the reporter search,
the organization page frame (moved to `organization-wiki-shell.tsx`), the review
keyboard shortcuts, and the atlas evidence panels. Rendered output is unchanged.
