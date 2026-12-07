//! The STM32L4 transport: the DebugMonitor exception and the DCRDR mailbox.
//!
//! The host writes a command word into DCRDR and pends DebugMon through
//! DEMCR; the handler runs it and clears MON_REQ when its result is back in
//! DCRDR. VC_CORERESET doubles as the "host attached" flag the firmware
//! reads, and halts the core at the reset vector after a reset.
//!
//! Port of the L4 half of `TagMonitor::Call` and of `TagMonitor::AttachL4`.
//! The DebugMonitor exception runs the command in the firmware's own
//! context without halting the core, which is why the tag keeps running
//! (and keeps its timers) during a session. DCRDR is a single word shared
//! by request and reply, so only one call may be in flight; a call refuses
//! to start while MON_PEND or MON_REQ is still set.
//!
//! Because VC_CORERESET stays set for the whole session, any reset of the
//! tag while attached (watchdog, brown-out, a firmware fault handler)
//! leaves the core halted at the reset vector. The timeout report detects
//! that case, releases the core and drops the session.

use std::thread::sleep;

use log::{debug, error, log, warn};

use super::abi::{DEBUGVERSION_MAILBOX, command_word, info, op, operation_name, protocol};
use super::cortex_m::*;
use super::{
    STM32L4_DBGMCU_CR, STM32L4_DBGMCU_CR_DBG_SLEEP, STM32L4_DBGMCU_IDCODE, STM32L4_RCC_AHB1ENR,
    STM32L4_RCC_AHB1ENR_DMA1EN, TagMonitor, TargetFamily, ms,
};

// The flash empty check is an STM32L4 feature. On the STM32U3 FLASH_SR is at
// offset 0x20, so this address is FLASH_OPTKEYR there; gate on the device ID.
/// DEV_ID field of DBGMCU_IDCODE.
const L4_DBGMCU_DEV_ID_MASK: u32 = 0x0000_0FFF;
/// DEV_ID of the STM32L43x/L44x, the only L4 parts the tags use.
const L4_DEV_ID_L43X: u32 = 0x435;
/// STM32L4 FLASH_SR (RM0394 3.7.5).
const L4_FLASH_SR: u32 = 0x4002_2010;
/// FLASH_SR.PEMPTY: the main flash was empty when last evaluated, so with
/// BOOT0 low (nSWBOOT0 = 1) the part boots the ROM bootloader.
const L4_FLASH_SR_PEMPTY: u32 = 1 << 17;

impl TagMonitor {
    /// Waits until no monitor request is pending on an STM32L4 tag (DEMCR
    /// MON_REQ and MON_PEND both clear), so the call buffer may be written.
    ///
    /// The tag decodes a request from its buffer only when its main thread
    /// reaches a cooperative point, which a self-test or an RTC set can delay
    /// by a second or more. A call that failed part way (the request-setting
    /// write reached the tag, but the base reported 0x81) leaves that request
    /// pending; writing the next request into the buffer then would overwrite
    /// the one the tag is about to decode, under its old length. Port of
    /// `TagMonitor::WaitL4MonitorIdle`.
    ///
    /// Returns `false`, with an error logged, when a request is still
    /// pending after `timeout_ms`, or at once when the probe has gone (see
    /// [`LinkAdapt::is_attached`](crate::LinkAdapt::is_attached)); any other
    /// failed DEMCR read is retried within the timeout. Blocks for up to
    /// `timeout_ms`.
    pub(super) fn wait_l4_idle(&mut self, timeout_ms: u32) -> bool {
        let mut last = None;
        for i in 0..=timeout_ms {
            last = self.link.read_debug32(DEMCR);
            if let Some(demcr) = last
                && demcr & (MON_PEND | MON_REQ) == 0
            {
                if i > 0 {
                    debug!("previous monitor request finished after {i} ms");
                }
                return true;
            }
            if !self.is_attached() {
                error!("probe lost while waiting for the previous monitor request");
                return false;
            }
            sleep(ms(1));
        }
        match last {
            Some(demcr) => error!(
                "previous monitor request still pending after {timeout_ms} ms demcr=0x{demcr:x}; \
                 not overwriting its buffer"
            ),
            None => error!("could not read DEMCR for {timeout_ms} ms before a monitor request"),
        }
        false
    }

