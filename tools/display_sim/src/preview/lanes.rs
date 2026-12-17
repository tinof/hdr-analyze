//! One variant's frame on one panel, the work of one thread (`render::Renderer::lanes`): the
//! open control (`open`), and with the trim preview its three stages (`proxy::map_staged`),
//! measured before any SDR encoding, with the target frame and SDR tile of a sample frame.

use anyhow::Result;

use crate::curves::{Display, Mapping, Metadata};
use crate::preview::convert::LinearFrame;
use crate::preview::image;
use crate::preview::matching::FrameRef;
use crate::preview::open::{map_frame, MappedFrame};
use crate::preview::proxy::{map_staged, Excursions, Keep, Stages, TrimStep};
use crate::preview::stats::{Deltas, FrameStats};
use crate::preview::Plan;

/// One variant's frame on one panel under one model.
pub struct Lane {
    /// The curve's input: the written L1 (open) or the proxy L1 (trim preview).
    pub metadata: Metadata,
    pub stats: FrameStats,
    /// A sample frame's 16-bit PQ PNG and its channels clipped at 10,000 nits.
    pub target: Option<(Vec<u8>, u64)>,
    pub tile: Option<Vec<[u8; 3]>>,
    pub y: Option<Vec<f64>>,
    pub proxy: Option<ProxyLane>,
}

/// What the trim preview adds to its lane.
pub struct ProxyLane {
    /// The applied L8; `None`: no matching L8.
    pub step: Option<TrimStep>,
    /// The L3 stage minus the open control.
    pub l3: Deltas,
    /// The trim preview minus the L3 stage.
    pub l8: Deltas,
    pub excursions: Excursions,
    /// A sample frame's open-control and L3-stage luminance, for the effect images.
    pub open_y: Option<Vec<f64>>,
    pub l3_y: Option<Vec<f64>>,
}

/// One variant's lanes on one panel: the open control and the trim preview, as the mode
/// renders them.
pub struct VariantLanes {
    pub open: Option<Lane>,
    pub proxy: Option<Lane>,
}

/// Statistics, and for a sample frame (`factor`) the target frame and SDR tile.
fn finish(
    frame: &LinearFrame,
    mut mapped: MappedFrame,
    metadata: Metadata,
    display: &Display,
    factor: Option<usize>,
) -> Result<Lane> {
    let stats = FrameStats::of(&mut mapped, display);
    let (target, tile) = match (factor, mapped.rgb.take()) {
        (Some(factor), Some(rgb)) => (
            Some(image::pq_png(frame.width, frame.height, &rgb)?),
            Some(image::sdr_tile(
                frame.width,
                frame.height,
                &rgb,
                display.panel_peak_nits,
                factor,
            )),
        ),
        _ => (None, None),
    };
    Ok(Lane {
        metadata,
        stats,
        target,
        tile,
        y: mapped.y,
        proxy: None,
    })
}

/// The open control alone.
pub fn open_lane(
    plan: &Plan,
    frame: &LinearFrame,
    metadata: Metadata,
    display: &Display,
    factor: Option<usize>,
) -> Result<Lane> {
    let mapping = Mapping::new(plan.curve, display, &metadata)?;
    let mapped = map_frame(frame, &plan.crop, &mapping, display, factor.is_some());
    finish(frame, mapped, metadata, display, factor)
}

/// Every lane of one variant on panel `panel`.
pub fn variant_lanes(
    plan: &Plan,
    at: FrameRef,
    frame: &LinearFrame,
    variant: usize,
    panel: usize,
    factor: Option<usize>,
) -> Result<VariantLanes> {
    let display = &plan.displays[panel];
    let open_metadata = plan.variant_metadata(variant, at.shot);
    if !plan.mode.proxy() {
        return Ok(VariantLanes {
            open: Some(open_lane(plan, frame, open_metadata, display, factor)?),
            proxy: None,
        });
    }
    let setting = plan.proxy_setting(variant, at.shot);
    let proxy_metadata = setting.l1.metadata();
    let open_mapping = Mapping::new(plan.curve, display, &open_metadata)?;
    let l3_mapping = (proxy_metadata != open_metadata)
        .then(|| Mapping::new(plan.curve, display, &proxy_metadata))
        .transpose()?;
    let sample = factor.is_some();
    let stages = Stages {
        open: &open_mapping,
        l3: l3_mapping.as_ref(),
        step: setting.steps[panel],
    };
    let keep = Keep {
        open_rgb: sample && plan.mode.open(),
        y: sample,
        full_rgb: sample,
    };
    let mut staged = map_staged(frame, &plan.crop, &stages, display, keep);
    let l3_stats = FrameStats::of(&mut staged.l3, display);
    let mut open = finish(frame, staged.open, open_metadata, display, factor)?;
    let mut proxy = finish(frame, staged.full, proxy_metadata, display, factor)?;
    let open_y = if plan.mode.open() {
        open.y.clone()
    } else {
        open.y.take()
    };
    proxy.proxy = Some(ProxyLane {
        step: stages.step,
        l3: Deltas::between(&l3_stats, &open.stats),
        l8: Deltas::between(&proxy.stats, &l3_stats),
        excursions: staged.excursions,
        open_y,
        l3_y: staged.l3.y.take(),
    });
    Ok(VariantLanes {
        open: plan.mode.open().then_some(open),
        proxy: Some(proxy),
    })
}
