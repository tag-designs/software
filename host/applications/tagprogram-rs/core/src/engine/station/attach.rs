//! The base and the tag: finding and choosing a base, attaching (through
//! the SWD connect check, then the monitor), the status poll and the supply
//! check, waking and forgetting the tag, and the tag row's Next Tag, Stop,
//! Erase and Sync. qtprogram's `checkBase`, `attach`, `poll` and their
//! neighbours; a second `impl` [`Station`] block.

use std::time::Instant;

use log::warn;
use tagcore::UsbDev;
use tagcore::proto::{TagInfo, TagState};
use tagprobe::{DEV_L432, Driver};

use crate::model::settings as key;

use super::{
    ATTACH_RETRY, ATTACH_TRIES, BASE_POLL, Check, L432_MAX_VOLTS, LOW_VOLTS, Level, MISSED_POLLS,
    PromptKind, STATUS_POLL, Station, TAG_QUIET_SLEEP, identity_field, now_ms, state_name,
};

impl Station {
    /// Looks for bases on USB and chooses one: qtprogram's `checkBase`.
    ///
    /// Does nothing while busy or attached. With none it warns and arms the
    /// base poll; with one, or with the saved serial among several, it uses
    /// it; otherwise it raises the `chooseBase` prompt. Using a base may
    /// attach (see [`Self::base_ready`]).
    pub(super) fn check_base(&mut self) {
        if self.busy() || self.attached() {
            return;
        }
        let bases = tagprobe::list();
        if bases.is_empty() {
            self.have_base = false;
            self.set(
                Check::Base,
                Level::Warn,
                "No base on USB. Plug in the base.",
            );
            if self.base_poll.is_none() {
                self.base_poll = Some(Instant::now() + BASE_POLL);
            }
            return;
        }
        self.base_poll = None;
        let saved = self.settings.string(key::BASE_SERIAL);
        if bases.len() == 1 {
            self.use_base(bases[0].clone());
        } else if let Some(b) = bases
            .iter()
            .find(|b| !saved.is_empty() && b.serial == saved)
        {
            self.use_base(b.clone());
        } else {
            self.set(
                Check::Base,
                Level::Warn,
                format!("{} bases on USB: choose one.", bases.len()),
            );
            self.raise_base_prompt(&bases);
        }
    }

    /// Queues the `chooseBase` prompt listing `bases`, with the saved base
    /// preselected. The answer's index refers to this listing, which the
    /// prompt keeps (see [`PromptKind::ChooseBase`]).
    fn raise_base_prompt(&mut self, bases: &[UsbDev]) {
        let saved = self.settings.string(key::BASE_SERIAL);
        let current = bases.iter().position(|b| b.serial == saved).unwrap_or(0);
        let label = if bases.len() > 1 {
            "Several bases are connected. Use:"
        } else {
            "Use:"
        };
        self.ask(PromptKind::ChooseBase {
            label,
            bases: bases.to_vec(),
            current,
        });
    }

    /// Station > Choose Base...: qtprogram's `listBases`. Forgets the tag and
    /// raises `chooseBase`, or an info alert while busy or with no base.
    pub(super) fn list_bases(&mut self) {
        if self.busy() {
            self.alert_styled(
                "Choose a Base",
                "No ST-LINK is on USB, or programming is in progress.",
                "info",
            );
            return;
        }
        self.forget_tag();
        let bases = tagprobe::list();
        if bases.is_empty() {
            self.alert_styled(
                "Choose a Base",
                "No ST-LINK is on USB, or programming is in progress.",
                "info",
            );
            return;
        }
        self.raise_base_prompt(&bases);
    }

    /// Uses `base`: qtprogram's `chooseBase`, with the base's identity added.
    ///
    /// Fails the Base check for a base whose serial cannot be read while
    /// others are plugged in, since it could not be found again. Otherwise it
    /// saves the serial, sends the identify command (`F6 99`) to choose the
    /// probe driver, sets the Base row, and calls [`Self::base_ready`], which
    /// attaches when automatic attach is on.
    pub(super) fn use_base(&mut self, base: UsbDev) {
        if base.serial.is_empty() && tagprobe::list().len() > 1 {
            self.have_base = false;
            self.set(
                Check::Base,
                Level::Fail,
                "Cannot read this base's ST-LINK serial, so it cannot be told from the others; unplug the other bases.",
            );
            return;
        }
        if !base.serial.is_empty() {
            self.save_setting(key::BASE_SERIAL, base.serial.clone());
        }
        self.base_identity = tagprobe::identify(&base);
        let serial = if base.serial.is_empty() {
            "(serial not readable; the only base)".to_owned()
        } else {
            base.serial.clone()
        };
        let text = match &self.base_identity {
            Some(id) => format!(
                "ST-LINK {serial}: {} {}",
                identity_field(id, "base").unwrap_or("base"),
                identity_field(id, "fw").unwrap_or("")
            ),
            None => format!("ST-LINK {serial} (older base firmware: field-safe driver)"),
        };
        self.base = Some(base);
        self.have_base = true;
        self.set(Check::Base, Level::Ok, text);
        self.base_ready();
    }

