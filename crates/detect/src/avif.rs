//! Decodes AVIF once with limits first: the image crate's AVIF decoder has no size limit, and it never
//! returns if the data holds no picture.

use dav1d::{Decoder, Error, Settings};
use mp4parse::{ParseStrictness, read_avif};

/// Whether the image holds a picture no wider or taller than `max_side`.
pub fn fits(data: &[u8], max_side: u32) -> bool {
    let Ok(avif) = read_avif(&mut &data[..], ParseStrictness::Normal) else { return false };
    let fits = |coded: &[u8]| picture_fits(coded, max_side);
    avif.primary_item_coded_data().is_some_and(fits)
        && avif.alpha_item_coded_data().is_none_or(|d| d.is_empty() || fits(d))
}

fn picture_fits(coded: &[u8], max_side: u32) -> bool {
    let mut settings = Settings::new();
    settings.set_n_threads(1);
    settings.set_max_frame_delay(1);
    settings.set_frame_size_limit(max_side.saturating_mul(max_side));
    let Ok(mut decoder) = Decoder::with_settings(&settings) else { return false };
    let mut pending = match decoder.send_data(coded.to_vec(), None, None, None) {
        Ok(()) => false,
        Err(Error::Again) => true,
        Err(_) => return false,
    };
    loop {
        match decoder.get_picture() {
            Ok(picture) => return picture.width() <= max_side && picture.height() <= max_side,
            Err(Error::Again) if pending => match decoder.send_pending_data() {
                Ok(()) => pending = false,
                Err(Error::Again) => {}
                Err(_) => return false,
            },
            // With one thread and all data sent, nothing more will come.
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn size_is_capped() {
        let sample = include_bytes!("../tests/data/picture.avif");
        assert!(fits(sample, 64));
        assert!(!fits(sample, 63));
        assert!(!fits(&sample[..sample.len() - 40], 64));
    }
}
