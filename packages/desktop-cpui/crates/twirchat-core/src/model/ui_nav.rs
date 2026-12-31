use serde::{Deserialize, Serialize};

use super::chatters::ChattersTarget;
use super::layout::SplitDirection;
use super::platform::Platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DonationProvider {
    DonationAlerts,
    DonatePay,
    DonateX,
    MemeAlerts,
    Streamlabs,
}

impl DonationProvider {
    pub const ALL: [DonationProvider; 5] = [
        DonationProvider::DonationAlerts,
        DonationProvider::DonatePay,
        DonationProvider::DonateX,
        DonationProvider::MemeAlerts,
        DonationProvider::Streamlabs,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "DonationAlerts",
            DonationProvider::DonatePay => "DonatePay",
            DonationProvider::DonateX => "DonateX",
            DonationProvider::MemeAlerts => "MemeAlerts",
            DonationProvider::Streamlabs => "Streamlabs",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "donationalerts",
            DonationProvider::DonatePay => "donatepay",
            DonationProvider::DonateX => "donatex",
            DonationProvider::MemeAlerts => "memealerts",
            DonationProvider::Streamlabs => "streamlabs",
        }
    }

    /// Exact GPUIX `client_identity` secret name (prefixed with `"secret:"` by `Database`).
    pub const fn secret_name(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "donations:donationalerts",
            DonationProvider::DonatePay => "donations:donatepay",
            DonationProvider::DonateX => "donations:donatex",
            DonationProvider::MemeAlerts => "donations:memealerts",
            DonationProvider::Streamlabs => "donations:streamlabs",
        }
    }

    /// Legacy CPUI secret name preserved as a read fallback & cleaned up on disconnect.
    pub const fn legacy_secret_name(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "donation_cred_donationalerts",
            DonationProvider::DonatePay => "donation_cred_donatepay",
            DonationProvider::DonateX => "donation_cred_donatex",
            DonationProvider::MemeAlerts => "donation_cred_memealerts",
            DonationProvider::Streamlabs => "donation_cred_streamlabs",
        }
    }

    /// Only DonationAlerts, DonatePay, DonateX, and Streamlabs can be shared with viewers.
    pub const fn is_shareable(self) -> bool {
        matches!(
            self,
            DonationProvider::DonationAlerts
                | DonationProvider::DonatePay
                | DonationProvider::DonateX
                | DonationProvider::Streamlabs
        )
    }

    /// Exact GPUIX `client_identity` opt-out key (`"1"` = opted out; absent = sharing ON).
    pub const fn share_opt_out_key(self) -> Option<&'static str> {
        match self {
            DonationProvider::DonationAlerts => Some("donations:share-off:donationalerts"),
            DonationProvider::DonatePay => Some("donations:share-off:donatepay"),
            DonationProvider::DonateX => Some("donations:share-off:donatex"),
            DonationProvider::MemeAlerts => None,
            DonationProvider::Streamlabs => Some("donations:share-off:streamlabs"),
        }
    }

    pub const fn brand_accent_hex(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "#F59C07",
            DonationProvider::DonatePay => "#44AB4F",
            DonationProvider::DonateX => "#B45CFF",
            DonationProvider::MemeAlerts => "#EA612B",
            DonationProvider::Streamlabs => "#80F5D2",
        }
    }

    pub const fn brand_plate_hex(self) -> u32 {
        match self {
            DonationProvider::DonationAlerts => 0x191919,
            DonationProvider::DonatePay => 0x121212,
            DonationProvider::DonateX => 0x0B0A10,
            DonationProvider::MemeAlerts => 0xFFF0DD,
            DonationProvider::Streamlabs => 0x09161D,
        }
    }

    pub const fn brand_icon_scale(self) -> f32 {
        match self {
            DonationProvider::DonationAlerts => 0.62,
            DonationProvider::DonatePay => 0.81,
            DonationProvider::DonateX => 0.82,
            DonationProvider::MemeAlerts => 0.79,
            DonationProvider::Streamlabs => 0.68,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveMainView {
    #[default]
    Chat,
    Platforms,
    Settings,
    ObsRemote,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ModalKind {
    #[default]
    None,
    AddChannel {
        target_panel_id: Option<String>,
        split_direction: Option<SplitDirection>,
    },
    FeedSources {
        panel_id: String,
        split_direction: Option<SplitDirection>,
    },
    TabSelector,
    SearchAllChats,
    ChatHistory {
        platform: Option<Platform>,
        channel_id: Option<String>,
    },
    UserCard {
        platform: Platform,
        user_id: String,
        username: String,
        display_name: String,
        channel_id: String,
    },
    ChatAppearance,
    FontPicker,
    Chatters {
        targets: Vec<ChattersTarget>,
    },
    TwitchActivities {
        channel_id: String,
    },
    Whispers,
    TwitchDeviceCode,
    TabRenameColor {
        tab_id: String,
    },
    ConfirmCloseTab {
        tab_id: String,
    },
    Diagnostics,
    Changelog {
        version: String,
        notes: String,
    },
}
