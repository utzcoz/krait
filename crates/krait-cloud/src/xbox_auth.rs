// SPDX-License-Identifier: GPL-3.0-only

use crate::unix_now_secs;
use serde::{Deserialize, Serialize};

const EXPIRY_SKEW_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxAuthContext {
    pub xuid: String,
    pub gamertag: String,
    pub authorization: String,
    pub scid: String,
    pub title_id: String,
    pub not_after_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pfn: Option<String>,
}

impl XboxAuthContext {
    pub fn with_pfn(mut self, pfn: Option<String>) -> Self {
        self.pfn = pfn.filter(|s| !s.trim().is_empty());
        self
    }

    pub fn is_expired(&self) -> bool {
        self.not_after_epoch
            .is_some_and(|exp| unix_now_secs().saturating_add(EXPIRY_SKEW_SECS) >= exp)
    }

    pub fn xuid_u64(&self) -> u64 {
        self.xuid.trim().parse::<u64>().unwrap_or(0)
    }
}
