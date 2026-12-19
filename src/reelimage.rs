// =============================================================================
// EH3D-PHOENIX-PNP - src/reelimage.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the code in a picture.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The code of a reel label or of a board read from a picture: a PNG or a binary PGM is turned into one grey value for each pixel and given to the rxing crate (Apache-2.0), which reads
//! Data Matrix, QR, Code 128 and Code 39. The text it finds is data from the outside: [`crate::reelcode::parse`] limits it. Only with the feature `reel-image`.
//!
//! A Data Matrix is looked for from the middle of the picture, as a camera held over a label sees it: a code near a corner of a large picture may not be found.

use crate::error::Lang;
use crate::msg8::say;
use rxing::common::HybridBinarizer;
use rxing::{
    BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource, MultiFormatReader, Reader,
};
use std::collections::HashSet;

/// The most pixels of a picture that is read.
pub const MAX_PIXELS: usize = 4096 * 4096;

/// Why no text came out of a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFault {
    /// The bytes are not a PNG or a binary PGM that can be read.
    NotAPicture(String),
    /// The picture has no pixels or more than [`MAX_PIXELS`].
    Size,
    /// No code was found.
    NoCode,
}

impl ImageFault {
    /// The message in a language.
    pub fn localized(&self, lang: Lang) -> String {
        match self {
            ImageFault::NotAPicture(why) => say(
                lang,
                &[
                    "the picture cannot be read: {why}",
                    "no se puede leer la imagen: {why}",
                    "das Bild kann nicht gelesen werden: {why}",
                    "impossible de lire l'image : {why}",
                    "impossibile leggere l'immagine: {why}",
                    "画像を読み取れません：{why}",
                    "无法读取图片：{why}",
                    "não é possível ler a imagem: {why}",
                ],
                &[("why", why.clone())],
            ),
            ImageFault::Size => say(
                lang,
                &[
                    "the picture is empty or has more than {max} pixels",
                    "la imagen está vacía o tiene más de {max} píxeles",
                    "das Bild ist leer oder hat mehr als {max} Pixel",
                    "l'image est vide ou dépasse {max} pixels",
                    "l'immagine è vuota o ha più di {max} pixel",
                    "画像が空か、{max} ピクセルを超えています",
                    "图片为空或超过 {max} 像素",
                    "a imagem está vazia ou tem mais de {max} píxeis",
                ],
                &[("max", MAX_PIXELS.to_string())],
            ),
            ImageFault::NoCode => say(
                lang,
                &[
                    "no code was found in the picture",
                    "no se ha encontrado ningún código en la imagen",
                    "im Bild wurde kein Code gefunden",
                    "aucun code trouvé dans l'image",
                    "nessun codice trovato nell'immagine",
                    "画像にコードが見つかりません",
                    "图片中未找到任何代码",
                    "não foi encontrado nenhum código na imagem",
                ],
                &[],
            ),
        }
    }
}

/// A picture as one grey value for each pixel, by rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grey {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn check_size(width: u32, height: u32) -> Result<usize, ImageFault> {
    let n = (width as usize).saturating_mul(height as usize);
    if n == 0 || n > MAX_PIXELS {
        return Err(ImageFault::Size);
    }
    Ok(n)
}

fn grey_of_pgm(bytes: &[u8]) -> Result<Grey, ImageFault> {
    let bad = |why: &str| ImageFault::NotAPicture(why.to_string());
    let mut at = 2usize;
    let mut numbers = [0u32; 3];
    for slot in &mut numbers {
        // blanks and comments, then the digits
        loop {
            match bytes.get(at) {
                Some(b'#') => {
                    while bytes.get(at).is_some_and(|b| *b != b'\n') {
                        at += 1;
                    }
                }
                Some(b) if b.is_ascii_whitespace() => at += 1,
                _ => break,
            }
        }
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        *slot = std::str::from_utf8(&bytes[start..at])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("the header of the PGM is cut short"))?;
    }
    let [width, height, max] = numbers;
    if max != 255 {
        return Err(bad("only a PGM with 255 as the largest value is read"));
    }
    let n = check_size(width, height)?;
    let body = at + 1;
    let pixels = bytes
        .get(body..body.saturating_add(n))
        .ok_or_else(|| bad("the PGM is shorter than its header says"))?;
    Ok(Grey {
        width,
        height,
        pixels: pixels.to_vec(),
    })
}

fn grey_of_png(bytes: &[u8]) -> Result<Grey, ImageFault> {
    let bad = |e: png::DecodingError| ImageFault::NotAPicture(e.to_string());
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(bad)?;
    let (width, height) = (reader.info().width, reader.info().height);
    let n = check_size(width, height)?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).map_err(bad)?;
    buf.truncate(frame.buffer_size());
    let channels = frame.color_type.samples();
    if buf.len() != n * channels {
        return Err(ImageFault::NotAPicture(
            "the PNG has another number of bytes than its size".into(),
        ));
    }
    // a transparent pixel is read as white paper
    let pixels = buf
        .chunks_exact(channels)
        .map(|p| {
            let (grey, alpha) = match *p {
                [g] => (u32::from(g), 255),
                [g, a] => (u32::from(g), u32::from(a)),
                [r, g, b] => (luma(r, g, b), 255),
                [r, g, b, a] => (luma(r, g, b), u32::from(a)),
                _ => (255, 255),
            };
            ((grey * alpha + 255 * (255 - alpha)) / 255) as u8
        })
        .collect();
    Ok(Grey {
        width,
        height,
        pixels,
    })
}

fn luma(r: u8, g: u8, b: u8) -> u32 {
    (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000
}

/// The pixels of a PNG or of a binary PGM.
pub fn grey_of(bytes: &[u8]) -> Result<Grey, ImageFault> {
    if bytes.starts_with(b"P5") {
        grey_of_pgm(bytes)
    } else {
        grey_of_png(bytes)
    }
}

/// The text of the code in the picture.
pub fn decode(picture: &Grey) -> Result<String, ImageFault> {
    let n = check_size(picture.width, picture.height)?;
    if picture.pixels.len() != n {
        return Err(ImageFault::Size);
    }
    let formats: HashSet<BarcodeFormat> = [
        BarcodeFormat::DATA_MATRIX,
        BarcodeFormat::QR_CODE,
        BarcodeFormat::CODE_128,
        BarcodeFormat::CODE_39,
    ]
    .into_iter()
    .collect();
    let hints = DecodeHints {
        TryHarder: Some(true),
        PossibleFormats: Some(formats),
        ..DecodeHints::default()
    };
    let source = Luma8LuminanceSource::new(picture.pixels.clone(), picture.width, picture.height)
        .map_err(|_| ImageFault::Size)?;
    let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
    let found = MultiFormatReader::default()
        .decode_with_hints(&mut bitmap, &hints)
        .map_err(|_| ImageFault::NoCode)?;
    Ok(found.getText().to_string())
}

/// The text of the code in the bytes of a PNG or of a binary PGM.
pub fn read(bytes: &[u8]) -> Result<String, ImageFault> {
    decode(&grey_of(bytes)?)
}
