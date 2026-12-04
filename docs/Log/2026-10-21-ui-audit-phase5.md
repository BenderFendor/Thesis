# 2026-10-21: UI audit phase 5 Atlas directory

Phase 5 of `docs/plans/ui-audit-2026-10-21.md`.

The Atlas directory has four tabs: All, Outlets, Owners (companies and people)
and Reporters. Each tab has its own columns: outlets show country, funding and
bias; owners show type, ownership links and links; reporters show country,
articles and links. The Owners tab sorts by ownership links ("Most ownership
links", sort `most_owned`), so JPMorgan Chase, Amazon and BlackRock lead.

Rows show the entity's Commons photo and Wikidata description when its profile
has been read, and a type icon otherwise. The two-letter "OR"/"PE" marks are
gone, and the "Legal entity" line that repeated the Type column is no longer
shown. The index response carries a `profiles` map for the page's rows.

The kind facet mixed entity types (Person, Legal Entity) with outlet topics
(Politics, Technology). It is now a topic filter built from outlets only.

"Evidence ingestion: never" was wrong. The status read `evidence_ingest_runs`, the
retired Python adapters' table, which has no rows. It now reads `job_runs` for the
evidence jobs (Wikidata discovery and ownership, profiles, GLEIF, EDGAR,
nonprofit revenue, funding, LittleSis). Skipped runs, which only mean nothing was
due, are left out. The page now shows "partial" with the last success time,
because `funding_evidence` runs are failing on Wikidata rate limits.

The graph stays its own mode beside the directory. Person and organization
profiles link into it with "View in graph".
