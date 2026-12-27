use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Fault {
    Storage,
    Backup,
    InvalidDetails,
    Profile,
    Stale,
    Missing,
    Unsupported,
    Alias,
    Discovery,
    Ambiguous,
    Launch,
    Timeout,
    Focus,
    Close,
    Library,
    ProfileLocked,
    Unowned,
    Multiple,
    Changed,
    Registration,
    Busy,
    Recycle,
    Startup,
    Install,
    Tray,
    UsageBusy,
    UsageSignIn,
    UsageUnavailable,
}

pub type Result<T> = std::result::Result<T, Fault>;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub theme: Theme,
    #[serde(default)]
    pub language: Language,
    pub launch_with_windows: bool,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub reopen_last: bool,
    pub reduce_motion: bool,
    pub confirm_deletion: bool,
    #[serde(default)]
    pub usage_refresh_seconds: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ar,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::En,
            launch_with_windows: false,
            minimize_to_tray: false,
            close_to_tray: true,
            reopen_last: false,
            reduce_motion: false,
            confirm_deletion: true,
            usage_refresh_seconds: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub linked: bool,
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub color: u8,
    pub avatar_seed: Uuid,
    pub status: Status,
    pub visible: bool,
    pub last_opened: Option<i64>,
    pub setup: Setup,
    pub usage: Option<UsageSample>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSample {
    pub fetched_at: i64,
    pub primary: Option<UsageWindow>,
    pub secondary: Option<UsageWindow>,
    pub credits: Option<UsageCredits>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub remaining_percent: u8,
    pub duration_minutes: Option<u32>,
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCredits {
    pub balance: Option<String>,
    pub has_credits: Option<bool>,
    pub unlimited: bool,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Setup {
    Required,
    AwaitingSignIn,
    UserConfirmed,
    LoginRequired,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Creating,
    Validating,
    Closing,
    WaitingForExit,
    Releasing,
    Importing,
    Launching,
    WaitingForWindow,
    Verifying,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub source: Option<Uuid>,
    pub target: Option<Uuid>,
    pub queued: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Closed,
    Running,
    Launching,
    Closing,
    Unknown,
    Attention,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub accounts: Vec<Account>,
    pub archived: Vec<Account>,
    pub selected: Option<Uuid>,
    pub last_opened: Option<Uuid>,
    pub progress: Option<Progress>,
    pub failed_target: Option<Uuid>,
    pub preferences: Preferences,
    pub version: Option<String>,
    pub compatibility: Option<Fault>,
    pub error: Option<Fault>,
    pub refreshing_usage: Option<Uuid>,
    pub automatic_usage: bool,
    pub usage_failures: BTreeMap<Uuid, Fault>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Sync,
    Check,
    CancelSwitch,
    RetrySwitch,
    RefreshUsage {
        id: Uuid,
    },
    ConfirmSignIn {
        id: Uuid,
    },
    RequireSignIn {
        id: Uuid,
    },
    Install,
    Add {
        name: String,
        email: String,
        color: u8,
    },
    Edit {
        id: Uuid,
        name: String,
        email: String,
        color: u8,
    },
    ChangeAvatar {
        id: Uuid,
    },
    UnlinkLibrary {
        id: Uuid,
    },
    ImportLibrary {
        id: Uuid,
    },
    Open {
        id: Uuid,
    },
    Close {
        id: Uuid,
    },
    Reorder {
        ids: Vec<Uuid>,
    },
    Archive {
        id: Uuid,
    },
    Restore {
        id: Uuid,
    },
    Delete {
        id: Uuid,
        confirmed: bool,
    },
    Save {
        preferences: Preferences,
    },
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Notice {
    Confirmed,
    LoginRequired,
    Opened,
    Backup,
    Removed,
    Restored,
    Deleted,
    Saved,
    AvatarChanged,
}

pub fn validate(name: &str, email: &str, color: u8) -> Result<()> {
    let invalid = |s: &str| {
        s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    };
    if name.trim().is_empty() || name.chars().count() > 64 || invalid(name) || color > 5 {
        return Err(Fault::InvalidDetails);
    }
    if !email.is_empty() {
        let valid = email.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty() && !host.is_empty() && !host.contains('@')
        });
        if !valid
            || email.chars().count() > 254
            || invalid(email)
            || email.chars().any(char::is_whitespace)
        {
            return Err(Fault::InvalidDetails);
        }
    }
    Ok(())
}
