use crate::error::{KanalCastError, Result};
use crate::models::{
    ContentTemplate, JobAttemptRecord, JobStatus, Platform, ProjectImport, PublishErrorCategory,
    ScheduledJob, VideoMetricSnapshot,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

pub const CURRENT_SCHEMA_VERSION: i32 = 4;
const WAL_JOURNAL_SIZE_LIMIT_BYTES: i64 = 16 * 1024 * 1024;

fn normalize_path_key(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let collapsed = trimmed.trim_end_matches('/');
    if cfg!(windows) {
        collapsed.to_ascii_lowercase()
    } else {
        collapsed.to_string()
    }
}

pub fn canonical_project_key(project: &ProjectImport) -> String {
    if let Some(ref mp) = project.master_video_path {
        let k = normalize_path_key(mp);
        if !k.is_empty() {
            return format!("file:{k}");
        }
    }
    if let Some(ref sp) = project.share_video_path {
        let k = normalize_path_key(sp);
        if !k.is_empty() {
            return format!("file:{k}");
        }
    }
    format!("dir:{}", normalize_path_key(&project.root_dir))
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        Self::apply_connection_pragmas(&conn)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate(Some(path))?;
        Ok(db)
    }

    fn apply_connection_pragmas(conn: &Connection) -> Result<()> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_size_limit", WAL_JOURNAL_SIZE_LIMIT_BYTES)?;
        Ok(())
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate(None)?;
        Ok(db)
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| KanalCastError::Config("Database mutex was poisoned.".into()))
    }

    pub fn schema_version(&self) -> Result<i32> {
        let conn = self.lock_conn()?;
        let ver: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        Ok(ver)
    }

    /// Flushes WAL frames into the primary SQLite file before exporting a backup archive.
    pub fn checkpoint_for_backup(&self) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// Creates a consistent, point-in-time SQLite snapshot at `dest` using the SQLite Online Backup API
    /// while holding the database mutex so concurrent WAL writers never corrupt the exported file.
    pub fn export_snapshot_to_file(&self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if dest.exists() {
            let _ = std::fs::remove_file(dest);
        }
        let conn = self.lock_conn()?;
        let mut dst = Connection::open(dest)?;
        let backup = rusqlite::backup::Backup::new(&conn, &mut dst)?;
        backup.run_to_completion(128, Duration::from_millis(5), None)?;
        drop(backup);
        dst.pragma_update(None, "journal_mode", "DELETE")?;
        Ok(())
    }

    /// Safely restores a validated SQLite backup file into this live open WAL connection via the
    /// SQLite Online Backup API (preventing Windows file-lock sharing violations and Unix unlinked-inode
    /// split-brain), then re-runs schema migrations so older backups upgrade cleanly.
    pub fn restore_from_file(&self, src: &Path) -> Result<()> {
        let src_conn = Connection::open_with_flags(
            src,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let src_ver: i32 = src_conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if src_ver > CURRENT_SCHEMA_VERSION {
            return Err(KanalCastError::Validation(format!(
                "Backup database schema v{src_ver} is newer than this version of KanalCast (v{CURRENT_SCHEMA_VERSION}). Update KanalCast first."
            )));
        }
        let quick_check: String =
            src_conn.pragma_query_value(None, "quick_check", |row| row.get(0))?;
        if !quick_check.eq_ignore_ascii_case("ok") {
            return Err(KanalCastError::Validation(format!(
                "Backup database failed SQLite integrity check: {quick_check}"
            )));
        }

        {
            let mut dst_conn = self.lock_conn()?;
            let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)?;
            backup.run_to_completion(128, Duration::from_millis(5), None)?;
            drop(backup);
            // Re-enable WAL, NORMAL sync, foreign keys, and WAL size cap because restoring a
            // DELETE-mode snapshot resets page 1's journal mode; keep mutex held through migration.
            Self::apply_connection_pragmas(&dst_conn)?;
            let _ = dst_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            Self::migrate_locked(&dst_conn, None)?;
        }
        drop(src_conn);
        // Any job that was mid-publish when the backup was taken must require review rather than
        // remaining permanently locked in `Publishing`.
        let _ = crate::scheduler::recover_stuck_publishing_jobs(self);
        Ok(())
    }

    fn backup_before_migration(conn: &Connection, db_path: &Path, from_version: i32) -> Result<()> {
        let Ok(meta) = std::fs::metadata(db_path) else {
            return Ok(());
        };
        if meta.len() == 0 {
            return Ok(());
        }
        let stem = db_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("kanalcast.db");
        let bak_path = db_path.with_file_name(format!("{stem}.v{from_version}.bak"));
        if bak_path.exists() {
            return Ok(());
        }
        let tmp_path = db_path.with_file_name(format!(
            "{stem}.v{from_version}.{}.bak.tmp",
            uuid::Uuid::new_v4()
        ));
        let mut tmp_guard = crate::path_safety::TempFileGuard::new(tmp_path.clone());
        {
            let mut dst = Connection::open(&tmp_path)?;
            let backup = rusqlite::backup::Backup::new(conn, &mut dst)?;
            backup.run_to_completion(128, Duration::from_millis(5), None)?;
            drop(backup);
            dst.pragma_update(None, "journal_mode", "DELETE")?;
        }
        crate::config::atomic_rename_with_retry(&tmp_path, &bak_path)?;
        tmp_guard.disarm();
        Ok(())
    }

    fn ensure_column_exists(
        conn: &Connection,
        table: &str,
        column: &str,
        alter_sql: &str,
    ) -> Result<()> {
        let mut found = false;
        {
            let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for col in rows {
                if col? == column {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            conn.execute(alter_sql, [])?;
        }
        Ok(())
    }

    fn migrate(&self, db_path: Option<&Path>) -> Result<()> {
        let conn = self.lock_conn()?;
        Self::migrate_locked(&conn, db_path)
    }

    fn migrate_locked(conn: &Connection, db_path: Option<&Path>) -> Result<()> {
        let current_ver: i32 =
            conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if current_ver >= CURRENT_SCHEMA_VERSION {
            return Ok(());
        }
        let has_existing_tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if current_ver > 0 || has_existing_tables > 0 {
            if let Some(p) = db_path {
                conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
                Self::backup_before_migration(conn, p, current_ver)?;
            }
        }

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                root_dir TEXT NOT NULL,
                source_key TEXT,
                profile_id TEXT NOT NULL DEFAULT 'default',
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS scheduled_jobs (
                id TEXT PRIMARY KEY,
                project_id TEXT,
                profile_id TEXT NOT NULL DEFAULT 'default',
                platform TEXT NOT NULL,
                status TEXT NOT NULL,
                scheduled_for TEXT NOT NULL,
                idempotency_key TEXT,
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_jobs_status_time
                ON scheduled_jobs (status, scheduled_for);

            CREATE INDEX IF NOT EXISTS idx_jobs_platform_status_time
                ON scheduled_jobs (platform, status, updated_at DESC);

            CREATE TABLE IF NOT EXISTS job_attempts (
                id TEXT PRIMARY KEY,
                job_id TEXT NOT NULL,
                profile_id TEXT NOT NULL DEFAULT 'default',
                attempt_no INTEGER NOT NULL,
                attempted_at TEXT NOT NULL,
                http_status INTEGER,
                error_category TEXT,
                message TEXT NOT NULL,
                outcome TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_job_attempts_job
                ON job_attempts (job_id, attempted_at DESC);

            CREATE TABLE IF NOT EXISTS video_metrics (
                id TEXT PRIMARY KEY,
                platform TEXT NOT NULL,
                remote_post_id TEXT NOT NULL,
                published_at TEXT NOT NULL,
                captured_at TEXT NOT NULL,
                data_json TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_metrics_platform_post
                ON video_metrics (platform, remote_post_id, captured_at);

            CREATE TABLE IF NOT EXISTS platform_insights_cache (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS content_templates (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL DEFAULT 'default',
                name TEXT NOT NULL,
                category TEXT NOT NULL,
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS studio_workspaces (
                project_id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL DEFAULT 'default',
                state_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_workspaces_updated
                ON studio_workspaces (updated_at DESC);
            "#,
        )?;
        Self::ensure_projects_source_key(conn)?;
        if current_ver < 2 {
            Self::ensure_column_exists(
                conn,
                "projects",
                "profile_id",
                "ALTER TABLE projects ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'default'",
            )?;
            Self::ensure_column_exists(
                conn,
                "scheduled_jobs",
                "profile_id",
                "ALTER TABLE scheduled_jobs ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'default'",
            )?;
            Self::ensure_column_exists(
                conn,
                "content_templates",
                "profile_id",
                "ALTER TABLE content_templates ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'default'",
            )?;
            Self::ensure_column_exists(
                conn,
                "studio_workspaces",
                "profile_id",
                "ALTER TABLE studio_workspaces ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'default'",
            )?;
            Self::ensure_column_exists(
                conn,
                "job_attempts",
                "profile_id",
                "ALTER TABLE job_attempts ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'default'",
            )?;
        }
        if current_ver < 3 {
            Self::ensure_column_exists(
                conn,
                "scheduled_jobs",
                "idempotency_key",
                "ALTER TABLE scheduled_jobs ADD COLUMN idempotency_key TEXT",
            )?;
            let mut backfill_rows: Vec<(String, String)> = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT id, data_json FROM scheduled_jobs WHERE idempotency_key IS NULL",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (id, raw_json) = row?;
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw_json) {
                        if let Some(key) = val
                            .get("idempotency_key")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            backfill_rows.push((id, key.to_string()));
                        }
                    }
                }
            }
            if !backfill_rows.is_empty() {
                let tx = conn.unchecked_transaction()?;
                {
                    let mut upd = tx.prepare(
                        "UPDATE scheduled_jobs SET idempotency_key = ?1 WHERE id = ?2",
                    )?;
                    for (id, key) in backfill_rows {
                        upd.execute(params![key, id])?;
                    }
                }
                tx.commit()?;
            }
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_jobs_idempotency ON scheduled_jobs (idempotency_key)",
                [],
            )?;
        }
        if current_ver < 4 {
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_job_attempts_time ON job_attempts (attempted_at DESC)",
                [],
            )?;
        }
        conn.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)?;
        Ok(())
    }

    fn ensure_projects_source_key(conn: &Connection) -> Result<()> {
        let mut has_source_key = false;
        {
            let mut stmt = conn.prepare("PRAGMA table_info(projects)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for col in rows {
                if col? == "source_key" {
                    has_source_key = true;
                    break;
                }
            }
        }
        if !has_source_key {
            conn.execute("ALTER TABLE projects ADD COLUMN source_key TEXT", [])?;
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_projects_source_key ON projects (source_key)",
            [],
        )?;

        // Backfill source_key only for rows missing it, then deduplicate via source_key.
        let needs_backfill: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE source_key IS NULL OR source_key = '')",
            [],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if needs_backfill {
            let mut stmt = conn.prepare(
                "SELECT id, data_json FROM projects WHERE source_key IS NULL OR source_key = '' ORDER BY created_at DESC",
            )?;
            let missing: Vec<(String, String)> = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            drop(stmt);

            let tx = conn.unchecked_transaction()?;
            {
                let mut upd = tx.prepare("UPDATE projects SET source_key = ?1 WHERE id = ?2")?;
                for (id, json) in missing {
                    if let Ok(proj) = serde_json::from_str::<ProjectImport>(&json) {
                        let key = canonical_project_key(&proj);
                        upd.execute(params![key, id])?;
                    }
                }
            }
            tx.commit()?;
            Self::deduplicate_projects_internal(conn)?;
        }
        Ok(())
    }

    fn deduplicate_projects_internal(conn: &Connection) -> Result<()> {
        let mut stmt = conn.prepare(
            "SELECT id, source_key FROM projects WHERE source_key IS NOT NULL AND source_key != '' ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        let mut seen: HashSet<String> = HashSet::new();
        let mut duplicates: Vec<String> = Vec::new();
        for row in rows {
            let (id, key) = row?;
            if !seen.insert(key) {
                duplicates.push(id);
            }
        }
        drop(stmt);
        if !duplicates.is_empty() {
            let tx = conn.unchecked_transaction()?;
            for dup_id in duplicates {
                tx.execute("DELETE FROM projects WHERE id = ?1", params![dup_id])?;
                tx.execute(
                    "DELETE FROM studio_workspaces WHERE project_id = ?1",
                    params![dup_id],
                )?;
            }
            tx.commit()?;
        }
        Ok(())
    }

    pub fn find_project_by_source(&self, probe: &ProjectImport) -> Result<Option<ProjectImport>> {
        let target_key = canonical_project_key(probe);
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT data_json FROM projects WHERE source_key = ?1 ORDER BY created_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![target_key])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_project(&self, project: &ProjectImport) -> Result<()> {
        let json = serde_json::to_string(project)?;
        let target_key = canonical_project_key(project);
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM studio_workspaces WHERE project_id IN (SELECT id FROM projects WHERE source_key = ?1 AND id != ?2)",
            params![target_key, project.id],
        )?;
        tx.execute(
            "DELETE FROM projects WHERE source_key = ?1 AND id != ?2",
            params![target_key, project.id],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, root_dir, source_key, data_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               root_dir = excluded.root_dir,
               source_key = excluded.source_key,
               data_json = excluded.data_json,
               created_at = excluded.created_at",
            params![
                project.id,
                project.name,
                project.root_dir,
                target_key,
                json,
                project.created_at.to_rfc3339()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_project(&self, id: &str) -> Result<Option<ProjectImport>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT data_json FROM projects WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectImport>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT data_json FROM projects ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// Lightweight recent project list for UI drawers/pills: caps row count and strips heavy
    /// `narration_text` transcripts so V8 heap stays bounded across hundreds of projects.
    pub fn list_projects_summary(&self, limit: usize) -> Result<Vec<ProjectImport>> {
        let conn = self.lock_conn()?;
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt =
            conn.prepare("SELECT data_json FROM projects ORDER BY created_at DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![cap], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let mut proj: ProjectImport = serde_json::from_str(&row?)?;
            proj.narration_text.clear();
            proj.narration_text.shrink_to_fit();
            out.push(proj);
        }
        Ok(out)
    }

    pub fn delete_project(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let deleted = tx.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        tx.execute(
            "DELETE FROM studio_workspaces WHERE project_id = ?1",
            params![id],
        )?;
        tx.commit()?;
        Ok(deleted > 0)
    }

    pub fn upsert_studio_workspace(&self, project_id: &str, state_json: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO studio_workspaces (project_id, state_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(project_id) DO UPDATE SET
               state_json = excluded.state_json,
               updated_at = excluded.updated_at",
            params![project_id, state_json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_studio_workspace(&self, project_id: &str) -> Result<Option<String>> {
        let conn = self.lock_conn()?;
        let mut stmt =
            conn.prepare("SELECT state_json FROM studio_workspaces WHERE project_id = ?1")?;
        let mut rows = stmt.query(params![project_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_latest_studio_workspace(&self) -> Result<Option<(String, String)>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT project_id, state_json FROM studio_workspaces ORDER BY updated_at DESC LIMIT 1",
        )?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            Ok(Some((row.get(0)?, row.get(1)?)))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_job(&self, job: &ScheduledJob) -> Result<()> {
        let json = serde_json::to_string(job)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO scheduled_jobs (id, project_id, platform, status, scheduled_for, idempotency_key, data_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               status = excluded.status,
               scheduled_for = excluded.scheduled_for,
               idempotency_key = COALESCE(excluded.idempotency_key, scheduled_jobs.idempotency_key),
               data_json = excluded.data_json,
               updated_at = excluded.updated_at",
            params![
                job.id,
                job.project_id,
                job.platform.as_str(),
                job.status.as_str(),
                job.scheduled_for.to_rfc3339(),
                job.idempotency_key,
                json,
                job.created_at.to_rfc3339(),
                job.updated_at.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn upsert_jobs_batch(&self, jobs: &[ScheduledJob]) -> Result<usize> {
        if jobs.is_empty() {
            return Ok(0);
        }
        let serialized: Vec<(&ScheduledJob, String)> = jobs
            .iter()
            .map(|j| Ok((j, serde_json::to_string(j)?)))
            .collect::<Result<_>>()?;
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO scheduled_jobs (id, project_id, platform, status, scheduled_for, idempotency_key, data_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   status = excluded.status,
                   scheduled_for = excluded.scheduled_for,
                   idempotency_key = COALESCE(excluded.idempotency_key, scheduled_jobs.idempotency_key),
                   data_json = excluded.data_json,
                   updated_at = excluded.updated_at",
            )?;
            for (job, json) in &serialized {
                stmt.execute(params![
                    job.id,
                    job.project_id,
                    job.platform.as_str(),
                    job.status.as_str(),
                    job.scheduled_for.to_rfc3339(),
                    job.idempotency_key,
                    json,
                    job.created_at.to_rfc3339(),
                    job.updated_at.to_rfc3339()
                ])?;
            }
        }
        tx.commit()?;
        Ok(serialized.len())
    }

    /// Finds an active (non-cancelled, non-failed) job matching `idempotency_key` so duplicate
    /// double-clicks or retries return the existing job instead of publishing twice.
    pub fn find_active_job_by_idempotency_key(&self, key: &str) -> Result<Option<ScheduledJob>> {
        let clean = key.trim();
        if clean.is_empty() {
            return Ok(None);
        }
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT data_json FROM scheduled_jobs
             WHERE idempotency_key = ?1
               AND status NOT IN ('cancelled', 'failed')
             ORDER BY updated_at DESC
             LIMIT 1",
        )?;
        let mut rows = stmt.query(params![clean])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_job(&self, id: &str) -> Result<Option<ScheduledJob>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT data_json FROM scheduled_jobs WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    pub fn delete_job(&self, id: &str) -> Result<bool> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let deleted = tx.execute("DELETE FROM scheduled_jobs WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM job_attempts WHERE job_id = ?1", params![id])?;
        tx.commit()?;
        Ok(deleted > 0)
    }

    pub fn list_jobs(&self, status: Option<JobStatus>) -> Result<Vec<ScheduledJob>> {
        self.list_jobs_limited(status, 0)
    }

    /// Lists scheduled jobs, optionally capped to `limit` newest/upcoming rows when `limit > 0`.
    pub fn list_jobs_limited(
        &self,
        status: Option<JobStatus>,
        limit: usize,
    ) -> Result<Vec<ScheduledJob>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(st) = status {
            if limit > 0 {
                let cap = limit.min(2000) as i64;
                let mut stmt = conn.prepare(
                    "SELECT data_json FROM scheduled_jobs WHERE status = ?1 ORDER BY scheduled_for DESC LIMIT ?2",
                )?;
                let rows =
                    stmt.query_map(params![st.as_str(), cap], |row| row.get::<_, String>(0))?;
                for r in rows {
                    out.push(serde_json::from_str(&r?)?);
                }
                out.reverse();
            } else {
                let mut stmt = conn.prepare(
                    "SELECT data_json FROM scheduled_jobs WHERE status = ?1 ORDER BY scheduled_for ASC",
                )?;
                let rows = stmt.query_map(params![st.as_str()], |row| row.get::<_, String>(0))?;
                for r in rows {
                    out.push(serde_json::from_str(&r?)?);
                }
            }
        } else if limit > 0 {
            let cap = limit.min(2000) as i64;
            let mut stmt = conn.prepare(
                "SELECT data_json FROM scheduled_jobs ORDER BY scheduled_for DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![cap], |row| row.get::<_, String>(0))?;
            for r in rows {
                out.push(serde_json::from_str(&r?)?);
            }
            out.reverse();
        } else {
            let mut stmt =
                conn.prepare("SELECT data_json FROM scheduled_jobs ORDER BY scheduled_for ASC")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for r in rows {
                out.push(serde_json::from_str(&r?)?);
            }
        }
        Ok(out)
    }

    /// Prunes excess historical `job_attempts` (retaining the latest `max_attempts`) and
    /// duplicate `video_metrics` snapshots older than 90 days (keeping the latest snapshot per post).
    pub fn prune_old_history(&self, max_attempts: usize) -> Result<()> {
        let conn = self.lock_conn()?;
        let cap = max_attempts.clamp(200, 10_000) as i64;
        let cutoff = (Utc::now() - chrono::Duration::days(90)).to_rfc3339();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM job_attempts WHERE id NOT IN (
                SELECT id FROM job_attempts ORDER BY attempted_at DESC LIMIT ?1
            )",
            params![cap],
        )?;
        tx.execute(
            "DELETE FROM video_metrics WHERE captured_at < ?1 AND id NOT IN (
                SELECT id FROM (
                    SELECT id, ROW_NUMBER() OVER (PARTITION BY platform, remote_post_id ORDER BY captured_at DESC) AS rn
                    FROM video_metrics
                ) WHERE rn = 1
            )",
            params![cutoff],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_due_queue_jobs(&self, now: DateTime<Utc>) -> Result<Vec<ScheduledJob>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT data_json FROM scheduled_jobs
             WHERE status = 'scheduled_queue' AND scheduled_for <= ?1
             ORDER BY scheduled_for ASC",
        )?;
        let rows = stmt.query_map(params![now.to_rfc3339()], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }

    pub fn upsert_metric(&self, snap: &VideoMetricSnapshot) -> Result<()> {
        self.upsert_metrics_batch(std::slice::from_ref(snap))
    }

    pub fn upsert_metrics_batch(&self, snaps: &[VideoMetricSnapshot]) -> Result<()> {
        if snaps.is_empty() {
            return Ok(());
        }
        let serialized: Vec<(&VideoMetricSnapshot, String)> = snaps
            .iter()
            .map(|s| Ok((s, serde_json::to_string(s)?)))
            .collect::<Result<_>>()?;
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO video_metrics (id, platform, remote_post_id, published_at, captured_at, data_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET captured_at = excluded.captured_at, data_json = excluded.data_json",
            )?;
            for (snap, json) in &serialized {
                stmt.execute(params![
                    snap.id,
                    snap.platform.as_str(),
                    snap.remote_post_id,
                    snap.published_at.to_rfc3339(),
                    snap.captured_at.to_rfc3339(),
                    json
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn latest_metrics(&self, platform: Option<Platform>) -> Result<Vec<VideoMetricSnapshot>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(p) = platform {
            let mut stmt = conn.prepare(
                "WITH ranked AS (
                     SELECT data_json, published_at,
                            ROW_NUMBER() OVER (PARTITION BY remote_post_id ORDER BY captured_at DESC) AS rn
                     FROM video_metrics
                     WHERE platform = ?1
                 )
                 SELECT data_json FROM ranked
                 WHERE rn = 1
                 ORDER BY published_at DESC",
            )?;
            let rows = stmt.query_map(params![p.as_str()], |row| row.get::<_, String>(0))?;
            for r in rows {
                out.push(serde_json::from_str(&r?)?);
            }
        } else {
            let mut stmt = conn.prepare(
                "WITH ranked AS (
                     SELECT data_json, published_at,
                            ROW_NUMBER() OVER (PARTITION BY platform, remote_post_id ORDER BY captured_at DESC) AS rn
                     FROM video_metrics
                 )
                 SELECT data_json FROM ranked
                 WHERE rn = 1
                 ORDER BY published_at DESC",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for r in rows {
                out.push(serde_json::from_str(&r?)?);
            }
        }
        Ok(out)
    }

    pub fn upsert_insight_cache(&self, cache_key: &str, payload_json: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO platform_insights_cache (cache_key, payload_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               updated_at = excluded.updated_at",
            params![cache_key, payload_json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_insight_cache(&self, cache_key: &str) -> Result<Option<(String, DateTime<Utc>)>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT payload_json, updated_at FROM platform_insights_cache WHERE cache_key = ?1",
        )?;
        let mut rows = stmt.query(params![cache_key])?;
        if let Some(row) = rows.next()? {
            let payload: String = row.get(0)?;
            let updated_str: String = row.get(1)?;
            let dt = DateTime::parse_from_rfc3339(&updated_str)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(Some((payload, dt)))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_template(&self, tpl: &ContentTemplate) -> Result<()> {
        let json = serde_json::to_string(tpl)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO content_templates (id, name, category, data_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               category = excluded.category,
               data_json = excluded.data_json",
            params![tpl.id, tpl.name, tpl.category, json, tpl.created_at.to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_templates(&self) -> Result<Vec<ContentTemplate>> {
        let conn = self.lock_conn()?;
        let mut stmt =
            conn.prepare("SELECT data_json FROM content_templates ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }

    pub fn delete_template(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM content_templates WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_job_attempt(&self, rec: &JobAttemptRecord) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO job_attempts (id, job_id, profile_id, attempt_no, attempted_at, http_status, error_category, message, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                rec.id,
                rec.job_id,
                rec.profile_id,
                rec.attempt_no,
                rec.attempted_at.to_rfc3339(),
                rec.http_status.map(i64::from),
                rec.error_category.map(|c| c.as_str().to_string()),
                rec.message,
                rec.outcome,
            ],
        )?;
        Ok(())
    }

    pub fn list_job_attempts(&self, job_id: &str) -> Result<Vec<JobAttemptRecord>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, job_id, profile_id, attempt_no, attempted_at, http_status, error_category, message, outcome
             FROM job_attempts
             WHERE job_id = ?1
             ORDER BY attempted_at DESC, attempt_no DESC",
        )?;
        let rows = stmt.query_map(params![job_id], Self::map_attempt_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_all_job_attempts(&self, limit: usize) -> Result<Vec<JobAttemptRecord>> {
        let conn = self.lock_conn()?;
        let cap = limit.clamp(1, 2000) as i64;
        let mut stmt = conn.prepare(
            "SELECT id, job_id, profile_id, attempt_no, attempted_at, http_status, error_category, message, outcome
             FROM job_attempts
             ORDER BY attempted_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![cap], Self::map_attempt_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn map_attempt_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobAttemptRecord> {
        let ts_raw: String = row.get(4)?;
        let attempted_at = DateTime::parse_from_rfc3339(&ts_raw)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let http_status: Option<i64> = row.get(5)?;
        let cat_raw: Option<String> = row.get(6)?;
        Ok(JobAttemptRecord {
            id: row.get(0)?,
            job_id: row.get(1)?,
            profile_id: row.get(2)?,
            attempt_no: row.get::<_, u32>(3)?,
            attempted_at,
            http_status: http_status.and_then(|v| u16::try_from(v).ok()),
            error_category: cat_raw.as_deref().map(PublishErrorCategory::from_str_lossy),
            message: row.get(7)?,
            outcome: row.get(8)?,
        })
    }

    /// Counts jobs for `platform` that were published or natively scheduled since `since`
    /// (used by Smart Preflight to warn before hitting 24-hour platform API volume caps).
    pub fn count_recent_published_jobs(
        &self,
        platform: Platform,
        since: DateTime<Utc>,
    ) -> Result<usize> {
        let conn = self.lock_conn()?;
        let cnt: i64 = conn.query_row(
            "SELECT COUNT(*) FROM scheduled_jobs
             WHERE platform = ?1
               AND status IN ('published', 'scheduled_native')
               AND updated_at >= ?2",
            params![platform.as_str(), since.to_rfc3339()],
            |row| row.get(0),
        )?;
        Ok(cnt.max(0) as usize)
    }

    /// Counts jobs for `platform` occupying the rolling 24-hour publishing quota window
    /// `[window_start, window_end]`, including already published, natively scheduled,
    /// queued, and in-flight publishing jobs so future schedules are accurately checked.
    pub fn count_jobs_in_24h_window(
        &self,
        platform: Platform,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> Result<usize> {
        let conn = self.lock_conn()?;
        let start_s = window_start.to_rfc3339();
        let end_s = window_end.to_rfc3339();
        let cnt: i64 = conn.query_row(
            "SELECT COUNT(*) FROM scheduled_jobs
             WHERE platform = ?1
               AND (
                 (status IN ('published', 'publishing') AND updated_at >= ?2 AND updated_at <= ?3)
                 OR (status IN ('scheduled_native', 'scheduled_queue') AND scheduled_for >= ?2 AND scheduled_for <= ?3)
               )",
            params![platform.as_str(), start_s, end_s],
            |row| row.get(0),
        )?;
        Ok(cnt.max(0) as usize)
    }

    pub fn export_publishing_logs_json(&self) -> Result<String> {
        let jobs = self.list_jobs(None)?;
        let attempts = self.list_all_job_attempts(1000)?;
        let payload = serde_json::json!({
            "exported_at": Utc::now().to_rfc3339(),
            "jobs": jobs,
            "attempts": attempts,
        });
        Ok(serde_json::to_string_pretty(&payload)?)
    }

    pub fn export_publishing_logs_csv(&self) -> Result<String> {
        let jobs = self.list_jobs(None)?;
        let attempts = self.list_all_job_attempts(1000)?;
        let mut out = String::from(
            "record_type,timestamp,job_id,platform,status_or_outcome,attempt_no,http_status,error_category,release_url,message\n",
        );
        let csv_cell = |raw: &str| -> String {
            let safe = raw.replace(['\r', '\n'], " ");
            // Guard against spreadsheet formula injection (=, +, -, @, tab).
            let prefixed = if matches!(
                safe.as_bytes().first(),
                Some(b'=' | b'+' | b'-' | b'@' | b'\t')
            ) {
                format!("'{safe}")
            } else {
                safe
            };
            format!("\"{}\"", prefixed.replace('"', "\"\""))
        };
        for job in &jobs {
            out.push_str(&format!(
                "job,{},{},{},{},{},,{},{},{}\n",
                csv_cell(&job.updated_at.to_rfc3339()),
                csv_cell(&job.id),
                csv_cell(job.platform.as_str()),
                csv_cell(job.status.as_str()),
                job.attempts,
                csv_cell(job.error_category.map(|c| c.as_str()).unwrap_or("")),
                csv_cell(job.release_url.as_deref().unwrap_or("")),
                csv_cell(job.error_message.as_deref().unwrap_or("")),
            ));
        }
        for att in &attempts {
            out.push_str(&format!(
                "attempt,{},{},,{},{},{},{},,{}\n",
                csv_cell(&att.attempted_at.to_rfc3339()),
                csv_cell(&att.job_id),
                csv_cell(&att.outcome),
                att.attempt_no,
                att.http_status.map(|s| s.to_string()).unwrap_or_default(),
                csv_cell(att.error_category.map(|c| c.as_str()).unwrap_or("")),
                csv_cell(&att.message),
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{PlatformPayload, YoutubeOptions};
    use std::collections::HashMap;

    #[test]
    fn roundtrip_jobs_and_due_query() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let job = ScheduledJob {
            id: "job-1".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::ScheduledQueue,
            scheduled_for: now - chrono::Duration::minutes(5),
            local_video_path: Some("video.mp4".into()),
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "Test".into(),
                description: "Desc".into(),
                tags: vec!["edukasi".into()],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: Some("idem-1".into()),
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        db.upsert_job(&job).unwrap();
        let due = db.list_due_queue_jobs(now).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, "job-1");
        assert_eq!(db.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);

        let att = JobAttemptRecord {
            id: "att-1".into(),
            job_id: "job-1".into(),
            profile_id: "default".into(),
            attempt_no: 1,
            attempted_at: now,
            http_status: Some(429),
            error_category: Some(PublishErrorCategory::RateLimited),
            message: "Too many requests".into(),
            outcome: "failed".into(),
        };
        db.record_job_attempt(&att).unwrap();
        let list = db.list_job_attempts("job-1").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].http_status, Some(429));
        assert_eq!(list[0].error_category, Some(PublishErrorCategory::RateLimited));

        let csv = db.export_publishing_logs_csv().unwrap();
        assert!(csv.contains("job-1"));
        assert!(csv.contains("rate_limited"));
    }

    #[test]
    fn latest_metrics_picks_newest_snapshot_regardless_of_insert_order() {
        let db = Database::open_in_memory().unwrap();
        let pub_at = Utc::now() - chrono::Duration::days(3);
        let mk = |id: &str, cap_offset_hours: i64, views: u64| VideoMetricSnapshot {
            id: id.into(),
            platform: Platform::Youtube,
            remote_post_id: "vid-1".into(),
            title: "Episode 1".into(),
            published_at: pub_at,
            captured_at: pub_at + chrono::Duration::hours(cap_offset_hours),
            views,
            likes: 10,
            comments: 2,
            shares: 1,
            saves: 0,
            reach: views,
            watch_time_minutes: 0.0,
            avg_view_duration_sec: 0.0,
            avg_view_percentage: 50.0,
            duration_sec: 120.0,
            subs_gained: 0,
            traffic_sources: HashMap::new(),
            retention_curve: Vec::new(),
        };
        // Insert out-of-order: day 1, day 3 (max), day 2
        db.upsert_metric(&mk("yt_1", 24, 100)).unwrap();
        db.upsert_metric(&mk("yt_3", 72, 950)).unwrap();
        db.upsert_metric(&mk("yt_2", 48, 420)).unwrap();

        let latest = db.latest_metrics(None).unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].views, 950);
    }

    #[test]
    fn roundtrip_studio_workspace_and_cascade_delete() {
        let db = Database::open_in_memory().unwrap();
        let proj = ProjectImport {
            id: "proj-1".into(),
            name: "Tidak Tidur 24 Jam".into(),
            root_dir: "D:\\Videos\\24h".into(),
            master_video_path: None,
            share_video_path: None,
            narration_text: String::new(),
            chapters: Vec::new(),
            recommended_clips: Vec::new(),
            probe: None,
            created_at: Utc::now(),
        };
        db.upsert_project(&proj).unwrap();
        db.upsert_studio_workspace("proj-1", r#"{"schema_version":1,"yt_title":"Test"}"#)
            .unwrap();

        let fetched = db.get_studio_workspace("proj-1").unwrap();
        assert!(fetched.unwrap().contains("Test"));

        let latest = db.get_latest_studio_workspace().unwrap().unwrap();
        assert_eq!(latest.0, "proj-1");

        assert!(db.delete_project("proj-1").unwrap());
        assert!(!db.delete_project("proj-1").unwrap());
        assert!(db.get_studio_workspace("proj-1").unwrap().is_none());
        assert!(db.get_latest_studio_workspace().unwrap().is_none());
    }

    #[test]
    fn upsert_project_deduplicates_same_source_path() {
        let db = Database::open_in_memory().unwrap();
        let make = |id: &str, vid: &str, name: &str| ProjectImport {
            id: id.into(),
            name: name.into(),
            root_dir: "D:\\Videos".into(),
            master_video_path: Some(vid.into()),
            share_video_path: None,
            narration_text: String::new(),
            chapters: Vec::new(),
            recommended_clips: Vec::new(),
            probe: None,
            created_at: Utc::now(),
        };
        let p1 = make("id-1", "D:\\Videos\\Ep1.mp4", "Ep 1 Draft");
        let p2 = make("id-2", "D:/Videos/Ep1.mp4", "Ep 1 Final");
        db.upsert_project(&p1).unwrap();
        db.upsert_project(&p2).unwrap();
        let all = db.list_projects().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "id-2");
        assert_eq!(all[0].name, "Ep 1 Final");
        let found = db.find_project_by_source(&p1).unwrap().unwrap();
        assert_eq!(found.id, "id-2");
    }

    #[test]
    fn idempotency_key_lookup_and_live_sqlite_backup_restore() {
        let dir = std::env::temp_dir().join(format!("kanalcast-db-bkp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src_path = dir.join("src.db");
        let snap_path = dir.join("snap.db");
        let dst_path = dir.join("dst.db");

        let src_db = Database::open(&src_path).unwrap();
        let now = Utc::now();
        let job = ScheduledJob {
            id: "job-idem-1".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::ScheduledQueue,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "Backup Test".into(),
                description: String::new(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: Some("k-unique-123".into()),
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        src_db.upsert_job(&job).unwrap();
        let found = src_db
            .find_active_job_by_idempotency_key("k-unique-123")
            .unwrap()
            .expect("active job should match idempotency_key");
        assert_eq!(found.id, "job-idem-1");

        // Snapshot live WAL DB and restore into another live Database connection.
        src_db.export_snapshot_to_file(&snap_path).unwrap();
        let dst_db = Database::open(&dst_path).unwrap();
        dst_db.restore_from_file(&snap_path).unwrap();
        let restored = dst_db.get_job("job-idem-1").unwrap().expect("job restored");
        assert_eq!(restored.idempotency_key.as_deref(), Some("k-unique-123"));
        // Verify WAL mode and journal_size_limit remain enforced after live restore.
        {
            let conn = dst_db.lock_conn().unwrap();
            let mode: String = conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode.to_ascii_lowercase(), "wal");
            let jlimit: i64 = conn
                .query_row("PRAGMA journal_size_limit", [], |r| r.get(0))
                .unwrap();
            assert!(jlimit > 0);
        }

        // Corrupted SQLite file must fail restore cleanly.
        let bad_path = dir.join("corrupt.db");
        std::fs::write(&bad_path, b"not a valid sqlite database").unwrap();
        assert!(dst_db.restore_from_file(&bad_path).is_err());

        drop(src_db);
        drop(dst_db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_job_cleans_attempts_and_project_summary_omits_narration() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let job = ScheduledJob {
            id: "job-att-1".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::Failed,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "Clean Attempts".into(),
                description: String::new(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: Some("boom".into()),
            error_category: Some(PublishErrorCategory::Unknown),
            idempotency_key: None,
            attempts: 1,
            created_at: now,
            updated_at: now,
        };
        db.upsert_job(&job).unwrap();
        db.record_job_attempt(&JobAttemptRecord {
            id: "att-1".into(),
            job_id: "job-att-1".into(),
            profile_id: "default".into(),
            attempt_no: 1,
            attempted_at: now,
            http_status: Some(500),
            error_category: Some(PublishErrorCategory::Unknown),
            message: "boom".into(),
            outcome: "failed".into(),
        })
        .unwrap();
        assert_eq!(db.list_job_attempts("job-att-1").unwrap().len(), 1);
        db.delete_job("job-att-1").unwrap();
        assert_eq!(db.list_job_attempts("job-att-1").unwrap().len(), 0);

        let proj = ProjectImport {
            id: "proj-sum-1".into(),
            name: "Summary Test".into(),
            root_dir: "D:\\Videos".into(),
            master_video_path: Some("D:\\Videos\\m.mp4".into()),
            share_video_path: None,
            narration_text: "A very long narration body...".repeat(100),
            chapters: vec![],
            recommended_clips: vec![],
            probe: None,
            created_at: now,
        };
        db.upsert_project(&proj).unwrap();
        let summary = db.list_projects_summary(10).unwrap();
        assert_eq!(summary.len(), 1);
        assert!(summary[0].narration_text.is_empty());
        let full = db.get_project("proj-sum-1").unwrap().unwrap();
        assert!(!full.narration_text.is_empty());
    }

    #[test]
    fn migrates_v040_schema_v2_without_idempotency_key_column_and_backfills_keys() {
        let dir = std::env::temp_dir().join(format!("kc-mig-v2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("kanalcast.db");

        // Build an exact v0.4.0 (user_version = 2) database: scheduled_jobs has NO idempotency_key column.
        let now = Utc::now();
        let legacy_job = ScheduledJob {
            id: "job-v2-legacy".into(),
            project_id: Some("proj-v2".into()),
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::ScheduledQueue,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "Legacy V2 Job".into(),
                description: String::new(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: Some("idem-v2-key-123".into()),
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        let job_json = serde_json::to_string(&legacy_job).unwrap();

        {
            let conn = Connection::open(&db_file).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE projects (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    root_dir TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    source_key TEXT,
                    profile_id TEXT NOT NULL DEFAULT 'default'
                );
                CREATE TABLE scheduled_jobs (
                    id TEXT PRIMARY KEY,
                    project_id TEXT,
                    platform TEXT NOT NULL,
                    status TEXT NOT NULL,
                    scheduled_for TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'default'
                );
                CREATE TABLE job_attempts (
                    id TEXT PRIMARY KEY,
                    job_id TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'default',
                    attempt_no INTEGER NOT NULL,
                    attempted_at TEXT NOT NULL,
                    http_status INTEGER,
                    error_category TEXT,
                    message TEXT NOT NULL,
                    outcome TEXT NOT NULL
                );
                CREATE TABLE video_metrics (
                    id TEXT PRIMARY KEY,
                    platform TEXT NOT NULL,
                    remote_post_id TEXT NOT NULL,
                    published_at TEXT NOT NULL,
                    captured_at TEXT NOT NULL,
                    data_json TEXT NOT NULL
                );
                CREATE TABLE platform_insights_cache (
                    cache_key TEXT PRIMARY KEY,
                    payload_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE content_templates (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    category TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'default'
                );
                CREATE TABLE studio_workspaces (
                    project_id TEXT PRIMARY KEY,
                    state_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'default'
                );
                PRAGMA user_version = 2;
                "#,
            )
            .unwrap();
            conn.execute(
                "INSERT INTO scheduled_jobs (id, project_id, platform, status, scheduled_for, data_json, created_at, updated_at, profile_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'default')",
                params![
                    legacy_job.id,
                    legacy_job.project_id,
                    "youtube",
                    "scheduled_queue",
                    now.to_rfc3339(),
                    job_json,
                    now.to_rfc3339(),
                    now.to_rfc3339()
                ],
            )
            .unwrap();
        }

        // Opening with current Database::open must migrate cleanly from v2 -> CURRENT_SCHEMA_VERSION.
        let db = Database::open(&db_file).expect("v2 -> v4 migration must succeed");
        assert_eq!(db.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        assert!(dir.join("kanalcast.db.v2.bak").exists());

        let found = db
            .find_active_job_by_idempotency_key("idem-v2-key-123")
            .unwrap()
            .expect("legacy idempotency_key should be backfilled");
        assert_eq!(found.id, "job-v2-legacy");
        drop(db);

        // Re-opening after migration (with existing .v2.bak file) must remain clean.
        let reopened = Database::open(&db_file).expect("reopen after migration must succeed");
        assert_eq!(reopened.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        drop(reopened);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_schema_v0_to_current_version() {
        let dir = std::env::temp_dir().join(format!("kc-mig-v0-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("kanalcast.db");

        {
            let conn = Connection::open(&db_file).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE projects (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    root_dir TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE scheduled_jobs (
                    id TEXT PRIMARY KEY,
                    project_id TEXT,
                    platform TEXT NOT NULL,
                    status TEXT NOT NULL,
                    scheduled_for TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE content_templates (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    category TEXT NOT NULL,
                    data_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE studio_workspaces (
                    project_id TEXT PRIMARY KEY,
                    state_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                PRAGMA user_version = 0;
                "#,
            )
            .unwrap();
        }

        let db = Database::open(&db_file).expect("v0 -> v4 migration must succeed");
        assert_eq!(db.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        drop(db);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
