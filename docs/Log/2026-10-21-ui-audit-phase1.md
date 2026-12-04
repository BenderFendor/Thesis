# 2026-10-21: UI audit phase 1 correctness fixes

Phase 1 of `docs/plans/ui-audit-2026-10-21.md`.

Google News article links decode again. Google now redirects a wrapper page
without an edition to the same page with `hl`, `gl` and `ceid`, and the decoder
does not follow redirects, so it read an empty body. The decoder now requests the
edition directly and treats any non-success status as a miss. About 550 articles
a week (Reuters, CNN, NBC10) were affected. Reuters still blocks automated
readers after decoding.

The cluster article view says why text is missing: the publisher blocks
automated readers, the article needs a subscription or sign-in, or no article
text was found. It reads the backend `error` from the cached extraction result.

The reading queue novelty badge sends `article_id` as a query parameter and the
history as a JSON array, as the OpenAPI contract specifies. It previously got
422 on every request. The queue card no longer shows a permanent "Loading..."
badge for articles whose text was never fetched.

Blindspot lanes were displayed crossed: stories with little left coverage
appeared under "Missed by the right" and the reverse. Lanes now map one to one.
The lens response adds `pole_a_label` and `pole_b_label`, and lane labels are
complete headings ("Missed by the left") instead of fragments.

The ownership walk types an owner by its Wikidata classes: a human (`P31 = Q5`)
is a person, not a legal entity. Labels fall back to the language-neutral `mul`
label, and an entity named by a bare QID is renamed once a label is known.
Migration `202610210002_reclassify_human_owners.sql` corrects existing owners
that Wikidata classes as human (17 in the local database, including Rupert
Murdoch).

The organization page requests funders with the evidence-spine id instead of
the prefixed atlas id, which returned 404.

`./runlocal.sh` stops processes recorded by an earlier run before starting and
deletes a run's record when it exits. If a port is still held by another
program it exits with the port's owner instead of starting half the app.
