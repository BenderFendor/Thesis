# 2026-12-05: Saved page redesign and release signing

Saved (`frontend/app/saved/`), one layout for phone and desktop:

- Title, a line with what the library holds ("10 articles · 0 queued · 2 highlights") and
  a round refresh button whose icon spins only while loading.
- Three sections under a bar that stays pinned while the page scrolls: Articles, Queue,
  Highlights. They replace five tabs (All, Bookmarks, Liked, Reading Queue, Highlights).
- Articles: a filter (All, Bookmarks, Liked; an article saved both ways appears under
  each) and a search over title, source and summary. Each row shows source and date,
  the title, the summary on wider screens and a thumbnail; tapping it opens the reader.
  Bookmark, like, queue and source actions sit under the text (44 px targets on phones).
- Wide screens keep a rail with the first five queued articles, the digest button and
  the research shelves; phones show the shelves after the list.
- Queue: numbered rows with remove and source actions, and the reading digest.
- Highlights: quotes in the serif face with a bar in the highlight's colour, the note,
  the source site and a delete button; two columns on wide screens.
- Removed: cards that stepped further right one after another, the expand-in-place
  accordion, the per-card bookmark disc, the "Your Library" stats card (it repeated the
  tab counts), the "Back to News" link and the pastel highlight cards.
- Video player URLs (YouTube and Vimeo embeds) given as a story's image are no longer
  used as images (`lib/article-image.ts`); they showed as white boxes.

Tests: `__tests__/saved-articles-filter.test.ts` (filter and search),
`__tests__/article-image.test.ts` (video player URLs). Checked in headless Chrome at
411 x 882 and 1440 x 900 against a copy of the dev database with 10 saved articles,
3 queued and 2 highlights.

Release signing: the release key was made with `app/scripts/android-release-key`
(`~/.config/scoop/android/`, outside the repository). Release APKs built with
`SCOOP_ANDROID_SIGNING` pointing at its properties file are signed with it.
