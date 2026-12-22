//! Which pictures a sidecar's analysis measured: every one, or only the keyframes of a studio's
//! shots and the shots that need more (`hdr_analyzer_mvp --light`, docs/FORMAT_COMPATIBILITY.md).

use super::sidecar::{L1Sidecar, SidecarError, L1_SIDECAR_MAX_VERSION};

/// The sidecar of `hdr_analyzer_mvp --light`. Most of its per-frame values repeat the nearest
/// measured picture, so it has a version of its own and only a run that asked for it reads it.
pub const L1_SIDECAR_LIGHT_VERSION: u32 = 10;

/// `analysis.sampling` of that sidecar.
pub const LIGHT_SAMPLING: &str = "studio-keyframes-v1";

impl L1Sidecar {
    fn sampling(&self) -> Option<&str> {
        self.analysis
            .as_ref()
            .and_then(|analysis| analysis.sampling.as_deref())
    }

    /// Whether only a part of the pictures was measured.
    pub fn is_light(&self) -> bool {
        self.sampling().is_some()
    }
}

/// The sidecar has a version this build reads and is of the kind the run asked for (`light`,
/// [`SidecarExpectation::light`](super::SidecarExpectation::light)).
pub(super) fn check_sampling(sidecar: &L1Sidecar, light: bool) -> Result<(), SidecarError> {
    let version = sidecar.version;
    let is_light = match (version, sidecar.sampling()) {
        (1..=L1_SIDECAR_MAX_VERSION, None) => false,
        (L1_SIDECAR_LIGHT_VERSION, Some(LIGHT_SAMPLING)) => true,
        (L1_SIDECAR_LIGHT_VERSION, None) => {
            return Err(SidecarError::Invalid(format!(
                "v{version} does not say which pictures it measured"
            )))
        }
        (1..=L1_SIDECAR_LIGHT_VERSION, Some(sampling)) => {
            return Err(SidecarError::Invalid(format!(
                "v{version} names the sampling '{sampling}', which this mkvdovi does not know"
            )))
        }
        _ => return Err(SidecarError::UnsupportedVersion(version)),
    };
    match (light, is_light) {
        (false, true) => Err(SidecarError::Light),
        (true, false) => Err(SidecarError::NotLight),
        _ => Ok(()),
    }
}
