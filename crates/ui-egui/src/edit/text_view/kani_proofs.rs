//! Properties of the clipped intervals used by both text painters.

use super::{pixel_axis, pixels};
use egui::{Rect, pos2};

/// Both callers clip to the viewport first. Intermediate results can still overflow.
#[kani::proof]
fn clipped_pixel_axis_bounds_every_success() {
    let (min, max, scale): (f32, f32, f32) = kani::any();
    kani::assume(min.is_finite() && max.is_finite() && min < max && scale.is_finite() && scale > 0.0);
    // The default verifier treats an intermediate NaN as a failure even when
    // the crop is rejected. Keep two inexpensive, NaN-free families in that run.
    // The separate IEEE invocation checks the actual unrestricted triple.
    let unrestricted = option_env!("RDRAWCRAFT_KANI_PIXEL_IEEE").is_some();
    let (result, largest, smallest) = if unrestricted {
        (pixel_axis(min, max, scale), min == f32::MAX / 2.0 && max == f32::MAX && scale == 4.0, min == -f32::MAX && scale.to_bits() == 1)
    } else if kani::any() {
        (pixel_axis(min, max, 1.0), min == -f32::MAX && max == f32::MAX, false)
    } else {
        kani::assume(max > 0.0);
        (pixel_axis(0.0, max, scale), false, scale.to_bits() == 1)
    };
    if let Some((points, _, count)) = &result {
        assert!(points.start().is_finite() && points.end().is_finite());
        assert!((1..=4096).contains(count));
    }
    kani::cover!(result.is_some(), "a drawable interval");
    kani::cover!(result.is_none(), "an unrepresentable interval");
    // The unit-scale extreme can be capped. The IEEE witness has two infinite
    // device edges and must be rejected. At the smallest scale neither witness fits.
    kani::cover!(largest && result.is_none() == unrestricted, "interval ending at f32::MAX");
    kani::cover!(smallest && result.is_none(), "unrepresentable interval at the smallest positive scale");
}

/// Inputs count quarter points at two device pixels per logical point. Integer division
/// gives an independent oracle for rounding outward on either side of zero.
fn rounded_interval(low: i16, high: i16) -> (f32, f32, u32, u32) {
    let left = i32::from(low).div_euclid(2);
    let right = (i32::from(high) + 1).div_euclid(2);
    let count = (right - left).clamp(1, 4096);
    (left as f32 / 2.0, (left + count) as f32 / 2.0, left as u32, count as u32)
}

#[kani::proof]
fn clipped_pixel_axis_keeps_the_rounded_device_key() {
    let (low, high): (i16, i16) = kani::any();
    kani::assume(low < high);
    let (start, end, origin, count) = rounded_interval(low, high);
    let got = pixel_axis(f32::from(low) / 4.0, f32::from(high) / 4.0, 2.0);
    assert_eq!(got, Some((start..=end, origin, count)));
    kani::cover!((origin as i32) < 0 && low % 2 != 0 && high % 2 != 0, "both ends round outward across half pixels");
    kani::cover!(count == 1, "one pixel");
    kani::cover!(count == 4096, "a capped span");
}

/// These witnesses include both signs, intermediate overflow and underflow, and
/// positive subnormal scales at which a logical pixel can and cannot be represented.
#[kani::proof]
fn clipped_pixel_axis_extreme_witnesses() {
    let tiny = f32::from_bits(1);
    assert_eq!(pixel_axis(0.0, tiny, 0.5), Some((0.0..=2.0, 0, 1)));
    let subnormal = f32::MIN_POSITIVE / 2.0;
    assert_eq!(pixel_axis(0.0, 1.0, subnormal), Some((0.0..=subnormal.recip(), 0, 1)));
    assert_eq!(pixel_axis(0.0, 1.0, tiny), None);

    assert_eq!(pixel_axis(3.0 / f32::MIN_POSITIVE, f32::MAX, f32::MIN_POSITIVE), None);
    assert_eq!(pixel_axis(-f32::MAX, f32::MAX, 1.0), Some((-f32::MAX..=-f32::MAX, i32::MIN as u32, 4096)));
    let (points, key, count) = pixel_axis(0.0, 1.0, f32::MAX).unwrap();
    assert_eq!(key, 0);
    assert_eq!(count, 4096);
    assert_eq!(*points.start(), 0.0);
    assert!(points.end().is_finite() && *points.end() > 0.0);
    assert_eq!(points.end().to_bits() >> 23, 11); // 4096 / f32::MAX lies in [2^-116, 2^-115).
    assert_eq!(pixel_axis(-3.5, 3.5, 1.25), Some((-4.0..=4.0, (-5i32) as u32, 10)));
}

/// Check the two independent axes against the integer oracle after clipping.
#[kani::proof]
fn clipped_pixel_rectangle_composes_both_axes() {
    let [l, t, r, b]: [i16; 4] = kani::any();
    let point = |x, y| pos2(f32::from(x) / 4.0, f32::from(y) / 4.0);
    let rect = Rect::from_min_max(point(l, t), point(r, b));
    let within = Rect::from_min_max(point(-15_001, -9_003), point(15_001, 9_003));
    let got = pixels(rect, within, 2.0);
    let (l, r) = (l.max(-15_001), r.min(15_001));
    let (t, b) = (t.max(-9_003), b.min(9_003));
    if l >= r || t >= b {
        assert!(got.is_none());
        kani::cover!(l == r && t < b, "no width");
        kani::cover!(l < r && t > b, "disjoint on Y");
    } else {
        let (left, right, x, width) = rounded_interval(l, r);
        let (top, bottom, y, height) = rounded_interval(t, b);
        assert_eq!(got, Some((Rect::from_min_max(pos2(left, top), pos2(right, bottom)), [x, y, width, height])));
        kani::cover!(x != y && width != height, "the two axes have distinct origins and lengths");
        kani::cover!(width == 1 && height == 4096, "one-pixel width and capped height");
    }
}

/// Over-approximate one result by its proved guarantee. Each invocation draws an
/// independent result; the assertions also check the obligations of the caller.
fn axis_contract(min: f32, max: f32, scale: f32) -> Option<(std::ops::RangeInclusive<f32>, u32, u32)> {
    assert!(min.is_finite() && max.is_finite() && min < max);
    assert!(scale.is_finite() && scale > 0.0);
    let (start, end, origin, count): (f32, f32, u32, u32) = kani::any::<Option<_>>()?;
    kani::assume(start.is_finite() && end.is_finite() && (1..=4096).contains(&count));
    Some((start..=end, origin, count))
}

/// The real clip, preconditions, error propagation and rectangle construction,
/// with each independent projection replaced by its proved single-axis law.
#[kani::proof]
#[kani::stub(pixel_axis, axis_contract)]
fn clipped_pixel_rectangle_inherits_the_axis_bounds() {
    let [l, t, r, b, x0, y0, x1, y1, scale]: [f32; 9] = kani::any();
    let rect = Rect::from_min_max(pos2(l, t), pos2(r, b));
    let within = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let result = pixels(rect, within, scale);
    if let Some((screen, [_, _, width, height])) = result {
        assert!(screen.is_finite());
        assert!((1..=4096).contains(&width) && (1..=4096).contains(&height));
    }
    kani::cover!(result.is_some(), "both axes drawable");
    kani::cover!(result.is_none(), "no rectangle");
}
