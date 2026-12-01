use crate::error::{KanalCastError, Result};
use crate::models::{
    ContentTemplate, JobStatus, Platform, ProjectImport, ScheduledJob, VideoMetricSnapshot,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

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
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| KanalCastError::Config("Database mutex was poisoned.".into()))
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                root_dir TEXT NOT NULL,
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS scheduled_jobs (
                id TEXT PRIMARY KEY,
                project_id TEXT,
                platform TEXT NOT NULL,
                status TEXT NOT NULL,
                scheduled_for TEXT NOT NULL,
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_jobs_status_time
                ON scheduled_jobs (status, scheduled_for);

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
                name TEXT NOT NULL,
                category TEXT NOT NULL,
                data_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS studio_workspaces (
                project_id TEXT PRIMARY KEY,
                state_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            "#,
        )?;
        Self::deduplicate_projects_internal(&conn)?;
        Ok(())
    }

    fn deduplicate_projects_internal(conn: &Connection) -> Result<()> {
        let mut stmt =
            conn.prepare("SELECT id, data_json FROM projects ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        let mut seen: HashSet<String> = HashSet::new();
        let mut duplicates: Vec<String> = Vec::new();
        for row in rows {
            let (id, json) = row?;
            if let Ok(proj) = serde_json::from_str::<ProjectImport>(&json) {
                let key = canonical_project_key(&proj);
                if !seen.insert(key) {
                    duplicates.push(id);
                }
            }
        }
        drop(stmt);
        for dup_id in duplicates {
            conn.execute("DELETE FROM projects WHERE id = ?1", params![dup_id])?;
            conn.execute(
                "DELETE FROM studio_workspaces WHERE project_id = ?1",
                params![dup_id],
            )?;
        }
        Ok(())
    }

    pub fn find_project_by_source(&self, probe: &ProjectImport) -> Result<Option<ProjectImport>> {
        let target_key = canonical_project_key(probe);
        let conn = self.lock_conn()?;
        let mut stmt =
            conn.prepare("SELECT data_json FROM projects ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        for row in rows {
            let json = row?;
            if let Ok(proj) = serde_json::from_str::<ProjectImport>(&json) {
                if canonical_project_key(&proj) == target_key {
                    return Ok(Some(proj));
                }
            }
        }
        Ok(None)
    }

    pub fn upsert_project(&self, project: &ProjectImport) -> Result<()> {
        let json = serde_json::to_string(project)?;
        let target_key = canonical_project_key(project);
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare("SELECT id, data_json FROM projects")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut stale_ids = Vec::new();
        for row in rows {
            let (id, existing_json) = row?;
            if id != project.id {
                if let Ok(existing) = serde_json::from_str::<ProjectImport>(&existing_json) {
                    if canonical_project_key(&existing) == target_key {
                        stale_ids.push(id);
                    }
                }
            }
        }
        drop(stmt);
        for stale in stale_ids {
            conn.execute("DELETE FROM projects WHERE id = ?1", params![stale])?;
        }

        conn.execute(
            "INSERT INTO projects (id, name, root_dir, data_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, root_dir = excluded.root_dir, data_json = excluded.data_json, created_at = excluded.created_at",
            params![
                project.id,
                project.name,
                project.root_dir,
                json,
                project.created_at.to_rfc3339()
            ],
        )?;
        Ok(())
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

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        conn.execute("DELETE FROM studio_workspaces WHERE project_id = ?1", params![id])?;
        Ok(())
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
            "INSERT INTO scheduled_jobs (id, project_id, platform, status, scheduled_for, data_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               status = excluded.status,
               scheduled_for = excluded.scheduled_for,
               data_json = excluded.data_json,
               updated_at = excluded.updated_at",
            params![
                job.id,
                job.project_id,
                job.platform.as_str(),
                job.status.as_str(),
                job.scheduled_for.to_rfc3339(),
                json,
                job.created_at.to_rfc3339(),
                job.updated_at.to_rfc3339()
            ],
        )?;
        Ok(())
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

    pub fn delete_job(&self, id: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM scheduled_jobs WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_jobs(&self, status: Option<JobStatus>) -> Result<Vec<ScheduledJob>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(st) = status {
            let mut stmt = conn.prepare(
                "SELECT data_json FROM scheduled_jobs WHERE status = ?1 ORDER BY scheduled_for ASC",
            )?;
            let rows = stmt.query_map(params![st.as_str()], |row| row.get::<_, String>(0))?;
            for r in rows {
                out.push(serde_json::from_str(&r?)?);
            }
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
        let json = serde_json::to_string(snap)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO video_metrics (id, platform, remote_post_id, published_at, captured_at, data_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET captured_at = excluded.captured_at, data_json = excluded.data_json",
            params![
                snap.id,
                snap.platform.as_str(),
                snap.remote_post_id,
                snap.published_at.to_rfc3339(),
                snap.captured_at.to_rfc3339(),
                json
            ],
        )?;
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
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        db.upsert_job(&job).unwrap();
        let due = db.list_due_queue_jobs(now).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, "job-1");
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

        db.delete_project("proj-1").unwrap();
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
        db.upsert_project(&make("id-1", "D:\\Videos\\Ep1.mp4", "Ep 1 Draft"))
            .unwrap();
        db.upsert_project(&make("id-2", "D:/Videos/Ep1.mp4", "Ep 1 Final"))
            .unwrap();
        let all = db.list_projects().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "id-2");
        assert_eq!(all[0].name, "Ep 1 Final");
    }
}
