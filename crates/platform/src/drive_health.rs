// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a drive says about its own health, and what it keeps to itself.
//!
//! Two kinds of drive answer, in two different ways: a SATA disk (or one behind a USB bridge that
//! passes the call on) has a table of SMART attributes, an NVMe disk has a health log page. Both
//! are read on demand, by the system's own module (`windows::drive_health`), which hands the bytes
//! back here: this file only reads them, so a test can feed it a recorded answer from a drive that
//! reports everything, a drive that reports nothing, and one that lies in the way real drives do
//! (a raw value wider than the counter, a temperature of zero, an attribute that isn't there).
//!
//! Every fact is [`Option`] because a drive reports only what its maker chose to. A field that is
//! `None` is drawn as "not reported", never as zero: a drive that doesn't say how hot it runs isn't
//! a drive at 0 °C, and one that doesn't count its hours isn't a new one. What the drive does say
//! is kept as it says it; [`Health::verdict`] is the one place that decides whether a reading means
//! a healthy drive, one worth watching, or one on its way out.

/// Which of the two ways a drive answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthKind {
    /// A disk with a table of SMART attributes (SATA, and the USB bridges that pass it through).
    Ata,
    /// An NVMe disk, with a health log page.
    Nvme,
}

/// What a drive's own answers add up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing it reports is out of the ordinary.
    Good,
    /// It reports something that a drive usually only reports once it is wearing: worth watching,
    /// and worth copying off.
    Warning,
    /// It says outright that it has failed, or reports the kind of damage a drive doesn't recover
    /// from.
    Failing,
    /// It answered, but nothing in the answer says how it is: an attribute table with no
    /// reallocated, pending or uncorrectable sectors in it says only that much.
    Unknown,
}

/// Why a drive's health could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HealthError {
    /// The drive answered only to a process with administrator rights. Not a fault: what Windows
    /// asks of anything that reads a disk's own log.
    NeedsElevation,
    /// The drive, or the bridge in front of it, doesn't answer the call (a USB stick, a memory
    /// card, a drive in a RAID, an optical drive).
    NotSupported,
    /// The call was made and the drive said no, with the system's code for why.
    Failed(String),
    /// Windows asked the user for administrator rights and they said no, so nothing was read.
    /// Not the same as [`Self::NeedsElevation`]: there the question was never asked.
    Declined,
}

/// What a failed read is worth telling the user, from the system's own code: the raw message the
/// system gives is a sentence in its own language about an obscure code, and it reads as nonsense
/// inside a sentence of ours. A code nothing here knows is `Other`, and the page shows the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The drive is asleep, spun down, or not there any more.
    NotReady,
    /// The drive handed back data that did not check out: a bad sector, or a dying surface.
    BadSector,
    /// The drive stopped answering.
    NotResponding,
    /// The read itself failed on the way.
    Io,
    /// Anything else: the page shows the code.
    Other,
}

/// The kind of a failure from the system's error code (`ERROR_*`, the low 16 bits). Pure.
#[must_use]
pub const fn failure(code: u32) -> Failure {
    match code {
        21 | 1167 => Failure::NotReady, // ERROR_NOT_READY, ERROR_DEVICE_NOT_CONNECTED
        23 | 27 | 48 => Failure::BadSector, // ERROR_CRC, ERROR_CRC-ish, ERROR_DEVICE_IN_USE
        121 | 1460 => Failure::NotResponding, // ERROR_SEM_TIMEOUT, ERROR_TIMEOUT
        1117 | 29 | 30 | 31 => Failure::Io, // ERROR_IO_DEVICE, ERROR_WRITE_FAULT, ...
        _ => Failure::Other,
    }
}

/// A failure as the token the page reads back: the system's code, never its message. Pure.
#[must_use]
pub fn failure_token(code: u32) -> String {
    format!("code:{}", code & 0xFFFF)
}

/// The code a [`failure_token`] carries, or `None` for a string that is not one. Pure.
#[must_use]
pub fn failure_code(token: &str) -> Option<u32> {
    token.strip_prefix("code:")?.parse().ok()
}

impl HealthError {
    /// Whether the drive is worth asking again after the app was given administrator rights.
    #[must_use]
    pub const fn needs_elevation(&self) -> bool {
        matches!(self, Self::NeedsElevation)
    }
}

