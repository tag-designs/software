//! The firmware: the release catalog (listing and downloading releases on
//! workers), choosing a release, a file or a tag type, loading the image,
//! detecting the tag's type, and the Firmware check. qtprogram's
//! `refreshCatalog`, `chooseRelease`, `loadImage` and `checkFirmware`; a
//! second `impl` [`Station`] block.

use std::path::Path;

use log::{info, warn};
use tagprobe::{DEV_L432, DEV_U375};

use crate::model::image::load_firmware_image;
use crate::model::settings as key;

use super::{Check, Level, Station, mcu_for_device, mcu_for_page};

impl Station {
    /// Lists the releases on GitHub on a worker (Station > Refresh Firmware
    /// Releases, and at start-up). One at a time. When it finishes the catalog
    /// is reloaded and, if the chosen release has no image loaded yet, the
    /// image is loaded (which may start a download).
    pub(super) fn refresh_catalog(&mut self) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.refresh_error = None;
        // A refresh is also the retry for downloads that failed.
        self.fetch_errors.clear();
        self.check_firmware();
        let catalog = self.catalog.clone();
        self.spawn_work(
            move || catalog.refresh(),
            |s, result| {
                s.refreshing = false;
                if let Err(e) = result {
                    warn!("Could not list firmware releases: {e}");
                    s.refresh_error = Some(e);
                }
                s.catalog.load();
                let release = s.chosen_release();
                if release.is_some() && s.image.is_none() && s.fetching.is_none() {
                    s.reload_for_catalog();
                } else {
                    s.check_firmware();
                }
            },
        );
    }

    /// Chooses a release: qtprogram's `chooseRelease`. Saves it, forgets any
    /// chosen file, and loads its image for the tag type (downloading it if
    /// need be, even when its last download failed).
    pub(super) fn choose_release(&mut self, tag: &str) {
        self.fetch_errors.remove(tag);
        self.save_setting(key::RELEASE, tag);
        self.remove_setting(key::FILE);
        self.remove_setting(key::LEGACY_IMAGE);
        self.image = None;
        self.reload_for_catalog();
    }

    /// Detects the tag type against the chosen release's targets, which
    /// change as releases are chosen and downloaded, then loads the image if
    /// detection did not.
    fn reload_for_catalog(&mut self) {
        self.detect_target();
        if self.image.is_none() {
            self.load_image();
        }
    }

    /// Chooses a local ELF: qtprogram's `chooseFile`. Saves it as the
    /// firmware, forgets the release, adds it to the recent files and loads it.
    /// An empty path (a cancelled file dialog) is ignored.
    pub(super) fn choose_file(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        self.save_setting(key::FILE, path);
        self.remove_setting(key::RELEASE);
        if let Err(e) = self.settings.add_recent_file(path) {
            warn!("{e}");
        }
        self.load_image();
    }

    /// Chooses the tag type by hand: qtprogram's `chooseTarget`. Saves it,
    /// clears the detected flag and loads the image.
    pub(super) fn choose_target(&mut self, name: &str) {
        self.target = name.to_owned();
        self.target_detected = false;
        self.save_setting(key::TARGET, name);
        self.load_image();
    }

    /// The chosen release's tag, if a release is the firmware.
    pub(crate) fn chosen_release(&self) -> Option<String> {
        Some(self.settings.string(key::RELEASE)).filter(|s| !s.is_empty())
    }

    /// The chosen local ELF, if a file (and not a release) is the firmware.
    pub(crate) fn chosen_file(&self) -> Option<String> {
        Some(self.settings.firmware_file())
            .filter(|s| !s.is_empty())
            .filter(|_| self.chosen_release().is_none())
    }

    /// Loads the chosen firmware: qtprogram's `loadImage`, then re-checks it.
    ///
    /// A file is loaded directly, and its identity record sets the tag type. A
    /// release that is not cached starts a download when it has an archive
    /// and its last download did not fail (the image loads when that ends);
    /// a cached one loads the image for the
    /// current tag type, if the release has one. Reading the ELF and hashing
    /// it happen here, on the engine thread.
    pub(super) fn load_image(&mut self) {
        self.image = None;
        if let Some(file) = self.chosen_file() {
            let image = load_firmware_image(Path::new(&file), None);
            if image.identity.found {
                self.target = image.identity.target.clone();
            }
            self.image = Some(image);
        } else if let Some(release) = self.chosen_release() {
            if !self.catalog.is_cached(&release) {
                let has_archive = self
                    .catalog
                    .release(&release)
                    .is_some_and(|r| !r.archive_url.is_empty());
                // A failed download is not retried from here, or its own
                // completion (which reloads) would start the next attempt:
                // choosing the release or refreshing the catalog retries it.
                if has_archive && !self.fetch_errors.contains_key(&release) {
                    self.fetch(&release);
                }
            } else if self.catalog.targets(&release).contains(&self.target) {
                let path = self.catalog.image_path(&release, &self.target);
                self.image = Some(load_firmware_image(&path, Some(&release)));
            }
        }
        self.check_firmware();
    }

    /// Downloads, verifies and installs a release on a worker. One at a time:
    /// a second call while one runs is ignored. When it ends, a failure is kept
    /// for the Firmware check (the catalog logs it), and the chosen release's
    /// image is reloaded if none is loaded -- which also starts the download of
    /// a release chosen while this one ran.
    pub(super) fn fetch(&mut self, release: &str) {
        if self.fetching.is_some() {
            return;
        }
        info!("Fetching {release}");
        self.fetching = Some(release.to_owned());
        self.fetch_errors.remove(release);
        let catalog = self.catalog.clone();
        let tag = release.to_owned();
        self.spawn_work(move || catalog.fetch(&tag), {
            let tag = release.to_owned();
            move |s, result| {
                s.fetching = None;
                if let Err(e) = result {
                    s.fetch_errors.insert(tag.clone(), e);
                }
                s.catalog.load();
                if s.chosen_release().as_deref() == Some(tag.as_str()) {
                    s.image = None;
                }
                if s.chosen_release().is_some() && s.image.is_none() {
                    s.reload_for_catalog();
                } else {
                    s.check_firmware();
                }
            }
        });
    }

    /// Sets the tag type from the attached tag's source path when the chosen
    /// release has that target: qtprogram's `detectTarget`. Loads the image if
    /// the type changed or none is loaded. Does nothing for a file, a blank
    /// board, or a target the release lacks.
    pub(super) fn detect_target(&mut self) {
        let Some(info) = &self.info else { return };
        let Some(release) = self.chosen_release() else {
            return;
        };
        let detected = info
            .source_path
            .rsplit('/')
            .find(|p| !p.is_empty())
            .unwrap_or("")
            .to_owned();
        if !detected.is_empty() && self.catalog.targets(&release).contains(&detected) {
            let changed = detected != self.target;
            self.target = detected.clone();
            self.target_detected = true;
            self.save_setting(key::TARGET, detected.clone());
            if changed || self.image.is_none() {
                self.load_image();
            }
        }
    }

    /// Sets the Firmware check: qtprogram's `checkFirmware`, in its order.
    ///
    /// Fails when nothing is chosen, when the release is not downloaded (with
    /// why: downloading, looking up, unreachable, unpublished, or the download
    /// error), when it has no image for the tag type, when the image has an
    /// error, or when its page size does not match the connected part. Warns
    /// when the image is for a different target than the tag runs, when the
    /// image has a warning, or when it is not a qualified release for the
    /// type. Otherwise passes, saying whether it was verified against a
    /// manifest.
    pub(crate) fn check_firmware(&mut self) {
        let release = self.chosen_release();
        let file = self.chosen_file();
        if release.is_none() && file.is_none() {
            self.set(Check::Firmware, Level::Fail, "Choose the firmware.");
            return;
        }
        if let Some(rel) = &release {
            if !self.catalog.is_cached(rel) {
                let (level, text) = if let Some(e) = self.fetch_errors.get(rel) {
                    (
                        Level::Fail,
                        format!(
                            "{rel} could not be downloaded: {e} \
                             Refresh Firmware Releases to try again."
                        ),
                    )
                } else if self.fetching.as_deref() == Some(rel.as_str()) {
                    (Level::Pending, format!("Downloading {rel}"))
                } else if self.refreshing {
                    (Level::Pending, format!("Looking up {rel} on GitHub"))
                } else if let Some(e) = &self.refresh_error {
                    (
                        Level::Fail,
                        format!("{rel} is not downloaded, and GitHub cannot be reached: {e}"),
                    )
                } else {
                    (Level::Fail, format!("{rel} is not a published release."))
                };
                self.set(Check::Firmware, level, text);
                return;
            }
            if !self.catalog.targets(rel).contains(&self.target) {
                let text = if self.target.is_empty() {
                    "Choose the tag type.".to_owned()
                } else {
                    format!("{rel} has no image for {}.", self.target)
                };
                self.set(Check::Firmware, Level::Fail, text);
                return;
            }
        }
        let Some(image) = self.image.clone() else {
            self.set(Check::Firmware, Level::Fail, "Choose the firmware.");
            return;
        };
        if !image.error.is_empty() {
            self.set(Check::Firmware, Level::Fail, image.error.clone());
            return;
        }
        if let Some(c) = &self.connect {
            let page = image.plan.page_size;
            let mismatch = (page == 4096 && c.device_id != DEV_U375)
                || (page == 2048 && c.device_id != DEV_L432);
            if mismatch {
                self.set(
                    Check::Firmware,
                    Level::Fail,
                    format!(
                        "This image is for an {}, and the tag is an {}.",
                        mcu_for_page(page),
                        mcu_for_device(c.device_id)
                    ),
                );
                return;
            }
        }
        if let Some(runs) = self.tag_target()
            && image.identity.found
            && !image.identity.target.is_empty()
            && runs != image.identity.target
        {
            self.set(
                Check::Firmware,
                Level::Warn,
                format!(
                    "The image is for {}, and the tag runs {runs}.",
                    image.identity.target
                ),
            );
            return;
        }
        if !image.warning.is_empty() {
            self.set(Check::Firmware, Level::Warn, image.warning.clone());
            return;
        }
        if let Some(q) = self.qualification_warning() {
            self.set(Check::Firmware, Level::Warn, q);
            return;
        }
        let how = if image.manifest_verified {
            "verified against its manifest"
        } else {
            "no manifest to check"
        };
        self.set(
            Check::Firmware,
            Level::Ok,
            format!("{}, {how}", image.display_name()),
        );
    }

    /// The target the attached tag runs, from the last component of its source
    /// path; `None` for no tag or an empty path.
    pub(crate) fn tag_target(&self) -> Option<String> {
        let info = self.info.as_ref()?;
        let t = info.source_path.rsplit('/').find(|p| !p.is_empty())?;
        Some(t.to_owned())
    }

    /// qtprogram's `qualificationWarning`: why the image is not known to be
    /// qualified for its target -- a local file, a release not qualified for
    /// it, or a release GitHub has not listed -- or `None` when it is.
    pub(crate) fn qualification_warning(&self) -> Option<String> {
        let image = self.image.as_ref()?;
        let Some(release) = &image.release else {
            return Some(format!(
                "{} is a local file, not a qualified release.",
                image.display_name()
            ));
        };
        let target = if image.identity.target.is_empty() {
            &self.target
        } else {
            &image.identity.target
        };
        match self.catalog.release(release) {
            Some(r) if r.listed && !r.is_qualified(target) => Some(format!(
                "{release} is not qualified for {target}. See the Release Notes."
            )),
            Some(r) if r.listed => None,
            _ => Some(format!(
                "Cannot tell whether {release} is qualified for {target}: GitHub has not been reached."
            )),
        }
    }
}
