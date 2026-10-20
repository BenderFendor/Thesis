-- Which byline parser version last produced an article's observations. NULL means never parsed;
-- a lower number than the current parser version means the rules improved since.
ALTER TABLE articles ADD COLUMN bylines_parsed_version INTEGER;
CREATE INDEX ix_articles_bylines_parsed_version ON articles (bylines_parsed_version, id);
