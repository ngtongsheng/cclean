//! Which entries are offered. Reads neither disk nor registry.

use std::cmp::Reverse;

use super::registry::AppEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Offered,
    /// Not listed and never suggested; only its exact name or id takes it.
    Entertainment,
    /// Not for removal with cclean, and why.
    System(&'static str),
}

/// The offered apps and how many entries were left out.
#[derive(Debug, Default)]
pub struct Listing {
    /// Biggest first, unknown sizes last.
    pub apps: Vec<AppEntry>,
    pub entertainment: usize,
    pub system: usize,
}

/// Matched on whole words in a row, in lower case.
const SYSTEM_NAME_WORDS: &[&str] = &[
    "driver",
    "drivers",
    "redistributable",
    "runtime",
    "gameinput",
    "physx",
];
const SYSTEM_NAMES: &[&str] = &["pawnio"];
/// What these publish here are drivers and what drivers need.
const SYSTEM_PUBLISHERS: &[&str] = &[
    "intel",
    "intel corporation",
    "realtek",
    "realtek semiconductor corp.",
];

const ENTERTAINMENT_NAME_WORDS: &[&str] = &[
    "steam",
    "epic games",
    "epic online services",
    "rockstar games",
    "gog galaxy",
    "battle net",
    "ea app",
    "ubisoft connect",
    "xbox",
    "game",
    "games",
    "vlc",
    "media player",
    "mpv",
    "foobar2000",
    "aimp",
    "winamp",
    "musicbee",
    "itunes",
    "spotify",
    "netflix",
    "kodi",
    "plex",
    "twitch",
    "discord",
    "obs studio",
    "music",
    "video",
    "streaming",
    "karaoke",
    "singray",
    "vocal remover",
    "quanmin",
    "全民party",
    "codec",
    "codecs",
];
/// Names that are too common to match as a word.
const ENTERTAINMENT_NAMES: &[&str] = &["sing", "stem"];
const ENTERTAINMENT_PUBLISHERS: &[&str] = &[
    "valve corporation",
    "epic games, inc.",
    "rockstar games",
    "rockstar north",
    "electronic arts",
    "ubisoft",
    "blizzard entertainment",
    "riot games, inc",
    "gog.com",
    "cd projekt red",
    "mojang",
    "videolan",
    "klcp",
    "spotify ab",
    "netflix, inc.",
];
const STORE_KEY: &str = "steam app ";
const STORE_LINKS: &[&str] = &["steam://", "com.epicgames.launcher://"];
const STORE_FOLDERS: &[&str] = &[
    r"\steamapps\",
    r"\epic games\",
    r"\rockstar games\",
    r"\gog galaxy\games\",
    r"\gog games\",
    r"\riot games\",
    r"\xboxgames\",
    r"\ea games\",
    r"\ubisoft game launcher\games\",
];

pub fn offer(app: &AppEntry) -> Offer {
    if let Some(reason) = system_reason(app) {
        Offer::System(reason)
    } else if is_entertainment(app) {
        Offer::Entertainment
    } else {
        Offer::Offered
    }
}

pub fn list_apps(entries: Vec<AppEntry>) -> Listing {
    let mut listing = Listing::default();
    for entry in entries {
        match offer(&entry) {
            Offer::Offered => listing.apps.push(entry),
            Offer::Entertainment => listing.entertainment += 1,
            Offer::System(_) => listing.system += 1,
        }
    }
    listing.apps.sort_by_cached_key(|app| {
        let name = app.name.as_deref().unwrap_or_default().to_lowercase();
        (
            app.bytes.is_none(),
            Reverse(app.bytes),
            name,
            app.id.clone(),
        )
    });
    listing
}

fn system_reason(app: &AppEntry) -> Option<&'static str> {
    let Some(name) = &app.name else {
        return Some("it has no name");
    };
    if app.uninstall.is_none() && app.quiet_uninstall.is_none() {
        return Some("it has no uninstaller");
    }
    if app.system_component {
        return Some("Windows marks it as a system component");
    }
    if app.no_remove {
        return Some("it is marked as not to be removed");
    }
    let is_update = app.release_type.as_ref().is_some_and(|kind| {
        let kind = kind.to_lowercase();
        kind.contains("update") || kind.contains("hotfix")
    });
    if app.has_parent || is_update {
        return Some("it is an update or a part of another entry");
    }
    let name = name.to_lowercase();
    let publisher = app.publisher.as_deref().unwrap_or_default().to_lowercase();
    if has_words(&name, SYSTEM_NAME_WORDS)
        || SYSTEM_NAMES.contains(&name.as_str())
        || SYSTEM_PUBLISHERS.contains(&publisher.as_str())
    {
        return Some("it is a driver, runtime or redistributable that other programs need");
    }
    None
}

