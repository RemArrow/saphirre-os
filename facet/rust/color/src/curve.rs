// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How the numbers in a picture relate to light, in nits (candela per square meter).
use crate::matrix::Vector;
use crate::RESOLUTION;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Srgb,
    Linear,
    PerceptualQuantizer,
    Gamma22,
    Bt1886,
    Hlg,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TransferFunction {
    pub kind: Kind,
    /// What the encoded values 0 and 1 stand for.
    pub min: f64,
    pub max: f64,
}

/// The weights of red, green and blue in the brightness of a BT.2020 color.
const BT2020_LUMA: Vector = [0.2627, 0.6780, 0.0593];

mod pq {
    pub const C1: f64 = 0.8359375;
    pub const C2: f64 = 18.8515625;
    pub const C3: f64 = 18.6875;
    pub const M1: f64 = 0.1593017578125;
    pub const M2: f64 = 78.84375;
}

mod hlg {
    pub const A: f64 = 0.17883277;
    pub const B: f64 = 0.28466892;
    pub const C: f64 = 0.55991073;
}

const BT1886_GAMMA: f64 = 2.4;

impl PartialEq for TransferFunction {
    /// The higher the maximum, the larger the rounding errors, and the less they are seen.
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && (other.min - self.min).abs() < RESOLUTION && (other.max - self.max).abs() < RESOLUTION * self.max
    }
}

impl Kind {
    pub fn default_min(self) -> f64 {
        match self {
            Kind::Srgb | Kind::Gamma22 | Kind::Linear => 0.2,
            Kind::Bt1886 => 0.01,
            Kind::PerceptualQuantizer | Kind::Hlg => 0.005,
        }
    }

    pub fn default_max(self) -> f64 {
        match self {
            Kind::Srgb | Kind::Gamma22 | Kind::Linear => 80.0,
            Kind::Bt1886 => 100.0,
            Kind::PerceptualQuantizer => 10_000.0,
            Kind::Hlg => 1000.0,
        }
    }

    /// How bright the white of a normal window is.
    pub fn default_reference(self) -> f64 {
        match self {
            Kind::PerceptualQuantizer | Kind::Hlg => 203.0,
            Kind::Srgb | Kind::Gamma22 | Kind::Linear => 80.0,
            Kind::Bt1886 => 100.0,
        }
    }
}

impl TransferFunction {
    pub fn new(kind: Kind) -> Self { TransferFunction { kind, min: kind.default_min(), max: kind.default_max() } }

    /// Whether the darkest value is a plain offset in light. With BT.1886 and HLG it is part of the encoding and bends the curve.
    pub fn has_linear_min(&self) -> bool { !matches!(self.kind, Kind::Bt1886 | Kind::Hlg) }

    /// Light, from 0 to 1 between the darkest and the brightest value.
    fn normalize(&self, nits: f64) -> f64 { (nits - self.min) / (self.max - self.min) }
    fn expand(&self, light: f64) -> f64 { light * (self.max - self.min) + self.min }

    /// BT.1886: how much the light is scaled, and how much is added to the encoded value.
    pub fn bt1886(&self) -> (f64, f64) {
        let (black, white) = (self.min.powf(1.0 / BT1886_GAMMA), self.max.powf(1.0 / BT1886_GAMMA));
        ((white - black).powf(BT1886_GAMMA), black / (white - black))
    }

    fn hlg_gamma(&self) -> f64 { 1.2 + 0.42 * (self.max / 1000.0).log10() }

    /// HLG: how much is added to the encoded value, so that 0 becomes the darkest one.
    pub fn hlg_beta(&self) -> f64 { (3.0 * (self.min / self.max).powf(1.0 / self.hlg_gamma())).sqrt() }

    /// What the programs of the graphics card need to know about this curve.
    pub fn parameters(&self) -> [f64; 2] {
        match self.kind {
            Kind::Bt1886 => {
                let (scale, offset) = self.bt1886();
                [offset, scale]
            }
            Kind::Hlg => [self.hlg_beta(), self.max],
            _ => [self.min, self.max - self.min],
        }
    }