    /// [`call`](Self::call) over the STM32L4 DebugMonitor/DCRDR transport.
    ///
    /// [`op::MONITORSTOP`] returns 1 without waiting for the firmware to
    /// answer, because the tag may drop into low power as soon as it has seen
    /// the request. Returns `None`, with the reason logged, if not attached,
    /// the monitor is busy, the link fails or the firmware does not answer in
    /// time (500 ms for result reads; 2.5 s per call, or 65 s for a protobuf
    /// call on L4).
    ///
    /// The limits are poll counts (one DEMCR read and a 1 ms sleep each), so
    /// wall time is longer than the nominal figure; the 65000-poll protobuf
    /// limit is about 120 s in practice, sized for the slowest firmware
    /// requests. Failed DEMCR reads during the wait are not
    /// fatal (the link rate-limits their logging) and use up polls like any
    /// other, unless the probe has gone (`LIBUSB_ERROR_NO_DEVICE`, which
    /// closes it): then the call returns `None` at once, without the timeout
    /// report. On a timeout [`report_l4_timeout`](Self::report_l4_timeout)
    /// runs, which can halt and resume the core or drop the session.
    ///
    /// Side effects: writes DCRDR and DEMCR (setting MON_EN, MON_PEND,
    /// MON_REQ and VC_CORERESET), which runs the firmware's DebugMon
    /// handler.
    pub(super) fn call_l4(&mut self, operation: u8, operand: i32) -> Option<u32> {
        // Result-read limit: a poll count (one DCRDR read and a 1 ms sleep
        // each), so the `_MS` name is a nominal lower bound, as in the C++.
        const MONITOR_RESULT_TIMEOUT_MS: u32 = 500;
        // Wait after sending MONITORSTOP, in milliseconds (a real sleep).
        const MONITORSTOP_POST_MS: u64 = 5;
        // Limit for any call but PROTOBUF: a poll count (one DEMCR read
        // and a 1 ms sleep each), not milliseconds.
        const MONITOR_FAST_CALL_TIMEOUT_MS: u32 = 2500;
        // Limit for a PROTOBUF call: a poll count, not milliseconds; each
        // poll is a USB round trip plus a 1 ms sleep, so 65000 polls take
        // about 120 s in practice. The name follows the C++.
        const MONITOR_PROTOBUF_CALL_TIMEOUT_MS: u32 = 65000;
        let call_timeout_ms = if operation == op::PROTOBUF {
            MONITOR_PROTOBUF_CALL_TIMEOUT_MS
        } else {
            MONITOR_FAST_CALL_TIMEOUT_MS
        };
        let name = operation_name(operation);

        if !self.is_attached() {
            log!(self.failure_log_level(), "monitor not attached");
            return None;
        }

        // VC_CORERESET is the attachment flag the embedded app reads; it also
        // halts the core at the reset vector after a reset.
        let Some(mut demcr) = self.link.read_debug32(DEMCR) else {
            log!(self.failure_log_level(), "read reg failed");
            return None;
        };

        // DCRDR is both the request and the response mailbox: do not write a
        // new request until the previous DebugMon transaction is idle.
        if demcr & (MON_PEND | MON_REQ) != 0 {
            log!(
                self.failure_log_level(),
                "monitor pending bit already set op={name}(0x{operation:x}) operand={operand} \
                 demcr=0x{demcr:x}"
            );
            return None;
        }

        if !self
            .link
            .write_debug32(DCRDR, command_word(operation, operand))
            || !self
                .link
                .write_debug32(DEMCR, demcr | MON_EN | MON_PEND | MON_REQ | VC_CORERESET)
        {
            log!(self.failure_log_level(), "write reg failed");
            return None;
        }

        if operation == op::MONITORSTOP {
            // Detach lets the target drop into terminal low power as soon as
            // the handler has seen the request; waiting for a reply could turn
            // a successful detach into a USB/SWD timeout.
            sleep(ms(MONITORSTOP_POST_MS));
            return Some(1);
        }

        // Wait for the handler to clear MON_REQ.
        let mut answered = false;
        for _ in 0..call_timeout_ms {
            match self.link.read_debug32(DEMCR) {
                // The probe has gone (unplugged): nothing can answer, and
                // the timeout report could read nothing either.
                None if !self.is_attached() => {
                    log!(
                        self.failure_log_level(),
                        "probe lost during monitor call op={name}(0x{operation:x})"
                    );
                    return None;
                }
                // read_debug32 logs the failure; keep polling.
                None => {}
                Some(d) => {
                    demcr = d;
                    if d & MON_REQ == 0 {
                        answered = true;
                        break;
                    }
                }
            }
            sleep(ms(1));
        }

        if !answered {
            self.report_l4_timeout(operation, operand, demcr);
            return None;
        }

        for _ in 0..MONITOR_RESULT_TIMEOUT_MS {
            if let Some(result) = self.link.read_debug32(DCRDR) {
                return Some(result);
            }
            if !self.is_attached() {
                log!(
                    self.failure_log_level(),
                    "probe lost reading monitor result op={name}(0x{operation:x})"
                );
                return None;
            }
            sleep(ms(1));
        }
        log!(
            self.failure_log_level(),
            "monitor result read timed out op={name}(0x{operation:x}) operand={operand} \
             demcr=0x{demcr:x}"
        );
        None
    }