    /// qtprogram's `baseReady`: attaches when automatic attach is on, else
    /// sets the SWD row to ask for Attach, warning that it resets the tag.
    fn base_ready(&mut self) {
        if self.auto_attach() && self.level(Check::Programmer) == Level::Ok {
            self.attach();
        } else {
            self.set(
                Check::Swd,
                Level::Pending,
                "Press Attach to connect (this resets the tag).",
            );
        }
    }

    /// The probe driver for the base: probe-rs's own ST-LINK driver for a base
    /// that answered the identify command, tagprobe's field-safe one
    /// otherwise.
    pub(crate) fn driver(&self) -> Driver {
        Driver::for_identity(self.base_identity.as_deref())
    }

    // ---- attach ------------------------------------------------------

    /// Attaches to the tag: qtprogram's `attach`. **This resets the tag.**
    ///
    /// Ignored while busy. Forgets the tag, re-finds the base on USB (it may
    /// have been replugged), marks Supply, Tag and Tag state pending, and runs
    /// the SWD connect check on a worker with [`Self::worker_busy`] set. When it
    /// returns, the SWD and Supply rows are set and, on success, the monitor
    /// attach begins ([`Self::attach_tag`]); on failure the Firmware check is
    /// re-run against what is known.
    ///
    /// If no base is known, [`Self::check_base`] runs first. With automatic
    /// attach on, that can itself attach (through `use_base` and
    /// `base_ready`); this call then stops, so one connect check runs.
    pub(crate) fn attach(&mut self) {
        if self.busy() {
            return;
        }
        self.forget_tag();
        if !self.have_base {
            self.check_base();
            if self.busy() {
                return;
            }
        }
        let Some(base) = self.find_base() else {
            self.set(
                Check::Base,
                Level::Warn,
                "The base is not on USB. Plug it in.",
            );
            if self.base_poll.is_none() {
                self.base_poll = Some(Instant::now() + BASE_POLL);
            }
            return;
        };
        self.base = Some(base.clone());
        for c in [Check::Supply, Check::Tag, Check::TagState] {
            self.set(c, Level::Pending, "");
        }
        self.set(Check::Swd, Level::Pending, "Connecting over SWD");
        self.worker_busy = true;
        self.spawn_work(
            move || tagprobe::connect_check(&base),
            |s, result| {
                s.worker_busy = false;
                match result {
                    Err(e) => {
                        s.connect = None;
                        s.set(
                            Check::Swd,
                            Level::Fail,
                            format!("{e}. Is a tag in the base, and powered?"),
                        );
                        s.check_supply();
                        s.check_firmware();
                    }
                    Ok(c) => {
                        s.set(
                            Check::Swd,
                            Level::Ok,
                            format!("0x{:03x} {}", c.device_id, c.device_name),
                        );
                        s.connect = Some(c);
                        s.check_supply();
                        s.attach_tag(ATTACH_TRIES);
                    }
                }
            },
        );
    }

    /// The chosen base, re-found on USB by its saved serial, or the only base
    /// when just one is plugged in; `None` otherwise.
    pub(crate) fn find_base(&self) -> Option<UsbDev> {
        let bases = tagprobe::list();
        let saved = self.settings.string(key::BASE_SERIAL);
        bases
            .iter()
            .find(|b| !saved.is_empty() && b.serial == saved)
            .cloned()
            .or_else(|| (bases.len() == 1).then(|| bases[0].clone()))
    }

    /// Attaches the monitor and reads the tag: qtprogram's `attachTag`.
    ///
    /// On success it sets the Tag row, reads the status, detects the tag type,
    /// starts the status poll and re-checks the firmware. If nothing was
    /// attached it retries `tries - 1` more times, [`ATTACH_RETRY`] apart (the
    /// ST-LINK may still be held after the connect check), unless the attach
    /// found a blank board ([`Tag::found_no_firmware`](tagcore::Tag::found_no_firmware)), which no retry can
    /// change. When the tries run out, the board is blank, or the link
    /// opened but the firmware does not answer `TagInfo`, it
    /// detaches and takes the tag for a blank board or one in its bootloader:
    /// the Tag row warns and asks for the tag type.
    pub(super) fn attach_tag(&mut self, tries: u32) {
        let base = self.base.clone().unwrap_or_default();
        if self.tag.attach(&base)
            && let Ok(info) = self.tag.tag_info()
        {
            self.set_tag_info(info);
            self.read_status();
            self.check_tag_state();
            self.detect_target();
            self.status_poll = Some(Instant::now() + STATUS_POLL);
            self.check_firmware();
            return;
        }
        // A blank board is known at the first try; retrying would only
        // reset it again and log the same thing.
        if tries > 1 && !self.attached() && !self.tag.found_no_firmware() {
            self.attach_retry = Some((Instant::now() + ATTACH_RETRY, tries - 1));
            return;
        }
        self.tag.detach();
        self.info = None;
        self.set(
            Check::Tag,
            Level::Warn,
            "No firmware answers: a blank board, or one in its bootloader. Choose the tag type.",
        );
        self.set(Check::TagState, Level::Pending, "");
        self.check_firmware();
    }