    fn hlg_to_light(&self, encoded: f64) -> f64 {
        if encoded <= 0.5 { self.max * encoded * encoded / 3.0 } else { self.max * (((encoded - hlg::C) / hlg::A).exp() + hlg::B) / 12.0 }
    }
    fn hlg_from_light(&self, nits: f64) -> f64 {
        let light = (nits / self.max).clamp(0.0, 1.0);
        if light <= 1.0 / 12.0 { (3.0 * light).sqrt() } else { hlg::A * (12.0 * light - hlg::B).ln() + hlg::C }
    }

    /// From the encoded value of one channel to nits. HLG mixes the channels; here all three are taken to be the same.
    pub fn decode(&self, encoded: f64) -> f64 {
        match self.kind {
            Kind::Srgb if encoded < 0.04045 => self.expand(at_least(encoded / 12.92, 0.0)),
            Kind::Srgb => self.expand(((encoded + 0.055) / 1.055).powf(12.0 / 5.0).clamp(0.0, 1.0)),
            Kind::Gamma22 => self.expand(encoded.powf(2.2)),
            Kind::Linear => self.expand(encoded),
            Kind::PerceptualQuantizer => {
                let powered = encoded.powf(1.0 / pq::M2);
                self.expand((at_least(powered - pq::C1, 0.0) / (pq::C2 - pq::C3 * powered)).powf(1.0 / pq::M1))
            }
            Kind::Bt1886 => {
                let (scale, offset) = self.bt1886();
                scale * at_least(encoded + offset, 0.0).powf(BT1886_GAMMA)
            }
            Kind::Hlg => self.decode_color([encoded; 3])[0],
        }
    }

    /// From nits to the encoded value of one channel. For HLG as in [`Self::decode`].
    pub fn encode(&self, nits: f64) -> f64 {
        match self.kind {
            Kind::Srgb => match self.normalize(nits) {
                light if light < 0.0031308 => at_least(light * 12.92, 0.0),
                light => (light.powf(5.0 / 12.0) * 1.055 - 0.055).clamp(0.0, 1.0),
            },
            Kind::Gamma22 => self.normalize(nits).clamp(0.0, 1.0).powf(1.0 / 2.2),
            Kind::Linear => self.normalize(nits),
            Kind::PerceptualQuantizer => {
                let powered = self.normalize(nits).clamp(0.0, 1.0).powf(pq::M1);
                ((pq::C1 + pq::C2 * powered) / (1.0 + pq::C3 * powered)).powf(pq::M2)
            }
            Kind::Bt1886 => {
                let (scale, offset) = self.bt1886();
                at_least(nits / scale, 0.0).powf(1.0 / BT1886_GAMMA) - offset
            }
            Kind::Hlg => self.encode_color([nits; 3])[0],
        }
    }

    pub fn decode_color(&self, encoded: Vector) -> Vector {
        if self.kind != Kind::Hlg {
            return encoded.map(|c| self.decode(c));
        }
        let (gamma, beta) = (self.hlg_gamma(), self.hlg_beta());
        let scene = encoded.map(|c| single(self.hlg_to_light(single(single(single(1.0 - beta) * c) + single(beta)).max(0.0))));
        // What the camera saw is made for the brightness of this display.
        let factor = single(1.0 / self.max.powf(gamma - 1.0) * luma(scene).powf(gamma - 1.0));
        scene.map(|c| single(c * factor))
    }

    pub fn encode_color(&self, nits: Vector) -> Vector {
        if self.kind != Kind::Hlg {
            return nits.map(|c| self.encode(c));
        }
        let (gamma, beta) = (self.hlg_gamma(), self.hlg_beta());
        let alpha = 1.0 / self.max.powf(gamma - 1.0);
        let factor = single(at_least(luma(nits) / alpha, 0.0001).powf((1.0 - gamma) / gamma));
        let scene = nits.map(|c| single(single(factor * c) / single(alpha)));
        scene.map(|c| single(single(single(self.hlg_from_light(c)) - single(beta)) / single(1.0 - beta)))
    }
}

/// Rounds to single precision. Graphics cards do that with everything. For HLG, the result differs enough to be seen in
/// the last bit of some colors, and whether a picture goes through the graphics card or the display must not matter.
fn single(value: f64) -> f64 { f64::from(value as f32) }

/// Unlike [`f64::max`], this keeps what is not a number, as the original does.
fn at_least(value: f64, low: f64) -> f64 { if value < low { low } else { value } }

fn luma(color: Vector) -> f64 { color.iter().zip(BT2020_LUMA).map(|(c, weight)| c * weight).sum() }
