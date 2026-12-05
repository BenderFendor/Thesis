-- Rows the PostgreSQL migrations inserted. The baseline is schema only.
INSERT INTO source_credibility (domain, credibility_score, source_type, notes) VALUES
  ('reuters.com', 0.95, 'wire', 'Major wire service'),
  ('apnews.com', 0.95, 'wire', 'Associated Press'),
  ('bbc.com', 0.90, 'broadcast', 'British Broadcasting Corporation'),
  ('bbc.co.uk', 0.90, 'broadcast', 'British Broadcasting Corporation'),
  ('npr.org', 0.88, 'broadcast', 'National Public Radio'),
  ('pbs.org', 0.88, 'broadcast', 'Public Broadcasting Service'),
  ('factcheck.org', 0.92, 'fact_checker', 'Annenberg Public Policy Center'),
  ('snopes.com', 0.88, 'fact_checker', 'Fact-checking since 1994'),
  ('politifact.com', 0.88, 'fact_checker', 'Pulitzer Prize-winning fact-checker'),
  ('mediabiasfactcheck.com', 0.85, 'fact_checker', 'Media bias ratings'),
  ('nytimes.com', 0.85, 'newspaper', 'New York Times'),
  ('washingtonpost.com', 0.85, 'newspaper', 'Washington Post'),
  ('theguardian.com', 0.83, 'newspaper', 'The Guardian'),
  ('wsj.com', 0.85, 'newspaper', 'Wall Street Journal'),
  ('economist.com', 0.87, 'magazine', 'The Economist'),
  ('nature.com', 0.92, 'academic', 'Nature journal'),
  ('science.org', 0.92, 'academic', 'Science journal'),
  ('gov.uk', 0.85, 'government', 'UK Government'),
  ('usa.gov', 0.85, 'government', 'US Government'),
  ('who.int', 0.88, 'government', 'World Health Organization'),
  ('un.org', 0.85, 'government', 'United Nations')
ON CONFLICT (domain) DO NOTHING;

-- SQLx migration history is the schema authority. The Alembic handoff marker,
-- which only PostgreSQL databases migrated from Python carried, is retired.
DROP TABLE thesis_schema_authority;
