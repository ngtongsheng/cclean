//! The built-in Store apps that can be removed. Compiled in: a plan can name one of these and no other
//! package.

/// One app that came with Windows.
#[derive(Debug, PartialEq, Eq)]
pub struct StoreApp {
    pub id: &'static str,
    pub title: &'static str,
    /// What is lost and that it can come back, for a person without technical knowledge.
    pub why: &'static str,
    /// The package family: its name and the id of its publisher.
    pub family: &'static str,
    /// Where winget finds it in the Store, or `None` when the Store no longer has it.
    pub store_id: Option<&'static str>,
}

impl StoreApp {
    /// Why removing it needs a yes.
    pub const fn asks(&self) -> &'static str {
        if self.store_id.is_some() {
            "Data that the app kept only on this PC is deleted. `undo` gets the app back from the \
             Store, and winget then accepts the agreements of the Store for you."
        } else {
            "Data that the app kept only on this PC is deleted. The Store no longer has the app, so \
             it cannot come back."
        }
    }
}

macro_rules! why {
    ($lost:literal) => {
        concat!(
            $lost,
            " A new Windows account or a big update of Windows can bring it back."
        )
    };
}

pub const STORE_APPS: [StoreApp; 19] = [
    StoreApp {
        id: "copilot-app",
        title: "Copilot",
        why: why!("The Copilot chat app goes. You can still use Copilot in the browser."),
        family: "Microsoft.Copilot_8wekyb3d8bbwe",
        store_id: Some("9NHT9RB2F4HD"),
    },
    StoreApp {
        id: "microsoft-365-copilot",
        title: "Microsoft 365 Copilot",
        why: why!("The start page for Microsoft 365 goes. Word, Excel and your documents stay."),
        family: "Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe",
        store_id: Some("9WZDNCRD29V9"),
    },
    StoreApp {
        id: "bing-search-app",
        title: "Microsoft Bing search",
        why: why!("The part that shows Bing results from the web in Windows Search goes."),
        family: "Microsoft.BingSearch_8wekyb3d8bbwe",
        store_id: Some("9NZBF4GT040C"),
    },
    StoreApp {
        id: "news-app",
        title: "Microsoft News",
        why: why!("The app with news from the web goes."),
        family: "Microsoft.BingNews_8wekyb3d8bbwe",
        store_id: Some("9WZDNCRFHVFW"),
    },
    StoreApp {
        id: "weather-app",
        title: "Weather",
        why: why!("The weather app goes, with the places you saved in it."),
        family: "Microsoft.BingWeather_8wekyb3d8bbwe",
        store_id: Some("9WZDNCRFJ3Q2"),
    },
    StoreApp {
        id: "get-help",
        title: "Get Help",
        why: why!(
            "The help app of Microsoft goes. Some help links and troubleshooters in Windows Settings no longer open."
        ),
        family: "Microsoft.GetHelp_8wekyb3d8bbwe",
        store_id: Some("9PKDZBMV1H3T"),
    },
    StoreApp {
        id: "feedback-hub",
        title: "Feedback Hub",
        why: why!(
            "You can no longer send problems and ideas about Windows to Microsoft with this app."
        ),
        family: "Microsoft.WindowsFeedbackHub_8wekyb3d8bbwe",
        store_id: Some("9NBLGGH4R32N"),
    },
    StoreApp {
        id: "phone-link",
        title: "Phone Link",
        why: why!(
            "Messages, calls, notifications and photos of your phone are no longer shown on this PC."
        ),
        family: "Microsoft.YourPhone_8wekyb3d8bbwe",
        store_id: Some("9NMPJ99VJBWV"),
    },
    StoreApp {
        id: "outlook-app",
        title: "Outlook (new)",
        why: why!(
            "The new Outlook app for mail and calendar goes. Mail on the server stays, and so does the Outlook of Microsoft Office."
        ),
        family: "Microsoft.OutlookforWindows_8wekyb3d8bbwe",
        store_id: Some("9NRX63209R7B"),
    },
    StoreApp {
        id: "to-do",
        title: "Microsoft To Do",
        why: why!(
            "The app for tasks goes. Lists that are saved in your Microsoft account stay there."
        ),
        family: "Microsoft.Todos_8wekyb3d8bbwe",
        store_id: Some("9NBLGGH5R558"),
    },
    StoreApp {
        id: "power-automate",
        title: "Power Automate",
        why: why!("Automations that you made with this app no longer run on this PC."),
        family: "Microsoft.PowerAutomateDesktop_8wekyb3d8bbwe",
        store_id: Some("9NFTCH6J7FHV"),
    },
    StoreApp {
        id: "quick-assist",
        title: "Quick Assist",
        why: why!(
            "Nobody can help you over the internet with this app, and you can help nobody with it."
        ),
        family: "MicrosoftCorporationII.QuickAssist_8wekyb3d8bbwe",
        store_id: Some("9P7BP5VNWKX5"),
    },
    StoreApp {
        id: "family-safety",
        title: "Microsoft Family",
        why: why!(
            "The app to look after family members goes. Limits that are set in the Microsoft account stay."
        ),
        family: "MicrosoftCorporationII.MicrosoftFamily_8wekyb3d8bbwe",
        store_id: Some("9PDJDJS743XF"),
    },
    StoreApp {
        id: "teams",
        title: "Microsoft Teams",
        why: why!(
            "You can no longer chat, call or join meetings with the Teams app. Teams still works in the browser."
        ),
        family: "MSTeams_8wekyb3d8bbwe",
        store_id: Some("XP8BT8DW290MPQ"),
    },
    StoreApp {
        id: "linkedin",
        title: "LinkedIn",
        why: why!("The LinkedIn app goes. The website still works."),
        family: "7EE7776C.LinkedInforWindows_w1wdnht996qgy",
        store_id: Some("9WZDNCRFJ4Q7"),
    },
    StoreApp {
        id: "cortana",
        title: "Cortana",
        why: why!(
            "The old voice assistant goes. Microsoft has ended it, so nothing that works is lost."
        ),
        family: "Microsoft.549981C3F5F10_8wekyb3d8bbwe",
        store_id: None,
    },
    StoreApp {
        id: "maps",
        title: "Windows Maps",
        why: why!(
            "The maps app goes, with the maps you saved for use without internet. Microsoft has ended it."
        ),
        family: "Microsoft.WindowsMaps_8wekyb3d8bbwe",
        store_id: None,
    },
    StoreApp {
        id: "people",
        title: "People",
        why: why!(
            "The old app for contacts goes. Contacts that are saved in an online account stay there."
        ),
        family: "Microsoft.People_8wekyb3d8bbwe",
        store_id: None,
    },
    StoreApp {
        id: "mixed-reality-portal",
        title: "Mixed Reality Portal",
        why: why!(
            "Headsets for Windows Mixed Reality no longer work on this PC. Microsoft has ended them."
        ),
        family: "Microsoft.MixedReality.Portal_8wekyb3d8bbwe",
        store_id: None,
    },
];