    /// Takes `info` as the attached tag's `TagInfo`: stores it and sets the
    /// Tag row to its board and commit.
    ///
    /// Every read of `TagInfo` that replaces [`Station::info`] goes through
    /// here, so the Tag row and the tag panel always name the same firmware
    /// -- after programming, the new image rather than the one it replaced.
    pub(crate) fn set_tag_info(&mut self, info: TagInfo) {
        self.set(
            Check::Tag,
            Level::Ok,
            format!("{}, {}", info.board_desc, info.githash),
        );
        self.info = Some(info);
    }

    /// Re-attaches to the base after programming or a read-back; true if the
    /// monitor link opens. **This resets the tag.**
    ///
    /// Does not ask for `TagInfo`, so true does not mean the firmware answers.
    /// Used by the session and by writing the record.
    pub(crate) fn reattach(&mut self) -> bool {
        self.tag.detach();
        match self.find_base() {
            Some(b) => self.tag.attach(&b),
            None => false,
        }
    }

    /// Stops the status poll, so a session's own status reads are the only
    /// monitor traffic.
    pub(crate) fn stop_status_poll(&mut self) {
        self.status_poll = None;
    }

    /// Restarts the status poll after a session.
    pub(crate) fn resume_status_poll(&mut self) {
        self.status_poll = Some(Instant::now() + STATUS_POLL);
    }

    /// Detaches and forgets everything about the tag: qtprogram's
    /// `forgetTag`. Stops the status poll and any attach retry. Leaves the
    /// checks as they are; the callers set them.
    pub(crate) fn forget_tag(&mut self) {
        self.status_poll = None;
        self.attach_retry = None;
        self.tag.detach();
        self.info = None;
        self.status = None;
        self.offset = None;
        self.missed = 0;
        self.last_answer = None;
    }

    /// Makes sure an attached tag answers before a session talks to it:
    /// true if it does.
    ///
    /// A status read is tried first. If the tag does not answer -- typically
    /// it went to sleep because nothing asked it anything for longer than
    /// [`TAG_QUIET_SLEEP`] -- the monitor is attached again, **which resets
    /// the tag**, and `TagInfo` and the status are read afresh. That is
    /// acceptable at the start of a session: programming replaces the image
    /// anyway, and a retest starts from a fresh boot either way.
    pub(crate) fn wake_tag(&mut self) -> bool {
        if self.read_status() {
            return true;
        }
        let quiet = self.last_answer.map_or(String::new(), |t| {
            format!(
                " after {:.0} s without a request",
                t.elapsed().as_secs_f64()
            )
        });
        warn!(
            "The tag did not answer{quiet}; it may have gone to sleep. Attaching again, which resets it."
        );
        if !self.reattach() {
            return false;
        }
        match self.tag.tag_info() {
            Ok(info) => {
                self.set_tag_info(info);
                self.read_status();
                self.check_tag_state();
                true
            }
            Err(_) => false,
        }
    }

    /// Sets the Supply check from the connect check's voltage: qtprogram's
    /// `checkSupply`. Above 3.6 V on an L432 fails; below 1.8 V warns.
    fn check_supply(&mut self) {
        let volts = self.connect.as_ref().and_then(|c| c.voltage);
        let device = self.connect.as_ref().map(|c| c.device_id);
        match volts {
            None => self.set(Check::Supply, Level::Pending, ""),
            Some(v) if device == Some(DEV_L432) && v > L432_MAX_VOLTS => self.set(
                Check::Supply,
                Level::Fail,
                format!("{v:.2} V: above the STM32L432's 3.6 V maximum. Lower the supply."),
            ),
            Some(v) if v < LOW_VOLTS => self.set(
                Check::Supply,
                Level::Warn,
                format!("{v:.2} V: low; programming may fail."),
            ),
            Some(v) => self.set(Check::Supply, Level::Ok, format!("{v:.2} V")),
        }
    }

    /// Reads the tag's status, and with it the clock offset; true on success.
    /// Clears the missed-poll count. On failure leaves the last status in
    /// place.
    pub(crate) fn read_status(&mut self) -> bool {
        match self.tag.status() {
            Ok(status) => {
                self.offset = Some((status.millis - now_ms()) as f64 / 1000.0);
                self.status = Some(status);
                self.missed = 0;
                self.last_answer = Some(Instant::now());
                true
            }
            Err(_) => false,
        }
    }