/// What a SATA drive's SMART attribute table says, in the terms Windows' own tools use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtaSmart {
    /// Attribute 5: sectors the drive set aside after failing to write the ones it was given.
    pub reallocated_sectors: Option<u64>,
    /// Attribute 9: hours powered on.
    pub power_on_hours: Option<u64>,
    /// Attribute 12: times powered on.
    pub power_cycles: Option<u64>,
    /// Attribute 197: sectors waiting to be written that the drive could not read.
    pub pending_sectors: Option<u64>,
    /// Attribute 198: sectors that failed and could not be put right.
    pub uncorrectable_sectors: Option<u64>,
    /// Attributes 194 (many drives) or 190 (others): degrees Celsius.
    pub temperature_c: Option<u8>,
    /// The drive's own health attribute, when it has one: id 231 (many SSDs), 233 (some), or 169
    /// (older Samsung disks), and whether it calls itself well.
    pub self_assessed: Option<bool>,
}

/// What an NVMe drive's health log page says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvmeHealth {
    /// The page's critical warning byte, as it is: one bit per kind of trouble.
    pub critical_warning: u8,
    /// Composite temperature, degrees Celsius (the page holds kelvin).
    pub temperature_c: Option<u8>,
    /// Spare blocks left, percent.
    pub available_spare: Option<u8>,
    /// How much of the drive's rated write life is gone, percent. 100 is the end of it.
    pub percentage_used: Option<u8>,
    /// Hours powered on.
    pub power_on_hours: Option<u64>,
    /// Times powered on.
    pub power_cycles: Option<u64>,
    /// Times the drive lost power without being told it would.
    pub unsafe_shutdowns: Option<u64>,
    /// Media and data integrity errors it counted.
    pub media_errors: Option<u64>,
}

/// What a drive said, as the drive page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// Which way the drive answers.
    pub kind: HealthKind,
    /// What it reports, or `None` for what it doesn't.
    pub ata: Option<AtaSmart>,
    /// What it reports through the NVMe health log, or `None` for what doesn't.
    pub nvme: Option<NvmeHealth>,
}

impl Health {
    /// A SATA drive's answer.
    #[must_use]
    pub const fn ata(smart: AtaSmart) -> Self {
        Self {
            kind: HealthKind::Ata,
            ata: Some(smart),
            nvme: None,
        }
    }

    /// An NVMe drive's answer.
    #[must_use]
    pub const fn nvme(health: NvmeHealth) -> Self {
        Self {
            kind: HealthKind::Nvme,
            ata: None,
            nvme: Some(health),
        }
    }

    /// What the answers add up to. Only what the drive said counts: nothing here turns a silence
    /// into a zero, and a drive that said nothing at all is [`Verdict::Unknown`] rather than well.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        match (self.ata, self.nvme) {
            (Some(smart), _) => smart.verdict(),
            (_, Some(nvme)) => nvme.verdict(),
            (None, None) => Verdict::Unknown,
        }
    }

    /// Whether the drive reported anything beyond which way it answers: a page of silence is the
    /// same as no page, for what the page shows.
    #[must_use]
    pub fn says_anything(&self) -> bool {
        match (self.ata, self.nvme) {
            (Some(smart), _) => smart != AtaSmart::default(),
            (_, Some(nvme)) => nvme != NvmeHealth::default(),
            (None, None) => false,
        }
    }
}

impl AtaSmart {
    /// Attributes a drive of this kind has, in the table the system hands over.
    const REALLOCATED: u8 = 5;
    const POWER_ON_HOURS: u8 = 9;
    const POWER_CYCLES: u8 = 12;
    const TEMPERATURE_OLDER: u8 = 190;
    const TEMPERATURE: u8 = 194;
    const PENDING: u8 = 197;
    const UNCORRECTABLE: u8 = 198;
    /// The ids some SSDs put their own health in.
    const HEALTH_IDS: [u8; 3] = [231, 233, 169];

