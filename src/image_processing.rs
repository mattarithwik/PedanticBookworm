use crate::error::AppError;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader};

pub struct NormalizedImage {
    pub data_url: String,
}
pub fn normalize(
    bytes: &[u8],
    max_bytes: usize,
    max_pixels: u64,
) -> Result<NormalizedImage, AppError> {
    if bytes.len() > max_bytes {
        return Err(AppError::PayloadTooLarge(
            "The image exceeds the upload limit.",
        ));
    }
    let format = image::guess_format(bytes).map_err(|_| {
        AppError::UnsupportedMedia("Only JPEG, PNG, and WebP images are supported.")
    })?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return Err(AppError::UnsupportedMedia(
            "Only JPEG, PNG, and WebP images are supported.",
        ));
    }
    let reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| AppError::Unprocessable("That is not a usable bookshelf photograph."))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| AppError::Unprocessable("That is not a usable bookshelf photograph."))?;
    let (encoded_width, encoded_height) = decoder.dimensions();
    if u64::from(encoded_width) * u64::from(encoded_height) > max_pixels {
        return Err(AppError::Unprocessable("That image has unsafe dimensions."));
    }
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|_| AppError::Unprocessable("That is not a usable bookshelf photograph."))?;
    image.apply_orientation(orientation);
    let (width, height) = image.dimensions();
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(AppError::Unprocessable("That image has unsafe dimensions."));
    }
    let longest = width.max(height);
    if longest > 6000 {
        let scale = 6000.0 / longest as f32;
        image = image.resize(
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
            image::imageops::FilterType::Lanczos3,
        );
    }
    let mut encoded = Vec::new();
    let output = match format {
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::WebP => image::ImageFormat::WebP,
        _ => {
            return Err(AppError::UnsupportedMedia(
                "Only JPEG, PNG, and WebP images are supported.",
            ));
        }
    };
    image
        .write_to(&mut std::io::Cursor::new(&mut encoded), output)
        .map_err(|_| AppError::Internal)?;
    let mime = match format {
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Png => "image/png",
        ImageFormat::WebP => "image/webp",
        _ => {
            return Err(AppError::UnsupportedMedia(
                "Only JPEG, PNG, and WebP images are supported.",
            ));
        }
    };
    Ok(NormalizedImage {
        data_url: format!("data:{mime};base64,{}", STANDARD.encode(encoded)),
    })
}