    /// Logs the target's state after an L4 call timed out, and recovers what
    /// it can: a core caught at the reset vector is released and the session
    /// dropped; a core halted only by the diagnostics is resumed.
    ///
    /// Reads DHCSR, DCRDR, RCC_CSR and the SCB fault and priority registers,
    /// then halts the core (see
    /// [`halt_for_diagnostics`](Self::halt_for_diagnostics)) for its
    /// registers and both stacked exception frames, and logs everything as
    /// one ERROR line in the C++ format (DEBUG while the link expects
    /// failures, as on the first attach call, which is retried). A reset-vector catch is recognised
    /// by S_HALT and S_RESET_ST with no active exception and no fault; in
    /// that case the probe is also closed, so the caller's next request
    /// fails until it attaches again. A PC in system memory (0x1FFFxxxx)
    /// is reported as the ROM bootloader, with FLASH_SR, because that
    /// usually means PEMPTY is set and reflashing will not fix it.
    fn report_l4_timeout(&mut self, operation: u8, operand: i32, demcr: u32) {
        let dhcsr = self.debug_or_zero(DHCSR);
        let dcrdr = self.debug_or_zero(DCRDR);
        let (rcc_csr_addr, rcc_csr, rcc_csr_ok) = self.read_target_rcc_csr();
        let icsr = self.debug_or_zero(SCB_ICSR);
        let aircr = self.debug_or_zero(SCB_AIRCR);
        let scr = self.debug_or_zero(SCB_SCR);
        let shpr1 = self.debug_or_zero(SCB_SHPR1);
        let shpr2 = self.debug_or_zero(SCB_SHPR2);
        let shpr3 = self.debug_or_zero(SCB_SHPR3);
        let shcsr = self.debug_or_zero(SCB_SHCSR);
        let vectactive = icsr & 0x1ff;
        let rettobase = (icsr >> 11) & 1;
        let vectpending = (icsr >> 12) & 0x1ff;
        let isrpending = (icsr >> 22) & 1;
        let cfsr = self.debug_or_zero(SCB_CFSR);
        let hfsr = self.debug_or_zero(SCB_HFSR);
        let dfsr = self.debug_or_zero(SCB_DFSR);
        let mmfar = self.debug_or_zero(SCB_MMFAR);
        let bfar = self.debug_or_zero(SCB_BFAR);
        let afsr = self.debug_or_zero(SCB_AFSR);

        let probe = self.halt_for_diagnostics(dhcsr);
        let (msp_frame, psp_frame) = if probe.halted_dhcsr & S_HALT != 0 {
            (self.read_frame(probe.msp), self.read_frame(probe.psp))
        } else {
            (None, None)
        };
        let frame = |f: Option<[u32; 8]>| {
            let w = f.unwrap_or_default();
            format!(
                "ok={} lr=0x{:x} pc=0x{:x} xpsr=0x{:x}",
                u8::from(f.is_some()),
                w[5],
                w[6],
                w[7]
            )
        };

        log!(
            self.failure_log_level(),
            "monitor call timed out op={}(0x{operation:x}) operand={operand} target={} \
             idcode=0x{:x} demcr=0x{demcr:x} dhcsr=0x{dhcsr:x} dcrdr=0x{dcrdr:x} \
             rcc_csr_addr=0x{rcc_csr_addr:x} rcc_csr=0x{rcc_csr:x} rcc_csr_ok={} \
             icsr=0x{icsr:x} active={vectactive} pending={vectpending} isrpending={isrpending} \
             rettobase={rettobase} shcsr=0x{shcsr:x} shpr1=0x{shpr1:x} shpr2=0x{shpr2:x} \
             shpr3=0x{shpr3:x} aircr=0x{aircr:x} scr=0x{scr:x} halt_dhcsr=0x{:x} sp=0x{:x} \
             lr=0x{:x} pc=0x{:x} xpsr=0x{:x} msp=0x{:x} psp=0x{:x} special=0x{:x} \
             msp_frame {} psp_frame {} cfsr=0x{cfsr:x} hfsr=0x{hfsr:x} dfsr=0x{dfsr:x} \
             mmfar=0x{mmfar:x} bfar=0x{bfar:x} afsr=0x{afsr:x}",
            operation_name(operation),
            self.target_family,
            self.target_idcode,
            u8::from(rcc_csr_ok),
            probe.halted_dhcsr,
            probe.sp,
            probe.lr,
            probe.pc,
            probe.xpsr,
            probe.msp,
            probe.psp,
            probe.special,
            frame(msp_frame),
            frame(psp_frame),
        );

        let reset_vector_catch = dhcsr & (S_HALT | S_RESET_ST) == (S_HALT | S_RESET_ST)
            && vectactive == 0
            && cfsr == 0
            && hfsr == 0;

        if reset_vector_catch {
            // The target reset during the session: the firmware's monitor
            // state is gone, and further PROTOBUF calls would only re-pend
            // DebugMon at Reset_Handler. Clear vector catch, resume, and drop
            // the host session; the next operation must attach again.
            let resume_demcr = (demcr | MON_EN) & !MON_REQ & !MON_PEND & !VC_CORERESET;
            if self.link.write_debug32(DEMCR, resume_demcr)
                && self.link.write_debug32(DHCSR, DBGKEY | C_DEBUGEN)
            {
                let mut resume_dhcsr = 0;
                for _ in 0..20 {
                    if let Some(d) = self.link.read_debug32(DHCSR) {
                        resume_dhcsr = d;
                        if d & S_HALT == 0 {
                            break;
                        }
                    }
                    sleep(ms(1));
                }
                let outcome = if resume_dhcsr & S_HALT == 0 {
                    "cleared vector catch and released reset handler"
                } else {
                    "target still halted after release"
                };
                log!(
                    self.failure_log_level(),
                    "monitor caught target reset; {outcome} pc=0x{:x} target={} \
                     rcc_csr_addr=0x{rcc_csr_addr:x} rcc_csr=0x{rcc_csr:x} dhcsr=0x{resume_dhcsr:x}",
                    probe.pc,
                    self.target_family
                );
            } else {
                log!(
                    self.failure_log_level(),
                    "monitor caught target reset but failed to resume target"
                );
            }
            // A reset into system memory is the ROM bootloader. On the L4 that
            // happens with BOOT0 low when FLASH_SR.PEMPTY is set; it is latched
            // at power-on or option-byte load, so it survives reflashing.
            if self.target_family == TargetFamily::Stm32L4 && probe.pc & 0xFFFF_0000 == 0x1FFF_0000
            {
                let flash_sr = self.link.read_debug32(L4_FLASH_SR);
                log!(
                    self.failure_log_level(),
                    "target is running the ROM bootloader (pc=0x{:x}), not the firmware; \
                     FLASH_SR={}{}. If PEMPTY (bit 17) is set, power-cycle the tag or reload \
                     its option bytes",
                    probe.pc,
                    flash_sr.map_or("unreadable".into(), |v| format!("0x{v:x}")),
                    if flash_sr.is_some_and(|v| v & L4_FLASH_SR_PEMPTY != 0) {
                        " (PEMPTY set)"
                    } else {
                        ""
                    }
                );
            }
            self.clear_all();
            self.link.detach();
        } else if HALT_ON_MONITOR_TIMEOUT
            && !LEAVE_HALTED_ON_MONITOR_TIMEOUT
            && probe.halted_by_probe
            && probe.halted_dhcsr & S_HALT != 0
        {
            let resume_demcr = (demcr | MON_EN | VC_CORERESET) & !MON_REQ & !MON_PEND;
            if self.link.write_debug32(DEMCR, resume_demcr)
                && self.link.write_debug32(DHCSR, DBGKEY | C_DEBUGEN)
            {
                log!(
                    self.failure_log_level(),
                    "monitor timeout diagnostics halted target; cleared pending request and resumed core"
                );
            } else {
                log!(
                    self.failure_log_level(),
                    "monitor timeout diagnostics halted target but failed to resume it"
                );
            }
        }
    }

