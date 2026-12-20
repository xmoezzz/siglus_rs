//! Read-only queries for RealLive 2005, v10002. 4BC550 writes the
//! SYSTEMTIME, title and two length-prefixed blocks. 4BBF80 checks the
//! profile and caption. 445D50 queries saved variables without resuming.
//! No native slot is rewritten as RLRSSAV1.
use super::{LocalMemory, Machine, SaveHeader, SlotExtra, Surface};
use crate::{
    compression::{unpack_resource, word},
    nls::Nls,
};
use anyhow::{Context, Result, ensure};

const HEADER: usize = 568;
const BODY: usize = 1_100_152;
const SCRIPT: usize = 0xf5fbd8 - 0xf49a50;
const LINE: usize = 0xf64718 - 0xf49a50;
const LOCAL: usize = 4724;
const NAMES: usize = 52724;
const STRINGS: usize = 76119;

fn cstr(src: &[u8]) -> &[u8] {
    src.split(|&b| b == 0).next().unwrap_or_default()
}

pub(super) struct Slot<'a> {
    raw: &'a [u8],
    body: &'a [u8],
    nls: Nls,
}
impl<'a> Slot<'a> {
    pub(super) fn parse(machine: &Machine, raw: &'a [u8]) -> Result<Self> {
        ensure!(
            raw.len() >= HEADER
                && word(raw, 0)? == HEADER
                && word(raw, 4)? == 10002
                && word(raw, 560)? == BODY,
            "unsupported RealLive save profile"
        );
        let nls = machine.nls();
        let caption = machine.gameexe.str("CAPTION").unwrap_or("");
        ensure!(
            nls.decode(cstr(&raw[24..152])) == caption,
            "RealLive save belongs to a different game"
        );
        let start = word(raw, 556)?;
        ensure!(
            word(raw, 536)? == HEADER && start.checked_sub(HEADER) == Some(word(raw, 552)?),
            "invalid RealLive thumbnail span"
        );
        let body = raw.get(start..).context("invalid RealLive body offset")?;
        ensure!(
            word(raw, 564)? == body.len() && word(body, 0)? == body.len() && word(body, 4)? == BODY,
            "invalid RealLive snapshot size"
        );
        Ok(Self { raw, body, nls })
    }

    pub(super) fn header(&self) -> Result<SaveHeader> {
        let time = |i: usize| {
            i32::from(u16::from_le_bytes([
                self.raw[8 + i * 2],
                self.raw[9 + i * 2],
            ]))
        };
        let data = unpack_resource(self.body, BODY)?;
        Ok(SaveHeader {
            title: self.nls.decode(cstr(&self.raw[152..280])),
            date: [
                time(0),
                time(1),
                time(3),
                time(2),
                time(4),
                time(5),
                time(6),
                time(7),
            ],
            scene: word(&data, SCRIPT)? as i32,
            line: word(&data, LINE)? as i32,
        })
    }

    pub(super) fn extra(&self) -> SlotExtra {
        let mut extra = SlotExtra::default();
        extra.comments[0] = self.nls.decode(cstr(&self.raw[280..536]));
        extra
    }

    pub(super) fn memory(&self) -> Result<LocalMemory> {
        let data = unpack_resource(self.body, BODY)?;
        let mut local = LocalMemory::default();
        // 43F180 selects 6 banks with an 8000-byte stride. 441600
        // indexes local names by 33. 4BEA30 packs NUL-terminated strS.
        for (i, dst) in local.ints.iter_mut().flatten().enumerate() {
            *dst = word(&data, LOCAL + 4 * i)? as i32;
        }
        for (i, dst) in local.local_names.iter_mut().enumerate() {
            let at = NAMES + i * 33;
            *dst = self.nls.decode(cstr(&data[at..at + 33]));
        }
        let mut strings = &data[STRINGS..STRINGS + 10000];
        for dst in &mut local.str_s {
            let Some(end) = strings.iter().position(|&b| b == 0) else {
                break;
            };
            *dst = self.nls.decode(&strings[..end]);
            strings = &strings[end + 1..];
        }
        Ok(local)
    }

    pub(super) fn thumbnail(&self) -> Result<Surface> {
        let (width, height) = (word(self.raw, 540)?, word(self.raw, 544)?);
        let size = word(self.raw, 548)?;
        ensure!(
            size > 0
                && size <= 64 * 1024 * 1024
                && width.checked_mul(height).and_then(|n| n.checked_mul(4)) == Some(size),
            "invalid native picture size"
        );
        let compressed = &self.raw[HEADER..word(self.raw, 556)?];
        ensure!(
            word(compressed, 0)? == compressed.len() && word(compressed, 4)? == size,
            "invalid native picture block"
        );
        let mut rgba = unpack_resource(compressed, size)?;
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        Ok(Surface {
            width: width as i32,
            height: height as i32,
            rgba,
        })
    }
}
