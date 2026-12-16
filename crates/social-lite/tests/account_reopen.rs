#[path = "../src/sheets.rs"]
mod sheets;
use std::fs;

#[test]
fn initial_preference_then_switch_and_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "social-lite-switch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let data = dir.join("UserData");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&data).unwrap();
    fs::write(dir.join("social-lite.sheets.ini"), "account=1\r\n").unwrap();
    let reopen = || sheets::start_url(&data, Some(&dir)).unwrap();
    assert_eq!(reopen(), "https://docs.google.com/spreadsheets/u/1/");
    for (account, origin) in [(0, 1), (1, 0), (2, 1), (0, 2)] {
        let link =
            format!("https://docs.google.com/spreadsheets/u/{origin}/?authuser={account}&hl=vi");
        let target = sheets::popup_target(&link).unwrap();
        let slot = sheets::loaded_slot(&target).unwrap();
        assert_eq!(slot, account);
        sheets::remember(&data, slot).unwrap();
        assert_eq!(
            reopen(),
            format!("https://docs.google.com/spreadsheets/u/{account}/")
        );
        assert_eq!(
            fs::read_to_string(data.join("social-lite.sheets.ini")).unwrap(),
            format!("account={account}\n")
        );
    }
    fs::remove_file(data.join("social-lite.sheets.ini")).unwrap();
    fs::remove_file(dir.join("social-lite.sheets.ini")).unwrap();
    fs::remove_dir(data).unwrap();
    fs::remove_dir(dir).unwrap();
}