    /// Arms vector catch and the monitor, then releases reset so the L4
    /// firmware boots seeing the host attached.
    ///
    /// Expects nRST to be held low on entry (by the link's attach or the
    /// retry path). Writes DHCSR (C_DEBUGEN) and DEMCR (MON_EN and
    /// VC_CORERESET, with any stale request cleared), releases nRST, waits
    /// 50 ms, clears a stale C_MASKINTS, and resumes the core from the
    /// reset-vector halt. `phase` names the attempt in log messages. Returns
    /// false, with the reason logged, if any debug write or the reset
    /// release fails; a failed resume is only warned about.
    fn reset_into_monitor(&mut self, phase: &str) -> bool {
        let Some(setup_demcr) = self.link.read_debug32(DEMCR) else {
            error!("Monitor attach failed: {phase} DEMCR read failed");
            return false;
        };
        // Standby can power-cycle the core debug block, so program vector
        // catch immediately before releasing reset; the firmware then sees
        // the host before it can return to terminal standby.
        if !(self.link.write_debug32(DHCSR, DBGKEY | C_DEBUGEN)
            && self.link.write_debug32(
                DEMCR,
                (setup_demcr | MON_EN | VC_CORERESET) & !MON_REQ & !MON_PEND,
            ))
        {
            error!("Monitor attach failed: {phase} debug setup failed");
            return false;
        }
        if !self.link.assert_reset(true) {
            error!("Monitor attach failed: {phase} reset release failed");
            return false;
        }
        sleep(ms(50));
        self.clear_stale_mask_ints();
        if !self.link.write_debug32(DHCSR, DBGKEY | C_DEBUGEN) {
            warn!("Monitor attach warning: {phase} halt release failed");
        }
        true
    }

