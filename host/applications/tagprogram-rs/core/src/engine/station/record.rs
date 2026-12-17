//! The record file: its default path, choosing, opening and creating it,
//! and the Record check. qtprogram's record handling; a second `impl`
//! [`Station`] block.

use std::path::{Path, PathBuf};

use crate::model::record::RecordLog;
use crate::model::settings as key;

use super::{Check, Level, PromptKind, Station};

impl Station {
    /// qtprogram's `defaultRecordPath`:
    /// `<Documents>/Tag Programmer/programmed-tags.csv`.
    pub(crate) fn default_record_path(&self) -> PathBuf {
        self.cfg
            .documents_dir
            .join("Tag Programmer")
            .join("programmed-tags.csv")
    }

    /// Raises the `recordFile` prompt, offering the default path and whether
    /// it exists.
    pub(super) fn raise_record_prompt(&mut self) {
        let default_path = self.default_record_path();
        let exists = default_path.exists();
        self.ask(PromptKind::RecordFile {
            default_path,
            exists,
        });
    }

    /// Opens an existing record and saves its path: qtprogram's `openRecord`.
    /// A failure raises an alert and leaves the previous record in place.
    pub(super) fn open_record(&mut self, path: &Path) {
        let mut record = RecordLog::new();
        match record.open(path) {
            Ok(()) => {
                self.save_setting(key::RECORD_PATH, path.to_string_lossy().into_owned());
                self.record = Some(record);
            }
            Err(e) => self.alert("Record File", &e),
        }
        self.check_record();
    }

    /// Creates a new record with its header and saves its path: qtprogram's
    /// `createRecord`. A failure raises an alert.
    pub(super) fn create_record(&mut self, path: &Path) {
        let mut record = RecordLog::new();
        match record.create(path) {
            Ok(()) => {
                self.save_setting(key::RECORD_PATH, path.to_string_lossy().into_owned());
                self.record = Some(record);
            }
            Err(e) => self.alert("Record File", &e),
        }
        self.check_record();
    }

    /// Sets the Record check: qtprogram's `checkRecord`. Fails with no record
    /// or when it is not writable (re-tested on every call); otherwise passes
    /// with the file name and row count.
    pub(crate) fn check_record(&mut self) {
        match &self.record {
            None => self.set(
                Check::Record,
                Level::Fail,
                "No record file. Create or choose one.",
            ),
            Some(r) => match r.writable() {
                Err(e) => self.set(Check::Record, Level::Fail, e),
                Ok(()) => {
                    let name = r
                        .path()
                        .and_then(Path::file_name)
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let n = r.count();
                    let rows = if n == 1 {
                        "1 row".to_owned()
                    } else {
                        format!("{n} rows")
                    };
                    self.set(Check::Record, Level::Ok, format!("{name} ({rows})"));
                }
            },
        }
    }
}