    /// Reads the table SMART READ DATA returns: 512 bytes, the attributes from offset 2, each one
    /// 12 bytes (id, flags, value, worst, six bytes of raw, reserved), at most 30 of them.
    ///
    /// A raw value is six bytes but means different things to different makers: a counter uses the
    /// low four, and a temperature the low byte. Both are read that way here, which is what
    /// Windows' own tools and CrystalDiskInfo do; a maker that packs two readings into the six
    /// bytes (some do, for temperature and airflow) is read by its first, as those tools read it.
    #[must_use]
    pub fn read(table: &[u8]) -> Self {
        let mut smart = Self::default();
        // Each entry is 12 bytes from offset 2, and an id of 0 ends the table (the rest is
        // whatever the drive left there).
        for entry in table.get(2..362).unwrap_or_default().chunks_exact(12) {
            let id = entry[0];
            if id == 0 {
                break;
            }
            let raw = u32::from_le_bytes([entry[5], entry[6], entry[7], entry[8]]);
            let raw = u64::from(raw);
            match id {
                Self::REALLOCATED => smart.reallocated_sectors = Some(raw),
                Self::POWER_ON_HOURS => smart.power_on_hours = Some(raw),
                Self::POWER_CYCLES => smart.power_cycles = Some(raw),
                Self::TEMPERATURE | Self::TEMPERATURE_OLDER => {
                    // The low byte is the degrees; a second sensor or a minimum in the next bytes
                    // is not a temperature on its own.
                    if smart.temperature_c.is_none() {
                        smart.temperature_c = Some(entry[5]);
                    }
                }
                Self::PENDING => smart.pending_sectors = Some(raw),
                Self::UNCORRECTABLE => smart.uncorrectable_sectors = Some(raw),
                id if Self::HEALTH_IDS.contains(&id) => {
                    // The normalised value: 100 (or above) is what the drive calls well.
                    smart.self_assessed = Some(entry[3] >= 100);
                }
                _ => {}
            }
        }
        smart
    }

    /// What the attributes add up to: damage the drive can't undo is failing, damage it has
    /// already worked around is a warning, and an attribute table with neither says only that the
    /// drive answered.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.self_assessed == Some(false) {
            return Verdict::Failing;
        }
        if self.pending_sectors.unwrap_or(0) > 0 || self.uncorrectable_sectors.unwrap_or(0) > 0 {
            return Verdict::Failing;
        }
        if self.reallocated_sectors.unwrap_or(0) > 0 {
            return Verdict::Warning;
        }
        if self.self_assessed == Some(true) || self.reallocated_sectors.is_some() {
            return Verdict::Good;
        }
        Verdict::Unknown
    }
}

impl NvmeHealth {
    /// Reads the health information log page (NVMe 1.x, log id 02): the critical warning byte, then
    /// the composite temperature in kelvin, the spare, the wear, and the counters.
    ///
    /// The counters are 128-bit on the page and the drives that fill them don't come near the end
    /// of 64 bits, so they are read as 64; a counter at its maximum means "no answer" in this
    /// format, which is read as `None` rather than as a number that huge.
    #[must_use]
    pub fn read(page: &[u8]) -> Self {
        let byte = |at: usize| page.get(at).copied();
        let counter = |at: usize| -> Option<u64> {
            let bytes = page.get(at..at + 16)?;
            let low = u64::from_le_bytes(bytes[0..8].try_into().ok()?);
            let high = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
            // All ones: the page's way of saying it doesn't count this.
            (high != u64::MAX || low != u64::MAX).then_some(low)
        };
        let kelvin = |at: usize| -> Option<u8> {
            let raw = u16::from_le_bytes([page.get(at).copied()?, page.get(at + 1).copied()?]);
            // 0 K is the page's "no sensor here", not absolute zero.
            (raw > 273).then(|| u8::try_from(raw - 273).unwrap_or(u8::MAX))
        };
        let health = Self {
            critical_warning: byte(0).unwrap_or(0),
            temperature_c: kelvin(1),
            available_spare: byte(3),
            percentage_used: byte(5),
            power_cycles: counter(86),
            power_on_hours: counter(102),
            unsafe_shutdowns: counter(118),
            media_errors: counter(134),
        };
        // A buffer of zeros is a call that brought nothing back, not a drive at 0 spare and 0
        // wear: every NVMe drive reports a composite temperature, so a page without one that also
        // warns of nothing and counts nothing is a page that wasn't filled in.
        if health.is_blank() {
            return Self::default();
        }
        health
    }

    /// Whether the page said nothing at all, which is what a buffer of zeros reads as.
    fn is_blank(&self) -> bool {
        self.critical_warning == 0
            && self.temperature_c.is_none()
            && self.available_spare.unwrap_or(0) == 0
            && self.percentage_used.unwrap_or(0) == 0
            && self.power_cycles.unwrap_or(0) == 0
            && self.power_on_hours.unwrap_or(0) == 0
            && self.unsafe_shutdowns.unwrap_or(0) == 0
            && self.media_errors.unwrap_or(0) == 0
    }

