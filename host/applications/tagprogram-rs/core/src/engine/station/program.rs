//! The programming gate: whether the station may program now and why not,
//! whether the attached tag holds a calibration, what the Program dialog
//! shows (the preview and the label checks against the record), and the
//! probe's erase plan and chip for an image. qtprogram's `canProgram` and
//! the Program dialog's checks; a second `impl` [`Station`] block.

use serde_json::{Value, json};
use tagprobe::{DEV_L432, DEV_U375};

use crate::model::flashplan::Erase;
use crate::model::image::FirmwareImage;

use super::{Check, Level, Station, state_name};

impl Station {
    /// qtprogram's `canProgram`: the first reason it may not program.
    ///
    /// `Err` while a session or a worker runs or an attach is in progress; when
    /// Programmer, Base, SWD or Record is not OK; when Supply fails; or when
    /// Firmware fails or is pending, or the image is not usable. Its text is
    /// the Program button's tooltip and the Program dialog's refusal. A blank
    /// board (Tag warning) may be programmed.
    pub(crate) fn can_program(&self) -> Result<(), String> {
        if self.session_running() {
            return Err("Programming is in progress.".into());
        }
        if self.attach_retry.is_some() || self.worker_busy {
            return Err("Connecting to the tag.".into());
        }
        for c in [Check::Programmer, Check::Base, Check::Swd, Check::Record] {
            if self.level(c) != Level::Ok {
                return Err(self.text(c).to_owned());
            }
        }
        if self.level(Check::Supply) == Level::Fail {
            return Err(self.text(Check::Supply).to_owned());
        }
        let fw = self.level(Check::Firmware);
        if fw == Level::Fail
            || fw == Level::Pending
            || !self.image.as_ref().is_some_and(|i| i.usable())
        {
            return Err(self.text(Check::Firmware).to_owned());
        }
        Ok(())
    }

    /// The tag carries calibration constants in flash (a CompassTag or
    /// IMUTag), from the attached tag's type or, for a blank board, the
    /// image's.
    pub(crate) fn calibrated_tag(&self) -> bool {
        use tagcore::proto::TagType;
        let t = self.info.as_ref().map(|i| i.tag_type).unwrap_or_else(|| {
            self.image
                .as_ref()
                .map(|i| i.identity.tag_type)
                .unwrap_or(0)
        });
        t == TagType::Compasstag as i32 || t == TagType::Imutag as i32
    }

    /// The `program_preview` query: what the Program dialog shows -- the tag,
    /// the image, the erase, what is lost and kept, and notes -- or
    /// `{ ok: false, reason }` when [`Self::can_program`] refuses.
    ///
    /// # Panics
    ///
    /// Never in practice: `can_program` succeeding implies a usable image.
    pub(super) fn program_preview(&self) -> Value {
        if let Err(reason) = self.can_program() {
            return json!({ "ok": false, "reason": reason });
        }
        let image = self.image.as_ref().expect("usable image");
        let supply = self.text(Check::Supply);
        let tag = match (&self.info, &self.status) {
            (Some(info), status) => format!(
                "{}  {}  UUID {}  {supply}",
                self.tag_target().unwrap_or_default(),
                status
                    .as_ref()
                    .map(|s| state_name(s.state))
                    .unwrap_or_default(),
                info.uuid
            ),
            (None, _) => format!("No firmware answers (blank board); {supply}"),
        };
        let commit = if image.identity.git_hash.is_empty() {
            image.manifest_commit.chars().take(8).collect()
        } else {
            image.identity.git_hash.clone()
        };
        let mut lost = Vec::new();
        let mut kept = Vec::new();
        if self.info.is_some() {
            lost.push("The tag's log. Download it first with Tag Monitor.".to_owned());
        }
        lost.push("The tag's stored configuration.".to_owned());
        if self.calibrated_tag() {
            if image.plan.no_layout {
                lost.push("Its calibration constants: this image predates the flash layout record, so all of flash is erased.".to_owned());
            } else if !image.plan.keeps_calibration() {
                lost.push(
                    "Its calibration constants: this image keeps no calibration page.".to_owned(),
                );
            } else {
                kept.push("Its calibration constants.".to_owned());
            }
        }
        kept.push("The RTC trim and the board UUID.".to_owned());
        let mut notes = Vec::new();
        if let Some(runs) = self.tag_target()
            && image.identity.found
            && !image.identity.target.is_empty()
            && runs != image.identity.target
        {
            notes.push(format!(
                "The image is for {}, and the tag runs {runs}. Is it the right image?",
                image.identity.target
            ));
        }
        if let Some(q) = self.qualification_warning() {
            notes.push(q);
        }
        json!({
            "ok": true,
            "reason": "",
            "tag": tag,
            "image": format!("{}, commit {commit}\nSHA-256 {}", image.display_name(), image.sha256),
            "erase": image.plan.summary(),
            "lost": lost,
            "kept": kept,
            "notes": notes,
        })
    }

