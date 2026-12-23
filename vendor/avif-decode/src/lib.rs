//! Decoding AVIF images (AV1 + HEIF) straight to uncompressed pixels (RGBA, etc).
//! Decoding is done by [rav1d](https://lib.rs/crates/rav1d), a Rust port of dav1d, so there's no C library to build.
//!
//! (an older version of this library supports libaom instead)
use crate::color::MatrixCoefficients;
use crate::image::{Planes, write_alpha8, write_alpha16};
use crate::rav1d::Rav1dDecoder;
use imgref::ImgVec;
use rgb::*;
use std::collections::TryReserveError;
use std::io;

use quick_error::quick_error;

mod color;
mod image;
mod rav1d;

quick_error! {
    #[derive(Debug)]
    #[non_exhaustive]
    pub enum Error {
        Io(err: io::Error) {
            display("{}", err)
            from()
        }
        Rav1d(errno: u32) {
            display("rav1d error ({})", errno)
        }
        Avif(err: avif_parse::Error) {
            display("{}", err)
            from()
        }
        Yuv(err: yuv::YuvError) {
            display("{}", err)
            from()
        }
        Unsupported(msg: &'static str) {
            display("{}", msg)
        }
        InternalError(msg: &'static str) {
            display("{}", msg)
        }
    }
}

impl From<TryReserveError> for Error {
    fn from(_: TryReserveError) -> Self {
        Self::Io(io::ErrorKind::OutOfMemory.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub enum Image {
    Rgb8(ImgVec<Rgb<u8>>),
    Rgb16(ImgVec<Rgb<u16>>),
    Rgba8(ImgVec<Rgba<u8>>),
    Rgba16(ImgVec<Rgba<u16>>),
    Gray8(ImgVec<Gray<u8>>),
    Gray16(ImgVec<Gray<u16>>),
}

/// AVIF decoder + converter
pub struct Decoder {
    decoder: Rav1dDecoder,
    avif: avif_parse::AvifData,
}

impl Decoder {
    pub fn dimensions(&self) -> Result<(u32, u32)> {
        let meta = self.avif.primary_item_metadata()?;
        Ok((meta.max_frame_width.get(), meta.max_frame_height.get()))
    }
    #[inline(always)]
    pub fn from_avif(mut avif_file_data: &[u8]) -> Result<Self> {
        Self::from_reader(&mut avif_file_data)
    }

    #[inline]
    pub fn from_reader<R: io::Read + ?Sized>(avif_file_data_reader: &mut R) -> Result<Self> {
        let avif = avif_parse::read_avif(avif_file_data_reader)?;
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(8);
        Ok(Self {
            avif,
            decoder: Rav1dDecoder::new(threads)?,
        })
    }

    #[inline(never)]
    pub fn to_image(mut self) -> Result<(Image, u16, u16)> {
        convert_frame(
            &mut self.decoder,
            &self.avif.primary_item,
            None,
            self.avif.alpha_item.as_deref(),
            self.avif.premultiplied_alpha,
        )
    }
}

/// One persistent decoder per track so inter-frame references survive.
pub struct Sequence {
    color: Rav1dDecoder,
    alpha: Option<Rav1dDecoder>,
}
impl Sequence {
    pub fn new() -> Result<Self> {
        Ok(Self {
            color: Rav1dDecoder::new(4)?,
            alpha: None,
        })
    }
    pub fn frame(&mut self, sample: &[u8], alpha: Option<&[u8]>) -> Result<(Image, u16, u16)> {
        if alpha.is_some() && self.alpha.is_none() {
            self.alpha = Some(Rav1dDecoder::new(2)?);
        }
        convert_frame(&mut self.color, sample, self.alpha.as_mut(), alpha, false)
    }
}
fn convert_frame(
    decoder: &mut Rav1dDecoder,
    sample: &[u8],
    alpha_decoder: Option<&mut Rav1dDecoder>,
    mask: Option<&[u8]>,
    premultiplied: bool,
) -> Result<(Image, u16, u16)> {
    let has_alpha = mask.is_some();
    let color = decoder.decode_frame(sample)?;
    let mut img = match color.planes()? {
        Planes::YuvPlanes8 {
            y,
            u,
            v,
            chroma_sampling,
        } => color.yuv_to_rgb8(y, u, v, chroma_sampling, has_alpha)?,
        Planes::Mono8(y) => color.yuv_to_gray8(y, has_alpha)?,
        Planes::Mono16(y, depth) => color.yuv_to_gray16(y, depth, has_alpha)?,
        Planes::YuvPlanes16 {
            y,
            u,
            v,
            chroma_sampling,
            depth,
        } => color.yuv_to_rgb16(y, u, v, depth, chroma_sampling, has_alpha)?,
    };
    let (pri, trc) = color
        .seq_hdr()
        .map(|s| (s.pri as u16, s.trc as u16))
        .unwrap_or((2, 2));
    let color_mc = color
        .matrix_coefficients()
        .unwrap_or(MatrixCoefficients::Identity);

    if let Some(alpha_av1) = mask {
        let alpha = alpha_decoder.unwrap_or(decoder).decode_frame(alpha_av1)?;
        let range = alpha.range();
        if let Some(alpha_mc) = alpha
            .matrix_coefficients()
            .filter(|&mc| mc != MatrixCoefficients::Identity)
            && color_mc != alpha_mc
        {
            return Err(Error::Unsupported("alpha image has color info"));
        }
        match alpha.planes()? {
            Planes::YuvPlanes8 { y, .. } | Planes::Mono8(y) => {
                write_alpha8(&mut img, y, range, premultiplied)?;
            }
            Planes::YuvPlanes16 { y, depth, .. } | Planes::Mono16(y, depth) => {
                write_alpha16(&mut img, y, depth, range, premultiplied)?;
            }
        }
    } else if has_alpha {
        return Err(Error::InternalError("alpha item missing"));
    }
    Ok((img, pri, trc))
}
