//! The sidecar v9 light levels (`scenes[].mean_luminance_nits`, `frames.luminance_nits`): when a
//! run that needs them re-analyzes, and what a v9 PQ sidecar must hold.

use super::sidecar::{is_dovi84_family, L1Sidecar, SidecarError, L1_SIDECAR_LUMINANCE_VERSION};

/// With `needed` (`SidecarExpectation::luminance`), a sidecar older than
/// [`L1_SIDECAR_LUMINANCE_VERSION`] is re-analyzed, and an HLG one is refused: re-analysis would
/// not add the light levels.
pub(super) fn check_luminance_need(sidecar: &L1Sidecar, needed: bool) -> Result<(), SidecarError> {
    if !needed {
        Ok(())
    } else if is_dovi84_family(sidecar.luminance_mapping()) {
        Err(SidecarError::HlgLuminance)
    } else if sidecar.version < L1_SIDECAR_LUMINANCE_VERSION {
        Err(SidecarError::NoLuminance(sidecar.version))
    } else {
        Ok(())
    }
}

/// From [`L1_SIDECAR_LUMINANCE_VERSION`] on, a PQ sidecar has a light level for every scene and
/// for each of the `covered` frames, each within 0 to 10000 nits.
pub(super) fn check_luminance_values(
    sidecar: &L1Sidecar,
    covered: u64,
) -> Result<(), SidecarError> {
    if sidecar.version < L1_SIDECAR_LUMINANCE_VERSION
        || is_dovi84_family(sidecar.luminance_mapping())
    {
        return Ok(());
    }
    let invalid = |reason: String| Err(SidecarError::Invalid(reason));
    let in_range = |nits: f64| (0.0..=10_000.0).contains(&nits);
    for (index, scene) in sidecar.scenes.iter().enumerate() {
        match scene.mean_luminance_nits {
            Some(nits) if in_range(nits) => {}
            Some(nits) => {
                return invalid(format!("scene {index} has a light level of {nits} nits"))
            }
            None => return invalid(format!("scene {index} has no mean light level")),
        }
    }
    let Some(frames) = &sidecar.frames else {
        return invalid(format!("v{} has no per-frame data", sidecar.version));
    };
    let light = &frames.luminance_nits;
    if light.len() as u64 != covered {
        return invalid(format!(
            "scenes cover {covered} frames but the per-frame light levels have {}",
            light.len()
        ));
    }
    if let Some((index, nits)) = light.iter().enumerate().find(|(_, &nits)| !in_range(nits)) {
        return invalid(format!("frame {index} has a light level of {nits} nits"));
    }
    Ok(())
}