    /// What the page adds up to. The warning byte is the drive saying what is wrong with it, bit by
    /// bit: spare below its own threshold, temperature out of range, a degraded or read-only
    /// volume, and a backup that isn't reliable. Any of those is the drive asking to be replaced.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        // Bit 0: available spare below threshold. Bit 1: temperature above or below its limits.
        // Bit 2: the drive's reliability is degraded. Bit 3: it has been put in read-only mode.
        // Bit 4: the volatile memory backup it needs is failing.
        const SERIOUS: u8 = 0b1_1111;
        if self.critical_warning & SERIOUS != 0 {
            return Verdict::Failing;
        }
        // The wear count is the drive's own estimate of how much of its write life is gone.
        if self.percentage_used.is_some_and(|used| used >= 90) {
            return Verdict::Warning;
        }
        if self.media_errors.is_some_and(|errors| errors > 0) {
            return Verdict::Warning;
        }
        if self.percentage_used.is_some()
            || self.power_on_hours.is_some()
            || self.available_spare.is_some()
        {
            return Verdict::Good;
        }
        Verdict::Unknown
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_system_code_is_turned_into_something_a_person_can_read() {
        use super::{Failure, failure};
        assert_eq!(failure(21), Failure::NotReady);
        assert_eq!(failure(23), Failure::BadSector);
        assert_eq!(failure(121), Failure::NotResponding);
        assert_eq!(failure(1117), Failure::Io);
        assert_eq!(failure(0xDEAD), Failure::Other);
    }

    #[test]
    fn the_token_carries_the_code_and_nothing_else() {
        use super::{failure_code, failure_token};
        let token = failure_token(0x1_0000 | 1117);
        assert_eq!(
            token, "code:1117",
            "the low 16 bits, as the system gives them"
        );
        assert_eq!(failure_code(&token), Some(1117));
        assert_eq!(failure_code("The device is not ready."), None, "no message");
        assert_eq!(failure_code("code:"), None);
    }

    use super::{AtaSmart, Health, HealthKind, NvmeHealth, Verdict};

