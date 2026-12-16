//! Colour conversions between Hydrogen's hue/saturation and device formats.

/// hs (h 0-360, s 0-100) at full value -> RGB 0-255.
pub fn hs_to_rgb(h: f64, s: f64) -> (u8, u8, u8) {
    let s = (s / 100.0).clamp(0.0, 1.0);
    let h = h.rem_euclid(360.0) / 60.0;
    let c = s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = 1.0 - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let f = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (f(r), f(g), f(b))
}

/// RGB -> hs (value is dropped; brightness is separate).
pub fn rgb_to_hs(r: u8, g: u8, b: u8) -> (f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max * 100.0 };
    (round1(h), round1(s))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn gamma(c: f64) -> f64 {
    if c > 0.04045 { ((c + 0.055) / 1.055).powf(2.4) } else { c / 12.92 }
}

fn inv_gamma(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// RGB -> CIE xy (sRGB / D65), as used by Zigbee lights.
pub fn rgb_to_xy(r: u8, g: u8, b: u8) -> (f64, f64) {
    let (r, g, b) = (gamma(r as f64 / 255.0), gamma(g as f64 / 255.0), gamma(b as f64 / 255.0));
    let x = r * 0.4124 + g * 0.3576 + b * 0.1805;
    let y = r * 0.2126 + g * 0.7152 + b * 0.0722;
    let z = r * 0.0193 + g * 0.1192 + b * 0.9505;
    let sum = x + y + z;
    if sum == 0.0 {
        return (0.3127, 0.3290);
    }
    ((x / sum * 10000.0).round() / 10000.0, (y / sum * 10000.0).round() / 10000.0)
}

/// CIE xy -> RGB at full brightness.
pub fn xy_to_rgb(x: f64, y: f64) -> (u8, u8, u8) {
    if y <= 0.0 {
        return (255, 255, 255);
    }
    let big_y = 1.0;
    let big_x = big_y / y * x;
    let big_z = big_y / y * (1.0 - x - y);
    let r = big_x * 3.2406 - big_y * 1.5372 - big_z * 0.4986;
    let g = -big_x * 0.9689 + big_y * 1.8758 + big_z * 0.0415;
    let b = big_x * 0.0557 - big_y * 0.2040 + big_z * 1.0570;
    let max = r.max(g).max(b).max(1e-9);
    let f = |v: f64| (inv_gamma((v / max).max(0.0)) * 255.0).round().clamp(0.0, 255.0) as u8;
    (f(r), f(g), f(b))
}

pub fn mired_to_kelvin(m: f64) -> f64 {
    if m <= 0.0 { 0.0 } else { (1_000_000.0 / m).round() }
}

pub fn kelvin_to_mired(k: f64) -> f64 {
    if k <= 0.0 { 0.0 } else { (1_000_000.0 / k).round() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hs_rgb_roundtrip() {
        assert_eq!(hs_to_rgb(0.0, 100.0), (255, 0, 0));
        assert_eq!(hs_to_rgb(120.0, 100.0), (0, 255, 0));
        assert_eq!(hs_to_rgb(0.0, 0.0), (255, 255, 255));
        let (h, s) = rgb_to_hs(255, 128, 0);
        assert!((h - 30.1).abs() < 0.5 && (s - 100.0).abs() < 0.1);
    }

    #[test]
    fn xy_roundtrip() {
        let (x, y) = rgb_to_xy(255, 0, 0);
        assert!((x - 0.64).abs() < 0.01 && (y - 0.33).abs() < 0.01);
        let (r, g, b) = xy_to_rgb(x, y);
        assert!(r > 250 && g < 10 && b < 10);
    }

    #[test]
    fn mireds() {
        assert_eq!(mired_to_kelvin(370.0), 2703.0);
        assert_eq!(kelvin_to_mired(2700.0), 370.0);
    }
}
