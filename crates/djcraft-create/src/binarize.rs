//! Black-and-white conversion for the JB2 (lossless bilevel) profile: Otsu's global threshold
//! over luminance. Good for clean text scans; uneven lighting is better served by the colour
//! profile, which segments the page itself.

use djvu_rs::{Bitmap, Pixmap};

fn luma(px: &[u8]) -> u8 {
    match px {
        [r, g, b, ..] => ((u32::from(*r) * 299 + u32::from(*g) * 587 + u32::from(*b) * 114) / 1000) as u8,
        _ => 255,
    }
}

/// The Otsu threshold of a luminance histogram (pixels ≤ threshold are ink).
pub fn threshold(hist: &[u64; 256]) -> u8 {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return 127;
    }
    let sum_all: f64 = hist.iter().enumerate().map(|(i, &n)| i as f64 * n as f64).sum();
    let (mut w0, mut sum0, mut best, mut best_t) = (0u64, 0f64, -1f64, 127u8);
    for (t, &n) in hist.iter().enumerate() {
        w0 += n;
        if w0 == 0 {
            continue;
        }
        let w1 = total - w0;
        if w1 == 0 {
            break;
        }
        sum0 += t as f64 * n as f64;
        let m0 = sum0 / w0 as f64;
        let m1 = (sum_all - sum0) / w1 as f64;
        let between = w0 as f64 * w1 as f64 * (m0 - m1) * (m0 - m1);
        if between > best {
            best = between;
            best_t = t as u8;
        }
    }
    best_t
}

pub fn otsu(pm: &Pixmap) -> Bitmap {
    let mut hist = [0u64; 256];
    for px in pm.data.as_chunks::<4>().0 {
        if let Some(slot) = hist.get_mut(usize::from(luma(px))) {
            *slot += 1;
        }
    }
    let t = threshold(&hist);
    let mut bm = Bitmap::new(pm.width, pm.height);
    let w = pm.width as usize;
    for (i, px) in pm.data.as_chunks::<4>().0.iter().enumerate() {
        if luma(px) <= t {
            bm.set((i % w.max(1)) as u32, (i / w.max(1)) as u32, true);
        }
    }
    bm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_ink_from_paper() {
        let mut hist = [0u64; 256];
        hist[20] = 100;
        hist[235] = 900;
        let t = threshold(&hist);
        assert!((20..235).contains(&t));
    }

    #[test]
    fn dark_pixels_become_ink() {
        let mut pm = Pixmap::try_new(2, 1, 255, 255, 255, 255).unwrap();
        pm.data[0..4].copy_from_slice(&[0, 0, 0, 255]);
        let bm = otsu(&pm);
        assert!(bm.get(0, 0));
        assert!(!bm.get(1, 0));
    }
}
