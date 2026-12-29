//! The Windows settings and the built-in Store apps as targets. No scan finds them: `debloat` lists them.

use std::io;
use std::path::PathBuf;

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};
use crate::debloat::{
    Package, SETTINGS, STORE_APPS, Setting, SettingChange, SettingsRegistry, StoreApp, changes,
};

const COUNT: usize = SETTINGS.len() + STORE_APPS.len();

pub(super) const TARGETS: [Target; COUNT] = {
    let mut targets = [const { target(&SETTINGS[0]) }; COUNT];
    let mut index = 1;
    while index < COUNT {
        targets[index] = if index < SETTINGS.len() {
            target(&SETTINGS[index])
        } else {
            store_app_target(&STORE_APPS[index - SETTINGS.len()])
        };
        index += 1;
    }
    targets
};

/// The item that turns `setting` off, or `None` when it is off already.
pub fn setting_item(setting: &Setting, registry: &SettingsRegistry) -> io::Result<Option<Item>> {
    let change = changes(setting, registry)?;
    Ok((!change.is_empty()).then(|| change_item(setting, setting.asks, change)))
}

/// The item that does `change` to `setting`. `asks` is why it needs a yes.
pub(crate) fn change_item(setting: &Setting, asks: &str, change: Vec<SettingChange>) -> Item {
    Item {
        target: setting.id.to_owned(),
        path: PathBuf::from(setting.title),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: asks.to_owned(),
        },
        model: None,
        app: None,
        autostart: None,
        change,
        package: None,
        startup: None,
    }
}

/// The item that removes `app`, which is installed as `package`.
pub fn store_app_item(app: &StoreApp, package: &Package) -> Item {
    Item {
        target: app.id.to_owned(),
        path: PathBuf::from(app.title),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: app.asks().to_owned(),
        },
        model: None,
        app: None,
        autostart: None,
        change: Vec::new(),
        package: Some(package.full_name.clone()),
        startup: None,
    }
}

const fn target(setting: &Setting) -> Target {
    Target {
        id: setting.id,
        group: Group::Debloat,
        title: setting.title,
        why: setting.why,
        effect: Effect::Changes,
        undo: true,
        admin: setting.admin,
        hidden: false,
        rule: ApprovalRule::Ask(setting.asks),
    }
}

const fn store_app_target(app: &StoreApp) -> Target {
    let undo = app.store_id.is_some();
    Target {
        id: app.id,
        group: Group::Debloat,
        title: app.title,
        why: app.why,
        effect: if undo {
            Effect::Changes
        } else {
            Effect::CannotUndo
        },
        undo,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(app.asks()),
    }
}
