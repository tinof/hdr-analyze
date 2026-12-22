//! ETSI GS CCM 001 v1.1.1 integer-arithmetic Profile 8.4 composer (§5.4.2.2–5.4.2.3).

use anyhow::{ensure, Context, Result};
use dolby_vision::rpu::rpu_data_mapping::{DoviReshapingCurve, RpuDataMapping};
use dovi84_composer::COEFFICIENT_LOG2_DENOM;

pub(super) fn cumulative_pivots(curve: &DoviReshapingCurve) -> Vec<i64> {
    let mut sum = 0_i64;
    curve
        .pivots
        .iter()
        .map(|&delta| {
            sum += i64::from(delta);
            sum
        })
        .collect()
}

fn fixed_point(int: i64, frac: u64) -> i128 {
    (i128::from(int) << COEFFICIENT_LOG2_DENOM) + i128::from(frac)
}

/// The spec composer in its integer arithmetic (§5.4.2.2–5.4.2.3), BL bit depth 10.
pub struct SpecComposer {
    pub(super) luma_pivots: Vec<i64>,
    /// Per piece, the polynomial coefficients in fixed point.
    poly: Vec<Vec<i128>>,
    pub(super) chroma_pivots: [Vec<i64>; 2],
    /// Per chroma component: MMR order, constant and `coef[order][term]` in fixed point.
    mmr: [(usize, i128, [[i128; 7]; 3]); 2],
}

const BL_BIT_DEPTH: u32 = 10;
const OUTPUT_SHIFT: u32 = 4 + COEFFICIENT_LOG2_DENOM;
/// 1.0 of the composer's 16-bit output.
pub const OUTPUT_ONE: f32 = 65536.0;

impl SpecComposer {
    pub fn new(mapping: &RpuDataMapping) -> Result<Self> {
        let luma = &mapping.curves[0];
        let poly_curve = luma.polynomial.as_ref().context("luma is not polynomial")?;
        let mut poly = Vec::new();
        for (piece, order_minus1) in poly_curve.poly_order_minus1.iter().enumerate() {
            let order = *order_minus1 as usize + 1;
            ensure!(
                order <= 2,
                "polynomial order {order} above 2 is not handled"
            );
            poly.push(
                (0..=order)
                    .map(|i| {
                        fixed_point(
                            poly_curve.poly_coef_int[piece][i],
                            poly_curve.poly_coef[piece][i],
                        )
                    })
                    .collect(),
            );
        }
        let mut mmr = [(0, 0, [[0; 7]; 3]); 2];
        for (slot, component) in mmr.iter_mut().zip([1, 2]) {
            let curve = mapping.curves[component]
                .mmr
                .as_ref()
                .context("chroma is not MMR")?;
            ensure!(
                curve.mmr_order_minus1.len() == 1,
                "Profile 8.4 chroma MMR has one piece"
            );
            let order = usize::from(curve.mmr_order_minus1[0]) + 1;
            let mut coef = [[0; 7]; 3];
            for (o, row) in coef.iter_mut().enumerate().take(order) {
                for (term, value) in row.iter_mut().enumerate() {
                    *value =
                        fixed_point(curve.mmr_coef_int[0][o][term], curve.mmr_coef[0][o][term]);
                }
            }
            *slot = (
                order,
                fixed_point(curve.mmr_constant_int[0], curve.mmr_constant[0]),
                coef,
            );
        }
        Ok(Self {
            luma_pivots: cumulative_pivots(luma),
            poly,
            chroma_pivots: [
                cumulative_pivots(&mapping.curves[1]),
                cumulative_pivots(&mapping.curves[2]),
            ],
            mmr,
        })
    }

    fn clamp_to(pivots: &[i64], s: i64) -> i64 {
        s.clamp(pivots[0], pivots[pivots.len() - 1])
    }

    fn finish(rr: i128) -> u16 {
        (rr.max(0) >> OUTPUT_SHIFT).min(0xffff) as u16
    }

    /// §5.4.2.3.2: the mapped luma of one BL code, 16-bit.
    pub fn luma(&self, code: u16) -> u16 {
        let s = Self::clamp_to(&self.luma_pivots, i64::from(code));
        // §5.4.2.2: the first piece whose upper pivot lies above s; the last one otherwise.
        let pieces = self.poly.len();
        let piece = (0..pieces)
            .find(|&k| s < self.luma_pivots[k + 1])
            .unwrap_or(pieces - 1);
        let mut vv = 0_i128;
        let mut ss = 1_i128;
        let mut shift = 2 * BL_BIT_DEPTH;
        for coef in &self.poly[piece] {
            vv += coef * (ss << shift);
            ss *= i128::from(s);
            shift = shift.saturating_sub(BL_BIT_DEPTH);
        }
        Self::finish(vv)
    }

    /// §5.4.2.3.3: the mapped Cb (`component` 0) or Cr (1) of one chroma sample, 16-bit, from
    /// the down-sampled luma `s0` and the BL chroma `s1`, `s2`.
    pub fn chroma(&self, component: usize, s0: u16, s1: u16, s2: u16) -> u16 {
        let s0 = i128::from(Self::clamp_to(&self.luma_pivots, i64::from(s0)));
        let s1 = i128::from(Self::clamp_to(&self.chroma_pivots[0], i64::from(s1)));
        let s2 = i128::from(Self::clamp_to(&self.chroma_pivots[1], i64::from(s2)));
        let up = 20 - BL_BIT_DEPTH;
        let mut tt = [0_i128; 22];
        tt[0] = 1 << 20;
        tt[1] = s0 << up;
        tt[2] = s1 << up;
        tt[3] = s2 << up;
        // 20 − 2·BL_bit_depth is 0 at 10 bits.
        tt[4] = s0 * s1;
        tt[5] = s0 * s2;
        tt[6] = s1 * s2;
        tt[7] = (tt[4] * tt[3]) >> 20;
        tt[8] = s0 * s0;
        tt[9] = s1 * s1;
        tt[10] = s2 * s2;
        tt[11] = (tt[4] * tt[4]) >> 20;
        tt[12] = (tt[5] * tt[5]) >> 20;
        tt[13] = (tt[6] * tt[6]) >> 20;
        tt[14] = (tt[7] * tt[7]) >> 20;
        tt[15] = (tt[1] * tt[8]) >> 20;
        tt[16] = (tt[2] * tt[9]) >> 20;
        tt[17] = (tt[3] * tt[10]) >> 20;
        tt[18] = (tt[4] * tt[11]) >> 20;
        tt[19] = (tt[5] * tt[12]) >> 20;
        tt[20] = (tt[6] * tt[13]) >> 20;
        tt[21] = (tt[7] * tt[14]) >> 20;
        let (order, constant, coef) = &self.mmr[component];
        let mut rr = constant * tt[0];
        for (o, row) in coef.iter().enumerate().take(*order) {
            for (term, c) in row.iter().enumerate() {
                rr += c * tt[1 + o * 7 + term];
            }
        }
        Self::finish(rr)
    }
}
