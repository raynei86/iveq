//! The app's own database: books on the shelf, providers and model choices.
//! Keys are never stored here, only whether one was saved.

use crate::{StoreError, open_app};
use iveq_types::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::Mutex};

type Result<T> = std::result::Result<T, StoreError>;

pub struct Library {
    db: Mutex<Connection>,
}

#[derive(Debug, Clone)]
pub struct Shelved {
    pub id: String,
    /// File name inside the books folder.
    pub file: String,
    pub title: String,
    pub last_opened_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub key_ref: Option<String>,
    pub max_concurrency: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StageExtra {
    #[serde(default)]
    pub thinking: bool,
    /// Input, cached and output dollars per million tokens, and the peak factor.
    #[serde(default)]
    pub price: Option<[f64; 4]>,
}

fn parse<T: std::str::FromStr<Err = String>>(s: String) -> rusqlite::Result<T> {
    s.parse().map_err(|e: String| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()))
}

impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self { db: Mutex::new(open_app(path)?) })
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        Ok(f(&self.db.lock().unwrap())?)
    }

    pub fn books(&self) -> Result<Vec<Shelved>> {
        self.with(|db| {
            let mut q = db.prepare(
                "SELECT project_id,path,title,last_opened_at FROM library ORDER BY last_opened_at DESC, project_id DESC",
            )?;
            let rows = q.query_map([], |r| {
                Ok(Shelved { id: r.get(0)?, file: r.get(1)?, title: r.get(2)?, last_opened_at: r.get(3)? })
            })?;
            rows.collect()
        })
    }

    pub fn add_book(&self, id: &str, file: &str, title: &str) -> Result<()> {
        self.with(|db| {
            let sql = "INSERT INTO library(project_id,path,title,last_opened_at) VALUES(?1,?2,?3,?4)";
            db.execute(sql, params![id, file, title, crate::repo::now()])
        })?;
        Ok(())
    }

    pub fn touch_book(&self, id: &str) -> Result<()> {
        self.with(|db| {
            db.execute("UPDATE library SET last_opened_at=?1 WHERE project_id=?2", [&crate::repo::now(), id])
        })?;
        Ok(())
    }

    pub fn rename_book(&self, id: &str, title: &str) -> Result<()> {
        self.with(|db| db.execute("UPDATE library SET title=?1 WHERE project_id=?2", [title, id]))?;
        Ok(())
    }

    pub fn remove_book(&self, id: &str) -> Result<()> {
        self.with(|db| db.execute("DELETE FROM library WHERE project_id=?1", [id]))?;
        Ok(())
    }

    pub fn providers(&self) -> Result<Vec<Provider>> {
        self.with(|db| {
            let mut q = db.prepare(
                "SELECT id,name,kind,base_url,key_ref,max_concurrency FROM provider_configs ORDER BY created_at",
            )?;
            let rows = q.query_map([], |r| {
                Ok(Provider {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: parse(r.get(2)?)?,
                    base_url: r.get(3)?,
                    key_ref: r.get(4)?,
                    max_concurrency: r.get(5)?,
                })
            })?;
            rows.collect()
        })
    }

    pub fn save_provider(&self, p: &Provider) -> Result<()> {
        self.with(|db| {
            db.execute(
                "INSERT INTO provider_configs(id,name,kind,base_url,key_ref,max_concurrency,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(id) DO UPDATE SET name=?2,kind=?3,base_url=?4,key_ref=?5,max_concurrency=?6",
                params![p.id, p.name, p.kind.as_str(), p.base_url, p.key_ref, p.max_concurrency, crate::repo::now()],
            )
        })?;
        Ok(())
    }

    pub fn delete_provider(&self, id: &str) -> Result<()> {
        self.with(|db| db.execute("DELETE FROM provider_configs WHERE id=?1", [id]))?;
        Ok(())
    }

    pub fn stage(&self, stage: Stage) -> Result<Option<(StageSettings, StageExtra)>> {
        self.with(|db| {
            db.query_row(
                "SELECT provider_id,model,temperature,extra FROM stage_defaults WHERE stage=?1",
                [stage.as_str()],
                |r| {
                    let extra: StageExtra = serde_json::from_str(&r.get::<_, String>(3)?)
                        .unwrap_or(StageExtra { thinking: false, price: None });
                    let settings = StageSettings {
                        stage,
                        provider_id: r.get(0)?,
                        model: r.get(1)?,
                        temperature: r.get(2)?,
                        thinking: extra.thinking,
                    };
                    Ok((settings, extra))
                },
            )
            .optional()
        })
    }

    pub fn save_stage(&self, s: &StageSettings, price: Option<[f64; 4]>) -> Result<()> {
        let extra = serde_json::to_string(&StageExtra { thinking: s.thinking, price }).expect("plain data");
        self.with(|db| {
            db.execute(
                "INSERT INTO stage_defaults(stage,provider_id,model,temperature,extra) VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(stage) DO UPDATE SET provider_id=?2,model=?3,temperature=?4,extra=?5",
                params![s.stage.as_str(), s.provider_id, s.model, s.temperature, extra],
            )
        })?;
        Ok(())
    }
}
