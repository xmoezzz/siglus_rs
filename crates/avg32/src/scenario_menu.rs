//! AVG3216M 42ADE0 associates a scene with one of 64 records.
//! Menu visibility masks belong to the loaded header, not these records.

use crate::scene::{Avg32SceneHeader, MenuAction};

const SLOTS: usize = 64;
const RECORD: usize = 0x428;
pub(crate) const TABLE_SIZE: usize = SLOTS * RECORD;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub seen: i32,
    pub occupied: bool,
    pub retain: bool,
    pub main: u8,
    pub page: u8,
    pub subpages: [u8; 32],
    pub blocks: [[u8; 32]; 32],
}

impl Progress {
    // 42AC84: an action can advance both the main page and a subpage,
    // and redirect an entirely different entry.
    pub fn apply(&mut self, actions: &[MenuAction]) {
        for &MenuAction {
            advance,
            destination,
        } in actions
        {
            if advance & 0x80 != 0 {
                self.page = self.page.wrapping_add(1);
            }
            let group = usize::from(advance & 31);
            if group != 0 {
                let page = &mut self.subpages[group - 1];
                *page = page.wrapping_add(1);
            }
            let word = usize::from(destination);
            self.blocks[(word >> 10) & 31][(word >> 5) & 31] = (word & 31) as u8;
        }
    }

    // 427EAE checks all entries, including ones hidden on the current page.
    pub fn can_advance(&self, header: &Avg32SceneHeader) -> bool {
        header.menus.iter().enumerate().any(|(m, menu)| {
            menu.submenus.iter().enumerate().any(|(s, sub)| {
                let block = usize::from(self.blocks[m][s]);
                let next = (m << 10) | (s << 5) | ((block + 1) & 31);
                sub.actions.get(block).is_some_and(|actions| {
                    actions
                        .iter()
                        .any(|action| usize::from(action.destination) == next)
                })
            })
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    records: Vec<Progress>,
    current: usize,
    pub active: Option<(usize, usize)>,
    pub base: i32,
}

impl History {
    pub fn enter(&mut self, seen: i32, retain: bool) -> bool {
        let index = self
            .records
            .iter()
            .position(|r| r.occupied && r.seen == seen)
            .or_else(|| self.records.iter().position(|r| !r.occupied))
            .unwrap_or(self.records.len());
        if index >= SLOTS {
            return false;
        }
        if index == self.records.len() {
            self.records.push(Progress::default());
        }
        self.current = index;
        let record = self.record_mut();
        record.seen = seen;
        record.occupied = true;
        record.retain = retain;
        self.active = None;
        self.base = 0;
        true
    }

    pub fn record(&self) -> &Progress {
        &self.records[self.current]
    }
    pub fn record_mut(&mut self) -> &mut Progress {
        &mut self.records[self.current]
    }

    pub fn clear(&mut self, seen: Option<i32>) {
        for r in &mut self.records {
            if seen.is_none_or(|id| r.seen == id && r.occupied) {
                *r = Progress::default();
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Self {
        let records = bytes
            .chunks_exact(RECORD)
            .take(SLOTS)
            .map(|src| {
                let mut r = Progress {
                    seen: i32::from_le_bytes(src[..4].try_into().unwrap()),
                    occupied: src[4] != 0,
                    retain: src[5] != 0,
                    main: src[6],
                    page: src[7],
                    ..Progress::default()
                };
                r.subpages.copy_from_slice(&src[8..40]);
                r.blocks.as_flattened_mut().copy_from_slice(&src[40..]);
                r
            })
            .collect();
        Self {
            records,
            ..Self::default()
        }
    }

    pub fn encode(&self, bytes: &mut [u8]) {
        bytes.fill(0);
        for (dst, r) in bytes.chunks_exact_mut(RECORD).zip(&self.records) {
            dst[..4].copy_from_slice(&r.seen.to_le_bytes());
            dst[4..8].copy_from_slice(&[u8::from(r.occupied), u8::from(r.retain), r.main, r.page]);
            dst[8..40].copy_from_slice(&r.subpages);
            dst[40..].copy_from_slice(r.blocks.as_flattened());
        }
    }
}

/// Walk back from the requested page until a row is visible (42A48C, 42A747).
pub(crate) fn page_mask(page: u8, ids: impl Iterator<Item = u8>) -> u8 {
    let enabled = ids.fold(0u8, |mask, id| mask | id);
    (0..=page.min(7))
        .rev()
        .map(|bit| 1 << bit)
        .find(|bit| enabled & bit != 0)
        .unwrap_or(0)
}
