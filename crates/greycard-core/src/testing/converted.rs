// SPDX-License-Identifier: GPL-3.0-or-later
//! A raw and the DNG a converter made of it, in small, for what reads
//! the one against the other: a mosaic of made-up samples with levels,
//! a body, an ISO, and a capture time, and on the DNG the converter's
//! own tags. Both are written as DNGs; one saved under a camera maker's
//! extension reads as that maker's raw, since its name says what it is.

use ::rawler::cfa::{CFA, PlaneColor};
use ::rawler::decoders::Camera;
use ::rawler::dng::writer::DngWriter;
use ::rawler::dng::{
    CompressionParams, CropMode, DNG_VERSION_V1_4, DngCompression, DngPhotometricConversion,
};
use ::rawler::formats::tiff::SRational;
use ::rawler::pixarray::PixU16;
use ::rawler::rawimage::{
    BlackLevel, CFAConfig, RawImage, RawPhotometricInterpretation, WhiteLevel,
};
use ::rawler::tags::{DngTag, ExifTag};

/// One of the two files.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub body: (&'static str, &'static str),
    pub iso: u16,
    pub taken: &'static str,
    pub black: u16,
    pub white: u16,
    /// What every sample is multiplied by: one but in a file that did
    /// not keep the raw's numbers.
    pub scale: f32,
    /// `BaselineExposure`, stops.
    pub baseline: Option<f32>,
    pub software: Option<&'static str>,
    /// `OriginalRawFileName`.
    pub original: Option<&'static str>,
}

impl File {
    /// A raw as its camera wrote it.
    pub const RAW: File = File {
        body: ("Synthetic", "Taught"),
        iso: 100,
        taken: "2026:09:02 08:00:00",
        black: 512,
        white: 14008,
        scale: 1.0,
        baseline: None,
        software: None,
        original: None,
    };

    /// The DNG Adobe's converter makes of it, saying `original`.
    pub const fn dng(original: &'static str) -> File {
        File {
            white: 16384,
            baseline: Some(0.43),
            software: Some("Adobe DNG Converter 19.0 (Windows)"),
            original: Some(original),
            ..File::RAW
        }
    }

    /// The file's bytes, a 24 by 18 mosaic.
    pub fn bytes(&self) -> Vec<u8> {
        let (w, h) = (24usize, 18usize);
        let data = (0..w * h)
            .map(|i| (f32::from(600 + (i as u16 * 97) % 9000) * self.scale) as u16)
            .collect();
        let cfa = CFA::new("RGGB");
        let mut camera = Camera::new();
        camera.make = self.body.0.into();
        camera.model = self.body.1.into();
        camera.clean_make = camera.make.clone();
        camera.clean_model = camera.model.clone();
        camera.cfa = cfa.clone();
        let raw = RawImage::new(
            camera,
            PixU16::new_with(data, w, h),
            1,
            [1.0, 1.0, 1.0, f32::NAN],
            RawPhotometricInterpretation::Cfa(CFAConfig::new(&cfa, &PlaneColor::default())),
            Some(BlackLevel::new(&[self.black], 1, 1, 1)),
            Some(WhiteLevel::new(vec![u32::from(self.white)])),
            false,
        );
        let mut file = std::io::Cursor::new(Vec::new());
        let mut dng = DngWriter::new(&mut file, DNG_VERSION_V1_4).expect("a writer");
        let mut main = dng.subframe_on_root(0);
        main.raw_image(
            &raw,
            CropMode::None,
            DngCompression::Uncompressed,
            DngPhotometricConversion::Original,
            &CompressionParams::default(),
        )
        .expect("the raw image written");
        main.finalize().expect("the raw image's IFD");
        dng.load_base_tags(&raw).expect("the base tags");
        let exif = dng.exif_ifd_mut();
        exif.add_tag(ExifTag::DateTimeOriginal, self.taken);
        exif.add_tag(ExifTag::ISOSpeedRatings, self.iso);
        let root = dng.root_ifd_mut();
        if let Some(stops) = self.baseline {
            root.add_tag(
                DngTag::BaselineExposure,
                SRational::new((stops * 100.0).round() as i32, 100),
            );
        }
        if let Some(software) = self.software {
            root.add_tag(ExifTag::Software, software);
        }
        if let Some(original) = self.original {
            root.add_tag(DngTag::OriginalRawFileName, original);
        }
        dng.close().expect("the DNG closed");
        file.into_inner()
    }
}