fn is_entertainment(app: &AppEntry) -> bool {
    let name = app.name.as_deref().unwrap_or_default().to_lowercase();
    let publisher = app.publisher.as_deref().unwrap_or_default().to_lowercase();
    if app.key().to_lowercase().starts_with(STORE_KEY)
        || has_words(&name, ENTERTAINMENT_NAME_WORDS)
        || ENTERTAINMENT_NAMES.contains(&name.as_str())
        || ENTERTAINMENT_PUBLISHERS.contains(&publisher.as_str())
    {
        return true;
    }
    let commands: Vec<String> = [&app.uninstall, &app.quiet_uninstall]
        .into_iter()
        .flatten()
        .map(|command| command.to_lowercase())
        .collect();
    // With a separator at the end, the folder of a store counts too.
    let folder = app
        .folder
        .as_ref()
        .map(|folder| format!(r"{}\", folder.to_string_lossy().to_lowercase()));
    commands
        .iter()
        .any(|command| STORE_LINKS.iter().any(|link| command.contains(link)))
        || commands.iter().chain(&folder).any(|text| {
            let text = text.replace('/', r"\");
            STORE_FOLDERS.iter().any(|store| text.contains(store))
        })
}

/// True when one of `phrases` stands in `name` as whole words.
fn has_words(name: &str, phrases: &[&str]) -> bool {
    let words = |text: &str| {
        let words: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        format!(" {} ", words.join(" "))
    };
    let name = words(name);
    phrases.iter().any(|phrase| name.contains(&words(phrase)))
}

#[cfg(test)]
mod tests {
    use super::{AppEntry, Offer, list_apps, offer};

    fn app(key: &str, name: &str, publisher: &str) -> AppEntry {
        AppEntry {
            id: format!("user/{key}"),
            name: Some(name.to_owned()),
            publisher: (!publisher.is_empty()).then(|| publisher.to_owned()),
            uninstall: Some(r"C:\Apps\x\uninstall.exe".to_owned()),
            ..AppEntry::default()
        }
    }

    #[test]
    fn tools_are_offered() {
        for (name, publisher) in [
            ("Obsidian", "Obsidian"),
            ("Docker Desktop", "Docker Inc."),
            ("Python 3.13.12 (64-bit)", "Python Software Foundation"),
            ("Yamaha AG Controller", "Yamaha Corporation"),
            ("NVIDIA CUDA Toolkit 13.5", "NVIDIA Corporation"),
            ("Steamroller", ""),
            ("Singbox", ""),
        ] {
            assert_eq!(offer(&app(name, name, publisher)), Offer::Offered, "{name}");
        }
    }

    #[test]
    fn entertainment_is_left_out() {
        for (key, name, publisher) in [
            ("Steam App 3419430", "Bongo Cat", "Marcel Zurawka"),
            ("Steam", "Steam", "Valve Corporation"),
            ("launcher", "Epic Games Launcher", "Epic Games, Inc."),
            ("r", "Rockstar Games Launcher", "Rockstar Games"),
            ("s", "Rockstar Games SDK", "Rockstar Games"),
            ("v", "VLC media player", "VideoLAN"),
            ("k", "K-Lite Codec Pack 17.0.0 Full", "KLCP"),
            ("Singray", "Singray", "ngtongsheng"),
            ("Sing", "Sing", "ngtongsheng"),
            ("q", "全民Party", ""),
        ] {
            let entry = app(key, name, publisher);
            assert_eq!(offer(&entry), Offer::Entertainment, "{name}");
        }
    }

    #[test]
    fn a_game_of_a_store_is_known_by_its_command_or_folder() {
        let mut epic = app("EpicGames-1fe5", "Shogun Showdown", "Goblinz Studio SAS");
        epic.uninstall = Some(
            r#""C:\x\Launcher.exe" "com.epicgames.launcher://apps/1?action=uninstall""#.into(),
        );
        let mut installed = app("x", "Shogun Showdown", "Goblinz Studio SAS");
        installed.folder = Some(r"D:\SteamLibrary\steamapps\common\Shogun".into());

        assert_eq!(offer(&epic), Offer::Entertainment);
        assert_eq!(offer(&installed), Offer::Entertainment);
    }

    #[test]
    fn drivers_and_runtimes_are_not_for_removal() {
        for (name, publisher) in [
            (
                "Microsoft Visual C++ 2015-2022 Redistributable (x64) - 14.44.35211",
                "Microsoft Corporation",
            ),
            (
                "Microsoft .NET Runtime - 8.0.19 (x64)",
                "Microsoft Corporation",
            ),
            ("Microsoft GameInput", "Microsoft Corporation"),
            ("Realtek Audio Driver", "Realtek Semiconductor Corp."),
            ("Intel(R) Serial IO", "Intel Corporation"),
            ("Yamaha Steinberg USB Driver", "Yamaha Corporation"),
            ("PawnIO", "namazso"),
        ] {
            let found = offer(&app(name, name, publisher));
            assert!(matches!(found, Offer::System(_)), "{name}: {found:?}");
        }
    }

    #[test]
    fn marked_and_incomplete_entries_are_not_for_removal() {
        let whole = app("a", "Tool", "");
        let marked = [
            AppEntry {
                name: None,
                ..whole.clone()
            },
            AppEntry {
                uninstall: None,
                ..whole.clone()
            },
            AppEntry {
                system_component: true,
                ..whole.clone()
            },
            AppEntry {
                no_remove: true,
                ..whole.clone()
            },
            AppEntry {
                has_parent: true,
                ..whole.clone()
            },
            AppEntry {
                release_type: Some("Security Update".to_owned()),
                ..whole.clone()
            },
        ];
        for entry in marked {
            assert!(matches!(offer(&entry), Offer::System(_)), "{entry:?}");
        }
    }

    #[test]
    fn biggest_first_and_unknown_sizes_last_by_name() {
        let sized = |name: &str, bytes| AppEntry {
            bytes,
            ..app(name, name, "")
        };

        let listing = list_apps(vec![
            sized("b", None),
            sized("small", Some(1)),
            sized("A", None),
            sized("big", Some(2)),
        ]);

        let names: Vec<_> = listing.apps.iter().filter_map(|a| a.name.clone()).collect();
        assert_eq!(names, ["big", "small", "A", "b"]);
    }
}
