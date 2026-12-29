//! The Windows settings that can go off. Compiled in: no key, name or value comes from a file.

use super::registry::OldValue;

/// One setting that can go off, with all the registry values that switch it.
#[derive(Debug, PartialEq, Eq)]
pub struct Setting {
    pub id: &'static str,
    pub topic: Topic,
    pub title: &'static str,
    /// What goes and what is lost, for a person without technical knowledge.
    pub why: &'static str,
    /// Why turning it off needs a yes.
    pub asks: &'static str,
    /// Its values are policy values that only an admin may write.
    pub admin: bool,
    pub values: &'static [Value],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    AdsAndTips,
    Tracking,
    AiAndSearch,
}

/// One `REG_DWORD`. When it is missing Windows uses its default, which is on.
#[derive(Debug, PartialEq, Eq)]
pub struct Value {
    pub hive: Hive,
    pub key: &'static str,
    pub name: &'static str,
    /// What turning off writes.
    pub off: u32,
    /// The values that are off already, so none of them is changed.
    pub counts_as_off: &'static [u32],
    /// The old values that the copy with admin rights may put back; `None` is a missing value.
    /// Empty for a user setting.
    pub restorable: &'static [Option<u32>],
}

impl Value {
    pub(super) fn is_off(&self, now: &OldValue) -> bool {
        matches!(now, OldValue::Number(now) if self.counts_as_off.contains(now))
    }

