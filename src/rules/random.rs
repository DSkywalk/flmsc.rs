//! Repeatable random choices, equal to the ones of the Android app.

/// Creates a repeatable random source (mulberry32) returning values in [0, 1).
///
/// Used for the choices that must stay the same all day.
pub fn seeded_random(seed: i32) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let shifted = |v: i32, by: u32| ((v as u32) >> by) as i32;
        let mut value = (state ^ shifted(state, 15)).wrapping_mul(1 | state);
        value = value.wrapping_add((value ^ shifted(value, 7)).wrapping_mul(61 | value)) ^ value;
        f64::from((value ^ shifted(value, 14)) as u32) / 4_294_967_296.0
    }
}

/// Shuffles a list in place (Fisher-Yates) with the given random source.
pub fn shuffle_with<T>(items: &mut [T], mut random: impl FnMut() -> f64) {
    for i in (1..items.len()).rev() {
        let j = (random() * (i + 1) as f64) as usize;
        items.swap(i, j);
    }
}

/// Returns the list shuffled.
pub fn shuffled<T>(mut items: Vec<T>) -> Vec<T> {
    shuffle_with(&mut items, fastrand::f64);
    items
}

/// Hash of a text as a 32-bit integer (same algorithm as Java's `String.hashCode`).
pub fn hash_text(text: &str) -> i32 {
    text.encode_utf16()
        .fold(0_i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_like_java() {
        assert_eq!(hash_text("Rock"), 2_552_709);
    }

    /// Values computed with the JavaScript version of the same function.
    #[test]
    fn matches_the_javascript_sequence() {
        let mut random = seeded_random(20_000);
        let values: Vec<f64> = (0..3).map(|_| random()).collect();
        assert_eq!(values, JS_SEQUENCE);
    }

    const JS_SEQUENCE: [f64; 3] = [0.5481257333885878, 0.8878974963445216, 0.8726100772619247];
}