    /// A SMART attribute table as a drive fills it: 12 bytes an attribute from offset 2, the raw
    /// value at bytes 5 to 10 of the entry.
    fn table(attributes: &[(u8, u8, u64)]) -> Vec<u8> {
        let mut table = vec![0u8; 512];
        table[0] = 0x00;
        table[1] = 0x01;
        for (n, (id, value, raw)) in attributes.iter().enumerate() {
            let at = 2 + n * 12;
            table[at] = *id;
            table[at + 3] = *value;
            table[at + 4] = 100;
            table[at + 5..at + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        }
        table
    }

    /// A drive that reports everything says everything, and the low four bytes of a raw value are
    /// the number.
    #[test]
    fn a_healthy_disk_is_read_whole() {
        let smart = AtaSmart::read(&table(&[
            (5, 100, 0),
            (9, 99, 12_345),
            (12, 99, 678),
            (194, 60, 34),
            (197, 100, 0),
            (198, 100, 0),
        ]));
        assert_eq!(smart.reallocated_sectors, Some(0));
        assert_eq!(smart.power_on_hours, Some(12_345));
        assert_eq!(smart.power_cycles, Some(678));
        assert_eq!(smart.temperature_c, Some(34));
        assert_eq!(smart.verdict(), Verdict::Good);
    }

    /// A drive that reports only some attributes says only that much: what it didn't report is
    /// nothing, not zero.
    #[test]
    fn a_quiet_disk_says_nothing_it_didnt_say() {
        let smart = AtaSmart::read(&table(&[(9, 99, 900)]));
        assert_eq!(smart.power_on_hours, Some(900));
        assert_eq!(smart.reallocated_sectors, None);
        assert_eq!(smart.pending_sectors, None);
        assert_eq!(smart.temperature_c, None);
        assert_eq!(smart.uncorrectable_sectors, None);
        // An hours count alone doesn't say how the drive is.
        assert_eq!(smart.verdict(), Verdict::Unknown);
    }

    /// An empty table, or one too short to hold an attribute, is a drive that said nothing rather
    /// than a drive at zero.
    #[test]
    fn an_empty_table_is_no_answer() {
        assert_eq!(AtaSmart::read(&[]), AtaSmart::default());
        assert_eq!(AtaSmart::read(&[0; 3]), AtaSmart::default());
        assert_eq!(AtaSmart::read(&[0; 512]), AtaSmart::default());
        assert_eq!(AtaSmart::default().verdict(), Verdict::Unknown);
    }

    /// Sectors the drive set aside are a warning, sectors it cannot read are failing, and a drive
    /// that calls itself unwell is failing whatever its counters say.
    #[test]
    fn damage_counts_where_it_is() {
        let reallocated = AtaSmart::read(&table(&[(5, 100, 8), (9, 99, 20_000)]));
        assert_eq!(reallocated.verdict(), Verdict::Warning);
        let pending = AtaSmart::read(&table(&[(5, 100, 0), (197, 100, 2)]));
        assert_eq!(pending.verdict(), Verdict::Failing);
        let uncorrectable = AtaSmart::read(&table(&[(198, 100, 1)]));
        assert_eq!(uncorrectable.verdict(), Verdict::Failing);
        // Attribute 231: the normalised value below 100 is the drive saying it is not well.
        let unwell = AtaSmart::read(&table(&[(231, 3, 0)]));
        assert_eq!(unwell.self_assessed, Some(false));
        assert_eq!(unwell.verdict(), Verdict::Failing);
        let well = AtaSmart::read(&table(&[(231, 100, 0)]));
        assert_eq!(well.verdict(), Verdict::Good);
    }

    /// An NVMe health page as the drive fills it: the counters are 128-bit.
    fn page(critical: u8, kelvin: u16, spare: u8, used: u8, hours: u64, media: u64) -> Vec<u8> {
        let mut page = vec![0u8; 512];
        page[0] = critical;
        page[1..3].copy_from_slice(&kelvin.to_le_bytes());
        page[3] = spare;
        page[4] = 10;
        page[5] = used;
        page[86..102].copy_from_slice(&u128::from(1_234_u64).to_le_bytes());
        page[102..118].copy_from_slice(&u128::from(hours).to_le_bytes());
        page[134..150].copy_from_slice(&u128::from(media).to_le_bytes());
        page
    }

    /// A healthy NVMe disk: the temperature comes out of kelvin, the counters are the numbers the
    /// page holds.
    #[test]
    fn a_healthy_nvme_disk_is_read_whole() {
        let health = NvmeHealth::read(&page(0, 273 + 41, 100, 3, 4_321, 0));
        assert_eq!(health.temperature_c, Some(41));
        assert_eq!(health.available_spare, Some(100));
        assert_eq!(health.percentage_used, Some(3));
        assert_eq!(health.power_on_hours, Some(4_321));
        assert_eq!(health.power_cycles, Some(1_234));
        assert_eq!(health.media_errors, Some(0));
        assert_eq!(health.verdict(), Verdict::Good);
    }

    /// A drive near the end of its write life, or one counting media errors, is a warning; one
    /// with a critical warning set is failing.
    #[test]
    fn wear_and_warnings_are_told_apart() {
        let worn = NvmeHealth::read(&page(0, 300, 20, 95, 1, 0));
        assert_eq!(worn.verdict(), Verdict::Warning);
        let errors = NvmeHealth::read(&page(0, 300, 100, 5, 1, 3));
        assert_eq!(errors.verdict(), Verdict::Warning);
        for bit in 0..5 {
            let warned = NvmeHealth::read(&page(1 << bit, 300, 100, 5, 1, 0));
            assert_eq!(warned.verdict(), Verdict::Failing, "warning bit {bit}");
        }
    }

    /// A page that says nothing is no answer, and a temperature of zero kelvin is the page's "no
    /// sensor", not absolute zero.
    #[test]
    fn a_silent_page_is_no_answer() {
        assert_eq!(NvmeHealth::read(&[]), NvmeHealth::default());
        assert_eq!(NvmeHealth::read(&[0; 512]).temperature_c, None);
        assert_eq!(NvmeHealth::read(&[0; 512]).verdict(), Verdict::Unknown);
        // A counter the page fills with ones is one it doesn't count.
        let mut uncounted = page(0, 300, 100, 5, 1, 0);
        uncounted[102..118].fill(0xFF);
        assert_eq!(NvmeHealth::read(&uncounted).power_on_hours, None);
    }

    /// The drive page asks which way the drive answers, and gets the facts of that one only.
    #[test]
    fn a_drive_answers_one_way() {
        let ata = Health::ata(AtaSmart::read(&table(&[(5, 100, 0)])));
        assert_eq!(ata.kind, HealthKind::Ata);
        assert!(ata.nvme.is_none());
        assert!(ata.says_anything());
        let nvme = Health::nvme(NvmeHealth::read(&page(0, 300, 100, 1, 1, 0)));
        assert_eq!(nvme.kind, HealthKind::Nvme);
        assert!(nvme.ata.is_none());
        assert_eq!(nvme.verdict(), Verdict::Good);
    }
}
