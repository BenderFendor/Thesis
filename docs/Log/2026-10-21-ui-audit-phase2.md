# 2026-10-21: UI audit phase 2 app shell, type floor and status tokens

Phase 2 of `docs/plans/ui-audit-2026-10-21.md`.

The navigation rail is fixed to the viewport at every width, with an in-flow
spacer that holds its width. A page wrapper with `overflow-hidden` can no longer
carry it away while the page scrolls (it did on `/settings`).
`components/app-shell.tsx` frames pages that had no navigation: `/saved`,
`/source/[sourceId]` and `/sources/[source]/debug`. `/sources` and
`/sources/debug` redirect to the debug console and need no frame.

Text below 12 px is gone. 443 uses of 7 to 11 px sizes became `text-xs`, and
tracking of 0.15em or more became `tracking-widest` (0.1em) so uppercase labels
keep their character at the larger size. CSS module sizes below 12 px moved to
12 px.

`globals.css` defines status roles (`status-ok`, `status-warn`, `status-error`,
`status-info`) and perspective roles (`bias-left`, `bias-center`, `bias-right`)
for light and dark themes. Every value reaches at least 4.5:1 against its theme
background. Green, amber, yellow, red and rose text, borders and tints now use
the status roles; gray, zinc and slate use the neutral theme roles. Solid status
fills and highlight colours are unchanged. Blindspot lanes and coverage bars use
the perspective roles. Blue, sky, cyan, purple and orange stay for the page
redesigns, where their meaning differs by context.

The reading queue "Read" button exposes its state with `aria-pressed` instead of
green text on the gold fill.
