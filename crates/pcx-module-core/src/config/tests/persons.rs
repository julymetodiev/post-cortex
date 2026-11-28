// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

// A setting that names a person (`Setting.person`, docs/host.md): one of
// the persons the configuration's `PersonGrant` names, checked when it is
// saved (owner 2026-11-20: Telegram's People took `JM`, and only the
// module's start refused it).

use super::*;

#[test]
fn a_person_setting_takes_only_a_person_it_acts_for() {
    let manifest = configured(
        post_cortex_proto::TELEGRAM_DESCRIPTOR_SET,
        "pcx.telegram.v1.TelegramConfig",
    );
    let telegram = ConfigType::of(&manifest).unwrap().unwrap();
    let read = |persons: Value, name: &str| {
        let config = json!({
            "bot_token": "k",
            "chats": [{ "name": "ops", "chat_id": -100 }],
            "people": [{ "telegram_id": 7, "name": name }],
            "persons": persons,
        });
        telegram.check(&telegram.from_json(&config).unwrap())
    };
    read(json!({ "persons": ["julius"] }), "julius").unwrap();
    let refused = read(json!({ "persons": ["julius"] }), "JM").unwrap_err();
    assert_eq!(refused.field, "people[0].name");
    assert_eq!(
        refused.reason,
        "JM is not one of the persons it acts for (julius)"
    );
    let none = read(Value::Null, "julius").unwrap_err();
    assert_eq!(none.field, "people[0].name");
    assert!(
        none.reason.ends_with("it acts for no one yet"),
        "{}",
        none.reason
    );

    // Its chats are named once, when saved too (a chat's name is its key).
    let twice = json!({
        "bot_token": "k",
        "chats": [{ "name": "ops", "chat_id": -100 }, { "name": "ops", "chat_id": -200 }],
    });
    let refused = telegram
        .check(&telegram.from_json(&twice).unwrap())
        .unwrap_err();
    assert_eq!(refused.field, "chats[1].name");
}
