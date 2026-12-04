# 2026-10-21: UI audit phase 4 entity profiles and readable evidence

Phase 4 of `docs/plans/ui-audit-2026-10-21.md`.

Person, organization and source pages open with a profile: the Wikidata
description, a Wikimedia Commons photo with its credit line linked to the file
page, key facts (born, citizenship, founded, headquarters, industry and similar),
the English Wikipedia intro, and links to Wikipedia, Wikidata, the official site
and, for people and organizations, the Atlas graph. Photos are hotlinked from
Commons and never copied. Profiles are reader context, not evidence; ownership
still comes only from the evidence spine.

The new `wikidata_entity_profiles` job (`thesis-server/src/profile_job.rs`) reads
50 entities with a Wikidata item per run, every 15 minutes, missing profiles
first, and rereads a profile after 30 days. It batches `wbgetentities`, Commons
`imageinfo` and Wikipedia `extracts` requests through the shared Wikimedia rate
gate. A rate limit stores nothing and leaves the batch for the next run. The
first live run stored 50 profiles in 7 seconds: 23 with a photo, 48 with an intro.
Profiles live in `entity_profiles` (migration `202610210003`) and are served by
`GET /api/wiki/profiles/entities/{entity_id}` (bare or Atlas id) and
`GET /api/wiki/profiles/sources/{source_name}`; 404 means not read yet.

Entities created with a bare QID as their name (7, including ARD and Y Combinator,
whose items have no English label) are renamed from the label or the English
Wikipedia title when their profile is read. A name that is not the QID is never
replaced.

Empty sections collapse. When a person or organization has no ownership,
control, relationship, funding or evidence records, one "Not yet researched" line
replaces the stack of empty panels; otherwise empty panels are left out.

Wikidata evidence reads as a sentence. The Atlas shows "Wikidata: Fox News is
owned by Fox Corporation" instead of "Wikidata item Q…, property P127, statement
Q…$…". The sentence is composed when the evidence is read, so the 363 stored
Wikidata documents are covered without a migration.

The ownership walk also reads "owner of" (P1830) from every owner it visits, so a
person's or company's other holdings appear without starting from each outlet.
The owned item is recorded as the subject that is owned, and the walk does not
continue below an owner. Items are reread every 7 days, so the new statements
arrive as each item comes due.

Same-name people from different sources (a Wikidata item and a LittleSis id, with
no identifier scheme in common) are proposed as merges in the review queue. The
two Rupert Murdoch records are one such proposal; nothing merges until a reviewer
accepts it.