    /// Starts a session on an STM32L4 (or unidentified) target. On failure
    /// the probe is closed.
    ///
    /// Port of `TagMonitor::AttachL4`. Also used when the family could not
    /// be identified, as the C++ does.
    pub(super) fn attach_l4(&mut self) -> bool {
        if self.attach_l4_steps() {
            return true;
        }
        self.link.detach();
        false
    }

    /// The L4 attach sequence proper; the caller closes the probe on
    /// failure.
    ///
    /// Resets into the monitor and checks FLASH_SR.PEMPTY. When it is set
    /// and the first flash word is erased, the board is blank: it logs one
    /// error, sets [`TagMonitor::found_no_firmware`] and returns false
    /// without trying the monitor. When it is set over a present image, it
    /// reports that the part may boot the ROM bootloader and carries on.
    /// It then reads the monitor version. If that first
    /// call fails it pulses nRST, resets into the monitor again and retries
    /// once, so one missed first request (the C++ logs the same warning)
    /// does not fail the attach. The first attempt's link and call failures
    /// are logged at DEBUG, leaving the retry warning as the record of it;
    /// a failed retry is logged at ERROR as usual.
    /// An image reporting [`DEBUGVERSION_MAILBOX`] or later is asked
    /// which transport it uses; a mailbox image continues in
    /// [`attach_l4_mailbox`](Self::attach_l4_mailbox). Otherwise it reads the
    /// call-buffer address, the SHA string and the call-buffer size
    /// (rejecting one larger than the host buffer) and sends MONITORSTART,
    /// which must return non-zero. Each failure is
    /// logged and returns false.
    fn attach_l4_steps(&mut self) -> bool {
        if !self.reset_into_monitor("initial") {
            return false;
        }

        // With nSWBOOT0 = 1 and BOOT0 low, a set FLASH_SR.PEMPTY sends every
        // reset to the ROM bootloader, so no monitor will answer. Hardware
        // evaluates it only at power-on or option-byte load (RM0394 2.6);
        // `flash_release.py` clears it after programming, so this reports a
        // tag erased by some other route. Gated on the device ID because the
        // address is FLASH_SR only on an L4.
        if self
            .link
            .read_debug32(STM32L4_DBGMCU_IDCODE)
            .is_some_and(|id| id & L4_DBGMCU_DEV_ID_MASK == L4_DEV_ID_L43X)
            && let Some(flash_sr) = self.link.read_debug32(L4_FLASH_SR)
            && flash_sr & L4_FLASH_SR_PEMPTY != 0
        {
            // An erased initial stack pointer means there is no image at
            // all: a blank board. No monitor can answer, so stop here rather
            // than time out on every call; the caller learns why from
            // `found_no_firmware`. With an image present, PEMPTY may be
            // stale, so carry on and let the calls decide.
            if self.flash_is_blank() {
                error!(
                    "This tag's flash is empty (FLASH_SR.PEMPTY set, FLASH_SR=0x{flash_sr:x}): \
                     a blank board, which runs no firmware until it is programmed"
                );
                self.no_firmware = true;
                return false;
            }
            error!(
                "FLASH_SR.PEMPTY is set (FLASH_SR=0x{flash_sr:x}): the tag boots the ROM \
                         bootloader, not the firmware. Power-cycle the tag, or reload its option \
                         bytes"
            );
        }

        // The first call can miss (a failed SWD access as the firmware
        // boots); the retry below covers that, so its failure is reported
        // at DEBUG and only a failed retry is an error.
        self.link.expect_failures(true);
        let first = self.call(op::TAG_MONITORINFO, info::MONITORVERSION);
        self.link.expect_failures(false);
        self.version = match first {
            Some(version) => version,
            None => {
                warn!("L4 monitor version read failed; retrying attach after reset pulse");
                if !self.link.assert_reset(false) {
                    error!("Monitor attach failed: retry reset assert failed");
                    return false;
                }
                sleep(ms(20));
                let retried = if self.reset_into_monitor("retry") {
                    self.call(op::TAG_MONITORINFO, info::MONITORVERSION)
                } else {
                    None
                };
                let Some(version) = retried else {
                    error!("couldn't fetch monitor version information");
                    return false;
                };
                version
            }
        };
        debug!("Monitor Version 0x{:x}", self.version);

        // From DEBUGVERSION_MAILBOX an image says which transport carries its
        // protobuf requests; a mailbox image starts its session over the
        // shared block instead of MONITORSTART.
        if self.version >= DEBUGVERSION_MAILBOX {
            match self.call(op::TAG_MONITORINFO, info::MONITORPROTOCOL) {
                Some(protocol::MAILBOX) => return self.attach_l4_mailbox(),
                Some(protocol::DEBUGMON) => {}
                Some(other) => {
                    error!("L4 monitor reports unknown protocol {other}");
                    return false;
                }
                None => {
                    error!("couldn't fetch the L4 monitor protocol");
                    return false;
                }
            }
        }

        let Some(call_buf) = self.call(op::TAG_MONITORINFO, info::MONITORBUF) else {
            error!("couldn't fetch monitor buffer location");
            return false;
        };
        self.call_buf = call_buf;

        let Some(sha_addr) = self.call(op::TAG_MONITORINFO, info::TAGSHASTR) else {
            error!("Couldn't find the address of the sha string");
            return false;
        };
        let mut sha = [0u8; 48];
        if !self.link.read_mem32(sha_addr, &mut sha) {
            error!("read_mem failed");
            return false;
        }
        self.sha_str = sha;
        debug!("Tag Hash String 0x{sha_addr:x}, {}", self.git_sha_string());

        let Some(size) = self.call(op::TAG_MONITORINFO, info::MONITORBUFSIZE) else {
            error!("couldn't fetch monitor buffer length");
            return false;
        };
        self.maxpacket = size as usize;
        // A real monitor's buffer is a few KB, so a size past the host's
        // buffer means the reads are not coming from a tag: most often there
        // is no tag on this base.
        if self.maxpacket > self.rpcbuf.len() {
            error!(
                "RPC buffer is too small: the tag reports a {}-byte monitor buffer, \
                 more than the host's {}; implausible, so the reads are likely junk. \
                 Is a tag connected to this base?",
                self.maxpacket,
                self.rpcbuf.len()
            );
            return false;
        }

        if !matches!(self.call(op::MONITORSTART, 0), Some(s) if s != 0) {
            error!("Monitor Start failed");
            return false;
        }
        self.keep_debug_in_sleep();
        self.keep_bus_matrix_in_sleep();
        true
    }

