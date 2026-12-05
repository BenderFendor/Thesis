use super::Database;

impl Database {
    /// The stored JSON text of a reader preference, or `None` when it was never saved.
    pub async fn get_preference(&self, key: &str) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar::<_, String>("SELECT value FROM preferences WHERE key = $1")
            .bind(key)
            .fetch_optional(&self.reader)
            .await
    }

    /// Save a reader preference's JSON text, replacing any earlier value.
    pub async fn set_preference(&self, key: &str, value: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO preferences (key, value, updated_at) \
             VALUES ($1, $2, strftime('%Y-%m-%d %H:%M:%f000', 'now')) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