    /// Sets the Tag state check from the last status: qtprogram's
    /// `checkTagState`. IDLE passes; FINISHED and ABORTED warn that programming
    /// erases the log; TEST and SRESET (erasing) are pending; any other state is
    /// a deployment that programming stops and erases.
    pub(crate) fn check_tag_state(&mut self) {
        let Some(status) = &self.status else { return };
        let name = state_name(status.state);
        let state = TagState::try_from(status.state).unwrap_or(TagState::StateUnspecified);
        match state {
            TagState::Idle => self.set(Check::TagState, Level::Ok, name),
            TagState::Aborted | TagState::Finished => self.set(
                Check::TagState,
                Level::Warn,
                format!("{name}: holds a log, which programming erases. Download it with Tag Monitor first."),
            ),
            TagState::Test | TagState::SReset => {
                self.set(Check::TagState, Level::Pending, format!("{name} in progress"))
            }
            _ => self.set(
                Check::TagState,
                Level::Warn,
                format!("{name}: deployed. Programming stops it and erases its log."),
            ),
        }
    }

    /// The status poll: qtprogram's `poll`. Skipped during a session or
    /// while a worker owns the base. After [`MISSED_POLLS`] failed reads in a
    /// row the tag is forgotten and the user asked to attach again.
    ///
    /// A failed read after the tag has gone [`TAG_QUIET_SLEEP`] without an
    /// answer forgets it at once: the polls were held up (the engine was
    /// busy, or the process throttled), the tag went to sleep, and it will
    /// not answer again until it is reset. The Tag row says so.
    pub(super) fn poll(&mut self) {
        if self.session_running() || !self.attached() || self.worker_busy {
            return;
        }
        if self.read_status() {
            self.check_tag_state();
            return;
        }
        let asleep = self
            .last_answer
            .filter(|t| t.elapsed() >= TAG_QUIET_SLEEP)
            .map(|t| t.elapsed().as_secs_f64());
        self.missed += 1;
        if self.missed >= MISSED_POLLS || asleep.is_some() {
            self.forget_tag();
            let text = match asleep {
                Some(s) => format!(
                    "The tag went to sleep: nothing asked it anything for {s:.0} s. Press Attach."
                ),
                None => "The tag stopped answering. Press Attach.".to_owned(),
            };
            self.set(Check::Tag, Level::Warn, text);
            self.set(Check::TagState, Level::Pending, "");
            self.set(
                Check::Swd,
                Level::Pending,
                "Press Attach to connect (this resets the tag).",
            );
        }
    }

    /// Next Tag: qtprogram's `nextTag`. Ignored while busy. Forgets the tag,
    /// the connect check, the session and its result, and asks the user to
    /// swap the tag and press Attach. Does not attach.
    pub(super) fn next_tag(&mut self) {
        if self.busy() {
            return;
        }
        self.forget_tag();
        self.connect = None;
        self.session = None;
        self.result = (String::new(), None);
        self.set(
            Check::Swd,
            Level::Pending,
            "Swap the tag, then press Attach.",
        );
        for c in [Check::Supply, Check::Tag, Check::TagState] {
            self.set(c, Level::Pending, "");
        }
        self.check_firmware();
    }

    /// The Tag state row's Stop: sends the monitor's stop and re-reads the
    /// state. A refusal is silent.
    pub(super) fn stop_tag(&mut self) {
        if self.attached() && self.tag.stop().is_ok() {
            self.read_status();
            self.check_tag_state();
        }
    }

    /// The Tag state row's Erase: asks the tag's own firmware to erase its
    /// log, from FINISHED or ABORTED (the UI confirms first), or to continue
    /// an erase already under way in SRESET, then re-reads the state. The erase runs on the tag; this returns as soon as
    /// it is accepted, and the poll shows SRESET until it ends. A refusal is
    /// silent.
    pub(super) fn erase_tag(&mut self) {
        let erasable = self.status.as_ref().is_some_and(|s| {
            matches!(
                TagState::try_from(s.state),
                Ok(TagState::Finished | TagState::Aborted | TagState::SReset)
            )
        });
        if self.attached() && erasable && self.tag.erase().is_ok() {
            self.read_status();
            self.check_tag_state();
        }
    }

    /// Sync: sets the tag's RTC to the host clock (qtprogram's
    /// `syncClock`), alerting if the tag refuses, then re-reads the offset.
    pub(super) fn sync_clock(&mut self) {
        if !self.attached() {
            return;
        }
        if self.tag.set_rtc().is_err() {
            self.alert("Sync Clock", "The tag did not accept the clock setting.");
        }
        self.read_status();
    }
}