    /// Starts a mailbox session on an STM32L4 image that reported
    /// [`protocol::MAILBOX`].
    ///
    /// The firmware has booted under the attach and holds itself awake in
    /// its attach grace. Sets DBG_SLEEP and DMA1's clock first, so that the
    /// tag sleeping cannot drop the request ([`keep_bus_matrix_in_sleep`](Self::keep_bus_matrix_in_sleep)),
    /// then posts the session request and waits for the firmware to accept
    /// it ([`await_mailbox_session`](Self::await_mailbox_session), reposting
    /// the request while it waits). Calls then use the mailbox; the
    /// DebugMonitor answers only TAG_MONITORINFO from here on. Returns false,
    /// logged, if the request cannot be written or is not accepted.
    fn attach_l4_mailbox(&mut self) -> bool {
        self.keep_debug_in_sleep();
        self.keep_bus_matrix_in_sleep();
        if !self.post_mailbox_request() {
            return false;
        }
        self.await_mailbox_session(true)
    }

    /// Sets DBGMCU_CR.DBG_SLEEP for the session.
    ///
    /// With it clear, Sleep mode (the tag's RTOS idle WFI) stops HCLK, and
    /// every debug access waits until the tag wakes: each wait in the tag
    /// (an I2C transfer, a test delay, a flash poll) then outlasts the base's
    /// SWD WAIT retries and comes back as STLINK_DEBUG_ERR_FAULT (0x81) in
    /// bursts (TODO.md, Embedded > Bases, 2026-10-27). Set only after
    /// MONITORSTART: until the session is open, the tag's own Stop path
    /// clears the register, and it clears it again when the session ends, so
    /// resting current is unaffected. A failure is logged and the attach
    /// goes on, slower to answer while the tag waits.
    fn keep_debug_in_sleep(&mut self) {
        let cr = self.link.read_debug32(STM32L4_DBGMCU_CR);
        if cr.is_some_and(|v| v & STM32L4_DBGMCU_CR_DBG_SLEEP != 0) {
            return;
        }
        let value = cr.unwrap_or(0) | STM32L4_DBGMCU_CR_DBG_SLEEP;
        if !self.link.write_debug32(STM32L4_DBGMCU_CR, value) {
            warn!("could not set DBGMCU_CR.DBG_SLEEP; debug accesses wait while the tag idles");
        }
    }

