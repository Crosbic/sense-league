mod en;
mod ru;

use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Globalization::GetUserDefaultUILanguage;

pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    windows_id: u16,
    text: &'static Text,
}

pub const LANGUAGES: [Language; 2] = [
    Language {
        code: "en",
        name: "English",
        windows_id: 0x09,
        text: &en::TEXT,
    },
    Language {
        code: "ru",
        name: "Русский",
        windows_id: 0x19,
        text: &ru::TEXT,
    },
];

pub struct Text {
    pub settings: &'static str,
    pub quit: &'static str,
    pub playing: &'static str,
    pub trouble: &'static str,
    pub testing: &'static str,
    pub sleeping: &'static str,

    pub events_section: &'static str,
    pub layers_section: &'static str,
    pub events: [(&'static str, &'static str); 15],
    pub layers: [(&'static str, &'static str); 2],

    pub game_connected: &'static str,
    pub game_off: &'static str,
    pub haptics_working: &'static str,
    pub haptics_missing: &'static str,
    pub haptics_waiting: &'static str,
    pub triggers_working: &'static str,
    pub triggers_waiting: &'static str,
    pub config_error: fn(&str) -> String,
    pub save_error: fn(&str) -> String,
    pub bluetooth: &'static str,
    pub default_output: &'static str,

    pub pattern: &'static str,
    pub patterns: [&'static str; 15],
    pub custom_pattern: &'static str,
    pub no_pattern: &'static str,
    pub strength: &'static str,
    pub frequency: &'static str,
    pub hertz: &'static str,
    pub trigger: &'static str,
    pub trigger_modes: [&'static str; 3],
    pub trigger_strength: &'static str,
    pub trigger_side: &'static str,
    pub trigger_sides: [&'static str; 4],
    pub test: &'static str,
    pub hold_to_test: &'static str,

    pub general: &'static str,
    pub master: &'static str,
    pub scorer: &'static str,
    pub weak_hits: (&'static str, &'static str),
    pub weak_all: &'static str,
    pub weak_from: &'static str,
    pub team_color: (&'static str, &'static str),
    pub jump_button: &'static str,
    pub jump_buttons: [&'static str; 9],
    pub autostart: (&'static str, &'static str),
    pub language: &'static str,
    pub system_language: &'static str,
    pub transparency: (&'static str, &'static str),
    pub transparency_unsupported: &'static str,
    pub transparency_off: &'static str,
    pub accent: (&'static str, &'static str),
    pub updates: (&'static str, &'static str),
    pub version: &'static str,
    pub update_unknown: &'static str,
    pub update_checking: &'static str,
    pub update_latest: &'static str,
    pub update_available: fn(&str) -> String,
    pub update_loading: fn(u8) -> String,
    pub update_ready: &'static str,
    pub update_network: &'static str,
    pub update_damaged: &'static str,
    pub update_write: fn(&str) -> String,
    pub check_now: &'static str,
    pub install: &'static str,
    pub install_version: fn(&str) -> String,
    pub whats_new: &'static str,
    pub update_notice: &'static str,
    pub reset: &'static str,
    pub reset_question: &'static str,
    pub config_file: &'static str,

    pub status: &'static str,
    pub game: &'static str,
    pub connected: &'static str,
    pub not_running: &'static str,
    pub player: &'static str,
    pub haptics: &'static str,
    pub triggers: &'static str,
    pub working: &'static str,
    pub waiting: &'static str,
    pub log: &'static str,
    pub log_empty: &'static str,
    pub messages: &'static [(&'static str, &'static str)],
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn position(code: Option<&str>) -> Option<usize> {
    LANGUAGES
        .iter()
        .position(|language| Some(language.code) == code)
}

fn system() -> usize {
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    LANGUAGES
        .iter()
        .position(|language| language.windows_id == primary)
        .unwrap_or(0)
}

pub fn choose(code: Option<&str>) {
    CURRENT.store(position(code).unwrap_or_else(system), Ordering::Relaxed);
}

pub fn text() -> &'static Text {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].text
}

impl Text {
    pub fn message(&self, source: &str) -> String {
        self.messages
            .iter()
            .find_map(|(key, translation)| {
                let rest = source.strip_prefix(key)?;
                (rest.is_empty() || key.ends_with(": ")).then(|| format!("{translation}{rest}"))
            })
            .unwrap_or_else(|| source.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_translated_with_their_details() {
        let text = &ru::TEXT;
        assert_eq!(
            text.message("hid: connected"),
            "Курки и подсветка: подключены"
        );
        assert_eq!(text.message("player: Crosbic"), "Игрок: Crosbic");
        assert_eq!(text.message("something new"), "something new");
    }

    #[test]
    fn every_pattern_has_a_title() {
        assert_eq!(crate::presets::patterns().len(), text().patterns.len());
    }

    #[test]
    fn unknown_language_falls_back_to_the_system_one() {
        assert_eq!(position(Some("ru")), Some(1));
        assert_eq!(position(Some("xx")), None);
        assert_eq!(position(None), None);
    }
}