    pub(super) fn is_restorable(&self, old: &OldValue) -> bool {
        match old {
            OldValue::Missing => self.restorable.contains(&None),
            OldValue::Number(old) => self.restorable.contains(&Some(*old)),
            OldValue::Other { .. } => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    /// `HKEY_CURRENT_USER`
    User,
    /// `HKEY_LOCAL_MACHINE`
    Machine,
}

const CHANGES_A_SETTING: &str = "It changes a setting of Windows.";
const LOSES_SNAPSHOTS: &str =
    "Windows deletes the saved snapshots for good, and undo does not bring them back.";

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADVERTISING: &str = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const ENGAGEMENT: &str = r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement";
const PRIVACY: &str = r"Software\Microsoft\Windows\CurrentVersion\Privacy";
const SIUF: &str = r"Software\Microsoft\Siuf\Rules";
const TIPC: &str = r"Software\Microsoft\Input\TIPC";
const PERSONALIZATION: &str = r"Software\Microsoft\InputPersonalization";

const fn user(key: &'static str, name: &'static str, off: u32) -> Value {
    let counts_as_off: &[u32] = if off == 0 { &[0] } else { &[1] };
    Value {
        hive: Hive::User,
        key,
        name,
        off,
        counts_as_off,
        restorable: &[],
    }
}

/// A policy value that is off at 1, and missing, 0 or 1 before that.
const fn admin(hive: Hive, key: &'static str, name: &'static str) -> Value {
    Value {
        hive,
        key,
        name,
        off: 1,
        counts_as_off: &[1],
        restorable: &[None, Some(0), Some(1)],
    }
}

pub const SETTINGS: [Setting; 16] = [
    Setting {
        id: "advertising-id",
        topic: Topic::Tracking,
        title: "Advertising id for apps",
        why: "Apps can no longer use one number for you to choose ads. You still see ads, but they fit you less.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(ADVERTISING, "Enabled", 0)],
    },
    Setting {
        id: "start-suggestions",
        topic: Topic::AdsAndTips,
        title: "Recommendations in Start",
        why: "Start no longer recommends tips and apps. Your own apps and files stay.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(ADVANCED, "Start_IrisRecommendations", 0),
            user(CDM, "SubscribedContent-338388Enabled", 0),
            user(CDM, "SystemPaneSuggestionsEnabled", 0),
        ],
    },
    Setting {
        id: "suggested-apps",
        topic: Topic::AdsAndTips,
        title: "Apps that Windows installs on its own",
        why: "Windows no longer installs apps that you did not ask for. Apps that are there stay.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(CDM, "SilentInstalledAppsEnabled", 0),
            user(CDM, "PreInstalledAppsEnabled", 0),
            user(CDM, "OemPreInstalledAppsEnabled", 0),
        ],
    },
    Setting {
        id: "settings-suggestions",
        topic: Topic::AdsAndTips,
        title: "Suggested content in Settings",
        why: "The Settings app no longer shows offers and suggestions. All settings stay.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(CDM, "SubscribedContent-338393Enabled", 0),
            user(CDM, "SubscribedContent-353694Enabled", 0),
            user(CDM, "SubscribedContent-353696Enabled", 0),
        ],
    },
    Setting {
        id: "windows-tips",
        topic: Topic::AdsAndTips,
        title: "Tips as notifications",
        why: "Windows no longer sends tips and suggestions as notifications. You will not hear of new features this way.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(CDM, "SubscribedContent-338389Enabled", 0),
            user(CDM, "SoftLandingEnabled", 0),
        ],
    },
    Setting {
        id: "lock-screen-tips",
        topic: Topic::AdsAndTips,
        title: "Tips on the lock screen",
        why: "The lock screen no longer shows fun facts and tips. Your picture stays.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(CDM, "RotatingLockScreenOverlayEnabled", 0),
            user(CDM, "SubscribedContent-338387Enabled", 0),
        ],
    },
    Setting {
        id: "welcome-page",
        topic: Topic::AdsAndTips,
        title: "Welcome page after updates",
        why: "The page that shows what is new no longer opens after updates. You will not be shown new features.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(CDM, "SubscribedContent-310093Enabled", 0)],
    },
    Setting {
        id: "finish-setup",
        topic: Topic::AdsAndTips,
        title: "Finish setting up your PC screens",
        why: "Windows no longer asks you to finish setting up the PC. You can still set it up in Settings.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(ENGAGEMENT, "ScoobeSystemSettingEnabled", 0)],
    },
    Setting {
        id: "explorer-ads",
        topic: Topic::AdsAndTips,
        title: "Offers in File Explorer",
        why: "File Explorer no longer shows notices of services such as OneDrive. You may miss a notice about syncing your files.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(ADVANCED, "ShowSyncProviderNotifications", 0)],
    },
    Setting {
        id: "tailored-experiences",
        topic: Topic::Tracking,
        title: "Tips and ads based on diagnostic data",
        why: "Microsoft no longer uses data about this PC to choose tips and ads for you. You still see general ones.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(
            PRIVACY,
            "TailoredExperiencesWithDiagnosticDataEnabled",
            0,
        )],
    },
    Setting {
        id: "app-launch-tracking",
        topic: Topic::Tracking,
        title: "Notes of which apps you start",
        why: "Windows no longer notes which apps you start. Start then has no list of the apps you use most.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[user(ADVANCED, "Start_TrackProgs", 0)],
    },
    Setting {
        id: "feedback-questions",
        topic: Topic::Tracking,
        title: "Feedback questions",
        why: "Windows no longer asks what you think of it. You can still send feedback yourself.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(SIUF, "NumberOfSIUFInPeriod", 0),
            user(SIUF, "PeriodInNanoSeconds", 0),
        ],
    },
    Setting {
        id: "typing-data",
        topic: Topic::Tracking,
        title: "Typing and handwriting data",
        why: "Windows no longer sends Microsoft data about your typing and handwriting, or keeps a personal word list. Handwriting then suggests fewer of your own words.",
        asks: CHANGES_A_SETTING,
        admin: false,
        values: &[
            user(TIPC, "Enabled", 0),
            user(PERSONALIZATION, "RestrictImplicitTextCollection", 1),
            user(PERSONALIZATION, "RestrictImplicitInkCollection", 1),
        ],
    },
    Setting {
        id: "diagnostic-data",
        topic: Topic::Tracking,
        title: "Optional diagnostic data",
        why: "Windows no longer sends Microsoft the optional data about how you use this PC. It still sends the required part.",
        asks: CHANGES_A_SETTING,
        admin: true,
        values: &[Value {
            hive: Hive::Machine,
            key: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            name: "AllowTelemetry",
            off: 1,
            counts_as_off: &[0, 1],
            restorable: &[None, Some(0), Some(1), Some(2), Some(3)],
        }],
    },
    Setting {
        id: "recall",
        topic: Topic::AiAndSearch,
        title: "Recall snapshots of the screen",
        why: "Windows no longer takes snapshots of your screen for Recall. It deletes the saved snapshots for good, and undo does not bring them back.",
        asks: LOSES_SNAPSHOTS,
        admin: true,
        values: &[admin(
            Hive::Machine,
            r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI",
            "DisableAIDataAnalysis",
        )],
    },
    Setting {
        id: "web-search",
        topic: Topic::AiAndSearch,
        title: "Web results in the search of Start",
        why: "The search of Start no longer shows results from the web. File Explorer then no longer suggests earlier searches. You see this after you sign in again.",
        asks: CHANGES_A_SETTING,
        admin: true,
        values: &[admin(
            Hive::User,
            r"Software\Policies\Microsoft\Windows\Explorer",
            "DisableSearchBoxSuggestions",
        )],
    },
];

#[cfg(test)]
mod tests {
    use super::{Hive, SETTINGS};

    #[test]
    fn only_admin_settings_are_in_the_policy_keys() {
        for setting in &SETTINGS {
            for value in setting.values {
                // The same path in both hives.
                let is_policy = value.key.to_lowercase().starts_with(r"software\policies\");
                assert_eq!(is_policy, setting.admin, "{}: {}", setting.id, value.key);
                assert!(setting.admin || value.hive == Hive::User, "{}", setting.id);
            }
        }
    }

    #[test]
    fn the_off_value_counts_as_off_and_only_admin_values_are_restorable() {
        for setting in &SETTINGS {
            assert!(!setting.values.is_empty(), "{}", setting.id);
            for value in setting.values {
                assert!(value.counts_as_off.contains(&value.off), "{}", setting.id);
                assert_eq!(
                    !value.restorable.is_empty(),
                    setting.admin,
                    "{}",
                    setting.id
                );
            }
        }
    }
}
