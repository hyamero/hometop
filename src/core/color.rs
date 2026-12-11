use crate::core::num::{js_round, to_int32};

/// Blends two `0xrrggbb` colours channel by channel, `share` of the way from `from` to `to`.
pub fn mix(from: u32, to: u32, share: f64) -> u32 {
    let s = share.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let a = f64::from((from >> shift) & 255);
        let b = f64::from((to >> shift) & 255);
        (to_int32(js_round(a + (b - a) * s)) << shift) as u32
    };
    channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::mix;

    #[test]
    fn mix_matches_node() {
        assert_eq!(mix(0x102030, 0xf0e0d0, 0.5), 8421504);
        assert_eq!(mix(0xff0000, 0x0000ff, 0.25), 12517440);
        assert_eq!(mix(0x000000, 0xffffff, f64::NAN), 0);
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 8421504);
        assert_eq!(mix(0x808080, 0x818181, 0.5), 8487297);
        assert_eq!(mix(0x123456, 0xabcdef, -1.0), 0x123456);
        assert_eq!(mix(0x123456, 0xabcdef, 2.0), 0xabcdef);
    }
}