    /// The `label_notes` query: warnings about the label as typed -- that it
    /// is recorded for another tag, or that this tag is recorded under other
    /// labels. Empty without a record or an attached tag.
    pub(super) fn label_notes(&self, label: &str) -> Vec<String> {
        let label = label.trim();
        let mut notes = Vec::new();
        let (Some(record), Some(uuid)) = (&self.record, self.info.as_ref().map(|i| i.uuid.clone()))
        else {
            return notes;
        };
        if let Some(conflict) = self.label_conflict(label, &uuid) {
            notes.push(conflict);
        }
        let labels = record.labels_for_uuid(&uuid);
        if !labels.is_empty() && !labels.iter().any(|l| l == label) {
            notes.push(format!("This tag is recorded as {}.", labels.join(", ")));
        }
        notes
    }

    /// The warning when `label` is already recorded for a tag other than
    /// `uuid`: two boards sharing a label make the record ambiguous. `None`
    /// when the label is empty, unused, or recorded only for `uuid`, or when
    /// no record is open.
    ///
    /// For a blank board `uuid` is empty, so every recorded use of the label
    /// counts. The UI asks this after the Program or Retest dialog and makes
    /// the user confirm (a port difference: qtprogram only noted it).
    pub(crate) fn label_conflict(&self, label: &str, uuid: &str) -> Option<String> {
        let label = label.trim();
        let record = self.record.as_ref()?;
        if label.is_empty() {
            return None;
        }
        let others: Vec<String> = record
            .uuids_for_label(label)
            .into_iter()
            .filter(|u| u != uuid)
            .collect();
        (!others.is_empty()).then(|| {
            format!(
                "{label} is already recorded for {} {}.",
                if others.len() == 1 {
                    "another tag, UUID"
                } else {
                    "other tags, UUIDs"
                },
                others.join(", ")
            )
        })
    }

    /// The `retest_default_label` query: the last label recorded for the
    /// attached tag's UUID, or empty.
    pub(super) fn retest_default_label(&self) -> String {
        match (&self.record, &self.info) {
            (Some(r), Some(info)) => r
                .labels_for_uuid(&info.uuid)
                .last()
                .cloned()
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The erase that goes with the chosen image, for tagprobe: a mass erase,
    /// the pages below the calibration page (keeping calibration and what
    /// lies above), or only the pages the image covers.
    pub(crate) fn probe_erase(&self, image: &FirmwareImage) -> tagprobe::Erase {
        match image.plan.erase {
            Erase::All => tagprobe::Erase::All,
            Erase::BelowCalibration => tagprobe::Erase::Range {
                start: 0x0800_0000,
                end: 0x0800_0000
                    + (image.plan.last_erased_page as u64 + 1) * u64::from(image.plan.page_size),
            },
            _ => tagprobe::Erase::ImagePages,
        }
    }

    /// The part's internal flash in bytes: what the tag reports, else what
    /// a blank board's image was linked for. A UIUCTag is an STM32L432KB
    /// (128 KB) running an image linked for the 256 KB KC.
    ///
    /// `None` when neither is known; reads the ELF from disk for a blank
    /// board.
    fn flash_bytes(&self, image: &FirmwareImage) -> Option<u32> {
        let reported = self
            .info
            .as_ref()
            .map(|i| i.intflashsz * 1024)
            .filter(|&b| b > 0)
            .and_then(|b| u32::try_from(b).ok());
        reported.or_else(|| {
            crate::model::elf::Elf::load(&image.elf_path)
                .ok()?
                .symbol("__flash0_size__")
        })
    }

    /// The probe-rs target for the attached part and the image: the SWD device
    /// id when connected, else the family the image's page size implies, sized
    /// by [`Self::flash_bytes`].
    ///
    /// # Errors
    ///
    /// tagprobe's message when no probe-rs target fits the part and size.
    pub(crate) fn chip(&self, image: &FirmwareImage) -> Result<&'static str, String> {
        let device =
            self.connect
                .as_ref()
                .map(|c| c.device_id)
                .unwrap_or(if image.plan.page_size == 4096 {
                    DEV_U375
                } else {
                    DEV_L432
                });
        tagprobe::chip_for(device, self.flash_bytes(image))
    }
}
