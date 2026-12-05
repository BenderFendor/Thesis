-- Plain-HTTP images: browsers upgrade them on secure pages and the release Android app blocks
-- them, so store them as HTTPS (the RSS refresh and page metadata job now do the same).
UPDATE "articles"
SET "image_url" = 'https://' || substr("image_url", 8)
WHERE "image_url" LIKE 'http://%';

-- Feeds that dated an item ahead of when it was first stored: date it when it was stored, as
-- the RSS refresh now does, so it no longer stays above every newer story.
UPDATE "articles"
SET "published_at" = "created_at"
WHERE "created_at" IS NOT NULL AND "published_at" > "created_at";
