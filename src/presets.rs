use serde::Serialize;

use crate::config::PulseConfig;

#[derive(Debug, Clone, Serialize)]
pub struct Pattern {
    pub id: &'static str,
    pub title: &'static str,
    #[serde(skip)]
    pub pulses: Vec<PulseConfig>,
}

fn pulse(
    at_ms: f32,
    ms: f32,
    freq: f32,
    freq_end: f32,
    gain: f32,
    attack_ms: f32,
    release_ms: f32,
) -> PulseConfig {
    PulseConfig {
        at_ms,
        ms,
        freq,
        freq_end: Some(freq_end),
        gain,
        attack_ms,
        release_ms,
        pan: 0.0,
    }
}

fn pattern(id: &'static str, title: &'static str, pulses: Vec<PulseConfig>) -> Pattern {
    Pattern { id, title, pulses }
}

pub fn patterns() -> Vec<Pattern> {
    vec![
        pattern(
            "click",
            "Щелчок",
            vec![pulse(0.0, 25.0, 200.0, 200.0, 1.0, 2.0, 15.0)],
        ),
        pattern(
            "tap",
            "Тычок",
            vec![pulse(0.0, 45.0, 150.0, 90.0, 1.0, 1.0, 30.0)],
        ),
        pattern(
            "snap",
            "Хлопок",
            vec![pulse(0.0, 55.0, 210.0, 120.0, 1.0, 1.0, 35.0)],
        ),
        pattern(
            "thump",
            "Удар",
            vec![pulse(0.0, 70.0, 170.0, 110.0, 1.0, 2.0, 45.0)],
        ),
        pattern(
            "thud",
            "Глухой удар",
            vec![pulse(0.0, 60.0, 80.0, 50.0, 1.0, 1.0, 40.0)],
        ),
        pattern(
            "ping",
            "Звон",
            vec![pulse(0.0, 90.0, 320.0, 260.0, 1.0, 1.0, 70.0)],
        ),
        pattern(
            "double",
            "Двойной",
            vec![
                pulse(0.0, 80.0, 110.0, 110.0, 1.0, 10.0, 50.0),
                pulse(160.0, 80.0, 110.0, 110.0, 1.0, 10.0, 50.0),
            ],
        ),
        pattern(
            "heavy",
            "Тяжёлый двойной",
            vec![
                pulse(0.0, 130.0, 52.0, 45.0, 1.0, 4.0, 90.0),
                pulse(260.0, 130.0, 48.0, 40.0, 1.0, 4.0, 90.0),
            ],
        ),
        pattern(
            "crash",
            "Взрыв",
            vec![
                pulse(0.0, 90.0, 220.0, 80.0, 1.0, 1.0, 50.0),
                pulse(110.0, 60.0, 120.0, 120.0, 0.6, 2.0, 40.0),
            ],
        ),
        pattern(
            "rumble",
            "Гул",
            vec![pulse(0.0, 400.0, 55.0, 38.0, 1.0, 5.0, 300.0)],
        ),
        pattern(
            "swell",
            "Подъём",
            vec![pulse(0.0, 160.0, 150.0, 200.0, 1.0, 3.0, 80.0)],
        ),
        pattern(
            "rise",
            "Нарастание",
            vec![
                pulse(0.0, 900.0, 60.0, 180.0, 0.8, 700.0, 120.0),
                pulse(900.0, 140.0, 90.0, 70.0, 1.0, 2.0, 100.0),
            ],
        ),
        pattern(
            "ticks",
            "Три тика",
            vec![
                pulse(1000.0, 40.0, 200.0, 200.0, 1.0, 2.0, 25.0),
                pulse(2000.0, 40.0, 200.0, 200.0, 1.0, 2.0, 25.0),
                pulse(3000.0, 40.0, 200.0, 200.0, 1.0, 2.0, 25.0),
            ],
        ),
        pattern(
            "fanfare",
            "Фанфары",
            vec![
                pulse(0.0, 150.0, 100.0, 100.0, 1.0, 3.0, 60.0),
                pulse(200.0, 150.0, 140.0, 140.0, 1.0, 3.0, 60.0),
                pulse(400.0, 400.0, 180.0, 220.0, 1.0, 3.0, 250.0),
            ],
        ),
        pattern(
            "fall",
            "Спад",
            vec![pulse(0.0, 900.0, 80.0, 35.0, 1.0, 5.0, 800.0)],
        ),
    ]
}

pub fn pulses(id: &str) -> Option<Vec<PulseConfig>> {
    patterns()
        .into_iter()
        .find(|pattern| pattern.id == id)
        .map(|pattern| pattern.pulses)
}