    /// Turns on DMA1's clock for the session, so the bus matrix stays
    /// clocked while the tag sleeps.
    ///
    /// DBG_SLEEP keeps the core's clock in Sleep, but with the CPU the only
    /// enabled bus master the matrix still stops: every debug access beyond
    /// the core's private bus (flash, SRAM, peripherals) then reads zero
    /// with an OK status and every write is dropped, so a request written
    /// while a self-test sleeps is lost and the tag answers NANOPB. Enabling
    /// a DMA clock keeps the matrix running (`DMA1SMEN` is set from reset).
    /// Found on UIUCTag, which enables no DMA, 2026-11-02
    /// (TODO.md, Embedded > Tags > UIUCTag).
    ///
    /// Set only when clear, and recorded, so that
    /// [`release_l4_dma_clock`](Self::release_l4_dma_clock) clears only what
    /// the host set. The firmware's own DMA use, the AT25 CompassTag block
    /// transfers, frees the clock when its last stream is released, which
    /// can end the protection mid-session; that path keeps the clock on
    /// while it is busy. A failure is logged and the attach goes on.
    pub(super) fn keep_bus_matrix_in_sleep(&mut self) {
        let Some(enr) = self.read_word(STM32L4_RCC_AHB1ENR) else {
            warn!("could not read RCC_AHB1ENR; requests may be lost while the tag sleeps");
            return;
        };
        if enr & STM32L4_RCC_AHB1ENR_DMA1EN != 0 {
            return;
        }
        if self.write_word(STM32L4_RCC_AHB1ENR, enr | STM32L4_RCC_AHB1ENR_DMA1EN) {
            self.l4_dma_clock_set = true;
        } else {
            warn!("could not set RCC_AHB1ENR.DMA1EN; requests may be lost while the tag sleeps");
        }
    }

    /// Clears DMA1's clock if this session set it, and forgets that it did.
    ///
    /// Called before MONITORSTOP, while the tag is still in its session
    /// loop, so the read-modify-write cannot race a firmware change to the
    /// register. Does nothing on other families or when the host did not
    /// set the bit. A failed write is logged; the clock then stays on until
    /// the tag next resets or enters Standby.
    pub(super) fn release_l4_dma_clock(&mut self) {
        if !std::mem::take(&mut self.l4_dma_clock_set) {
            return;
        }
        let cleared = self.read_word(STM32L4_RCC_AHB1ENR).is_some_and(|enr| {
            self.write_word(STM32L4_RCC_AHB1ENR, enr & !STM32L4_RCC_AHB1ENR_DMA1EN)
        });
        if !cleared {
            warn!("could not clear RCC_AHB1ENR.DMA1EN; it stays on until the tag resets");
        }
    }
}
