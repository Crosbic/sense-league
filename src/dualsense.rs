pub const VENDOR_ID: u16 = 0x054C;
pub const PRODUCT_IDS: [u16; 2] = [0x0CE6, 0x0DF2];
pub const USB_REPORT_ID: u8 = 0x02;
pub const USB_REPORT_SIZE: usize = 63;

const FLAG0: usize = 1;
const FLAG1: usize = 2;
const RIGHT_TRIGGER: usize = 11;
const LEFT_TRIGGER: usize = 22;
const LIGHTBAR: usize = 45;

const FLAG0_RIGHT_TRIGGER: u8 = 1 << 2;
const FLAG0_LEFT_TRIGGER: u8 = 1 << 3;
const FLAG1_LIGHTBAR: u8 = 1 << 2;

pub const USB_INPUT_REPORT_ID: u8 = 0x01;
pub const USB_INPUT_REPORT_SIZE: usize = 64;

const INPUT_L2: usize = 5;
const INPUT_R2: usize = 6;
const INPUT_BUTTONS: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PadState {
    pub l2: u8,
    pub r2: u8,
    pub buttons: [u8; 3],
}

impl PadState {
    pub fn pressed(&self, button: (usize, u8)) -> bool {
        self.buttons[button.0] & button.1 != 0
    }
}

pub fn parse_usb_input(report: &[u8]) -> Option<PadState> {
    if report.first() != Some(&USB_INPUT_REPORT_ID) || report.len() < INPUT_BUTTONS + 3 {
        return None;
    }
    Some(PadState {
        l2: report[INPUT_L2],
        r2: report[INPUT_R2],
        buttons: [
            report[INPUT_BUTTONS],
            report[INPUT_BUTTONS + 1],
            report[INPUT_BUTTONS + 2],
        ],
    })
}

pub fn button(name: &str) -> Option<(usize, u8)> {
    Some(match name.to_lowercase().as_str() {
        "square" => (0, 1 << 4),
        "cross" => (0, 1 << 5),
        "circle" => (0, 1 << 6),
        "triangle" => (0, 1 << 7),
        "l1" => (1, 1 << 0),
        "r1" => (1, 1 << 1),
        "l3" => (1, 1 << 6),
        "r3" => (1, 1 << 7),
        _ => return None,
    })
}

pub type TriggerEffect = [u8; 11];

fn zones(position: u8, value: u8) -> (u16, u32) {
    let mut active = 0u16;
    let mut packed = 0u32;
    for zone in position.min(9)..10 {
        active |= 1 << zone;
        packed |= u32::from(value & 0x07) << (3 * u32::from(zone));
    }
    (active, packed)
}

fn zoned(mode: u8, position: u8, value: u8, last: u8) -> TriggerEffect {
    let (active, packed) = zones(position, value);
    let active = active.to_le_bytes();
    let packed = packed.to_le_bytes();
    [
        mode, active[0], active[1], packed[0], packed[1], packed[2], packed[3], 0, 0, last, 0,
    ]
}

pub fn trigger_off() -> TriggerEffect {
    [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

pub fn trigger_feedback(position: u8, strength: u8) -> TriggerEffect {
    if strength == 0 {
        return trigger_off();
    }
    zoned(0x21, position, strength.min(8) - 1, 0)
}

pub fn trigger_weapon(start: u8, end: u8, strength: u8) -> TriggerEffect {
    let start = start.clamp(2, 7);
    let end = end.clamp(start + 1, 8);
    if strength == 0 {
        return trigger_off();
    }
    let stops = ((1u16 << start) | (1u16 << end)).to_le_bytes();
    [
        0x25,
        stops[0],
        stops[1],
        strength.min(8) - 1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ]
}

pub fn trigger_vibration(position: u8, amplitude: u8, frequency: u8) -> TriggerEffect {
    if amplitude == 0 || frequency == 0 {
        return trigger_off();
    }
    zoned(0x26, position, amplitude.min(8) - 1, frequency)
}

pub fn led_color(rgb: [u8; 3], gamma: f32) -> [u8; 3] {
    let peak = f32::from(rgb[0].max(rgb[1]).max(rgb[2]));
    if peak == 0.0 {
        return rgb;
    }
    let gamma = gamma.clamp(1.0, 5.0);
    rgb.map(|channel| ((f32::from(channel) / peak).powf(gamma) * peak).round() as u8)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OutputState {
    pub right_trigger: Option<TriggerEffect>,
    pub left_trigger: Option<TriggerEffect>,
    pub lightbar: Option<[u8; 3]>,
}

pub fn usb_report(state: &OutputState) -> [u8; USB_REPORT_SIZE] {
    let mut report = [0u8; USB_REPORT_SIZE];
    report[0] = USB_REPORT_ID;
    if let Some(effect) = state.right_trigger {
        report[FLAG0] |= FLAG0_RIGHT_TRIGGER;
        report[RIGHT_TRIGGER..RIGHT_TRIGGER + effect.len()].copy_from_slice(&effect);
    }
    if let Some(effect) = state.left_trigger {
        report[FLAG0] |= FLAG0_LEFT_TRIGGER;
        report[LEFT_TRIGGER..LEFT_TRIGGER + effect.len()].copy_from_slice(&effect);
    }
    if let Some(rgb) = state.lightbar {
        report[FLAG1] |= FLAG1_LIGHTBAR;
        report[LIGHTBAR..LIGHTBAR + rgb.len()].copy_from_slice(&rgb);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::led_color;

    #[test]
    fn led_color_deepens_mixed_colors_only() {
        assert_eq!(led_color([0x18, 0x73, 0xFF], 2.2), [1, 44, 255]);
        assert_eq!(led_color([0xC2, 0x64, 0x18], 2.2), [194, 45, 2]);
        for same in [[0, 0, 0], [0, 255, 0], [0, 0, 255], [149, 149, 149]] {
            assert_eq!(led_color(same, 2.2), same);
        }
        assert_eq!(led_color([24, 115, 255], 1.0), [24, 115, 255]);
    }
}
