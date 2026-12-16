//! Reading the colors of the token file, which are written in OKLCH, into the
//! sRGB that the renderer takes.

/// A color in sRGB, each part from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Srgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Parses `oklch(L C H)` or `oklch(L C H / A)`, with plain numbers.
pub fn parse(text: &str) -> Option<Srgb> {
    let inner = text.trim().strip_prefix("oklch(")?.strip_suffix(')')?;
    let (color, alpha) = match inner.split_once('/') {
        Some((color, alpha)) => (color, alpha.trim().parse::<f32>().ok()?),
        None => (inner, 1.),
    };
    let mut parts = color
        .split_whitespace()
        .map(|part| part.parse::<f32>().ok());
    let (lightness, chroma, hue) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    Some(to_srgb(lightness, chroma, hue, alpha))
}

/// Converts through OKLab and linear sRGB. A color outside sRGB is clipped,
/// which is what browsers do with these tokens on an sRGB display.
fn to_srgb(lightness: f32, chroma: f32, hue_degrees: f32, alpha: f32) -> Srgb {
    let hue = hue_degrees.to_radians();
    let (a, b) = (chroma * hue.cos(), chroma * hue.sin());

    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);

    let red = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let green = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let blue = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;

    Srgb {
        r: encode(red),
        g: encode(green),
        b: encode(blue),
        a: alpha,
    }
}

/// The sRGB transfer function, from linear light to the encoded value.
fn encode(linear: f32) -> f32 {
    let linear = linear.clamp(0., 1.);
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(color: Srgb) -> [u8; 3] {
        [color.r, color.g, color.b].map(|part| (part * 255.).round() as u8)
    }

    #[test]
    fn white_black_and_grey() {
        assert_eq!(parse("oklch(1 0 0)").map(bytes), Some([255, 255, 255]));
        assert_eq!(parse("oklch(0 0 0)").map(bytes), Some([0, 0, 0]));
        // The grey halfway in lightness, as CSS Color 4 computes it.
        assert_eq!(parse("oklch(0.5 0 0)").map(bytes), Some([99, 99, 99]));
    }

    #[test]
    fn the_primaries_come_back() {
        // The OKLCH coordinates of sRGB red, green and blue.
        assert_eq!(
            parse("oklch(0.62796 0.25768 29.234)").map(bytes),
            Some([255, 0, 0])
        );
        assert_eq!(
            parse("oklch(0.86644 0.29483 142.495)").map(bytes),
            Some([0, 255, 0])
        );
        assert_eq!(
            parse("oklch(0.45201 0.31321 264.052)").map(bytes),
            Some([0, 0, 255])
        );
    }

    #[test]
    fn alpha_is_read() {
        let scrim = parse("oklch(0 0 0 / 0.4)").expect("a color with alpha");
        assert_eq!(scrim.a, 0.4);
        assert_eq!(parse("oklch(1 0 0)").map(|color| color.a), Some(1.));
    }

    #[test]
    fn what_is_not_oklch_is_refused() {
        for text in [
            "#fff",
            "oklch(1 0)",
            "oklch(1 0 0 0)",
            "oklch(a b c)",
            "rgb(0 0 0)",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