/// The Store app with this id.
pub fn store_app(id: &str) -> Option<&'static StoreApp> {
    STORE_APPS.iter().find(|app| app.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::STORE_APPS;
    use crate::debloat::SETTINGS;

    /// Parts of family names that must never be on the list, in small letters.
    const NEVER: [&str; 33] = [
        // Windows needs these, or a person cannot easily get them back.
        "windowsstore",
        "storepurchase",
        "desktopappinstaller",
        "terminal",
        "notepad",
        "photos",
        "camera",
        "sechealthui",
        "edge",
        "webview",
        // Codecs and languages.
        "heif",
        "hevc",
        "av1",
        "vp9",
        "webp",
        "webmedia",
        "rawimage",
        "mpeg2",
        "avcencoder",
        "codec",
        "languageexperiencepack",
        // Entertainment.
        "xbox",
        "gaming",
        "game",
        "solitaire",
        "zune",
        "music",
        "video",
        "movies",
        "spotify",
        "netflix",
        "clipchamp",
        "disney",
    ];

    #[test]
    fn every_id_is_there_once_in_both_lists() {
        let ids: Vec<&str> = SETTINGS
            .iter()
            .map(|setting| setting.id)
            .chain(STORE_APPS.iter().map(|app| app.id))
            .collect();
        let unique: HashSet<&&str> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "{ids:?}");

        let families: HashSet<String> = STORE_APPS
            .iter()
            .map(|app| app.family.to_lowercase())
            .collect();
        assert_eq!(families.len(), STORE_APPS.len());
    }

    #[test]
    fn no_app_that_windows_needs_and_no_entertainment_is_on_the_list() {
        for app in &STORE_APPS {
            let family = app.family.to_lowercase();
            for part in NEVER {
                assert!(!family.contains(part), "{family}: {part}");
            }
            assert_eq!(family.split('_').count(), 2, "{family}");
        }
    }
}
