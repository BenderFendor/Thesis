# Mobile-first UI for the phone app

Follows `00-plan.md`. The app runs on a Galaxy S22 Ultra (viewport 411 x 882 CSS px,
device pixel ratio 2.625). Below the `md` breakpoint (768 px) the app gets its own
mobile layout; desktop layouts stay as they are.

## Owner brief (2026-12-04)

- Mobile first on the phone: the desktop rail, sidebars and toolbars look tacky and
  are hard to read there.
- Keep the design language (black, sand/gold accent, Instrument Serif headlines,
  uppercase Geist Mono labels, Outfit text) but make it sleek, minimal and feel like
  a native app; follow mobile best practices.
- Navigation: a bottom tab bar. The app opens on the Feed.
- Feed: full-screen vertical stories, swiped one at a time.
- Browse (grid) and the article reader: cleaner layout, readable type and spacing.
- Globe: a 3D globe that works on the phone. Build both a dark stylised globe and
  the current photo Earth, with a switch, and pick after trying both on the phone.

## Findings on the phone (release APK, 2026-12-04)

- The 72 px icon rail takes a fifth of the width; content draws under the status
  bar; the desktop header (category, sort, filter sources) overflows.
- Grid: three 120 px columns of cards under a lead story and trending blocks.
- Scroll: a good base (full-bleed image, serif headline) crowded by chrome; the
  actions sit in a boxed pill.
- Globe: photo Earth off-centre; the focus panel covers the lower third.
- Reader: a desktop modal with Prev/Next pills; the action row is cut off.

## Principles

- Safe areas: `viewport-fit=cover`, `env(safe-area-inset-*)` for the status bar and
  the gesture bar.
- Touch targets at least 44 x 44 px; text at least 16 px for reading, 12 px for
  labels; body line length about 60 to 70 characters.
- One primary action per screen; filters live in a bottom sheet.
- Gestures where a native app has them: vertical swipe in the Feed, swipe down to
  close the reader, Android back closes sheets and the reader.
- Respect reduced motion and the appearance settings (text scale, weights).

## Phases

1. Shell: bottom tab bar (Feed, Browse, World, Saved, More), safe areas, no rail or
   desktop header below `md`, Feed as the default view on phones, filters in a sheet.
2. Feed: one story per screen with scroll snap, image, source, lean, headline,
   summary, and actions on the image.
3. Reader: full-screen article view with reading typography, a compact header that
   hides on scroll, and actions in a bottom bar. Done so far: full-screen reader and
   story viewer, Back closes overlays, floating round controls over a full-bleed image,
   17.5 px body at a 1.6 line height, no repeated feed summary, reading-progress line. The
   Feed keeps its place and refreshes only by a held pull; favourite sources live in
   the database. Open: actions in a bottom bar.
4. Browse: source shelves on phones (owner choice 2026-12-05): one sideways row of
   cards per source, favourites first, "See all" opens two columns. Done for By source;
   By topic keeps its layout.
5. World: both globes behind a switch, a centred globe and a pull-up stories sheet. Done:
   the switch offers Earth (photo), Dark (near-black sea, land as a 2-degree dot grid in
   sand, sand coastline, gold city lights; one `uStyle` uniform in the same shaders, no
   clouds) and Map, kept per device. Below `lg` the globe is centred between the switch
   and the stories sheet (28vh) with the camera moved closer to match. Owner to pick a
   globe on the phone.

Each phase is checked in Chrome at 411 x 882 and on the phone, and committed.
