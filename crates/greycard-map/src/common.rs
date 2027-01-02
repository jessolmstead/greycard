//! Shared map helpers: error wrapping, camera jumps, and hit testing.

use mln_rs::mln_engine::camera::{CameraOptions, CameraUpdate, CameraUpdateMode};
use mln_rs::mln_engine::query::FeatureExtensionValue;
use mln_rs::mln_style::feature::{PropertyMap, Value};
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::geometry::Point;
use mln_rs::{Map, RenderedQueryGeometry, RenderedQueryOptions};

use crate::style::{CLUSTERS, FRAMES, PINS};
use crate::{Camera, Hit};

/// An mln-rs failure's message, as a string so mln-rs types stay private to
/// this crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<mln_rs::Error> for Error {
    fn from(e: mln_rs::Error) -> Self {
        Error(e.to_string())
    }
}

impl From<mln_rs::mln_style::StyleLoadError> for Error {
    fn from(e: mln_rs::mln_style::StyleLoadError) -> Self {
        Error(e.to_string())
    }
}

impl From<mln_rs::mln_engine::camera::CameraError> for Error {
    fn from(e: mln_rs::mln_engine::camera::CameraError) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Jump `map` immediately to `camera` with zero bearing and pitch.
pub(crate) fn jump(map: &mut Map, camera: Camera) -> Result<()> {
    let update = CameraUpdate {
        mode: CameraUpdateMode::Jump,
        camera: CameraOptions {
            center: Some(LatLng::new(camera.lat, camera.lon)?),
            zoom: Some(camera.zoom),
            bearing: Some(0.0),
            pitch: Some(0.0),
            ..CameraOptions::default()
        },
        ..CameraUpdate::default()
    };
    map.update_camera(&update);
    Ok(())
}

/// The topmost pin or cluster from the last rendered image of `map` at logical
/// pixel coordinates `x` and `y`.
pub(crate) fn hit(map: &mut Map, x: f64, y: f64) -> Result<Hit> {
    let point = RenderedQueryGeometry::Point(Point::new(x, y));
    let options =
        RenderedQueryOptions::new(Some(vec![PINS.to_string(), CLUSTERS.to_string()]), None);
    let features = map.query_rendered_features(&point, &options)?;
    let Some(top) = features.first() else {
        return Ok(Hit::Nothing);
    };
    if !top.properties.contains_key("cluster_id") {
        return Ok(id(&top.properties).map_or(Hit::Nothing, Hit::Pin));
    }
    // Cluster leaves are queried from the renderer rather than from the map's
    // source, because the source can already hold newer pins with different
    // frames under the same cluster id. The default leaf limit is 10.
    let every = PropertyMap::from_iter([("limit".into(), Value::Uint(u32::MAX.into()))]);
    let leaves =
        map.query_feature_extensions(FRAMES, top, "supercluster", "leaves", Some(&every))?;
    let FeatureExtensionValue::FeatureCollection(leaves) = leaves else {
        return Err(Error("a cluster with no frames".into()));
    };
    let mut ids: Vec<i64> = leaves.iter().filter_map(|f| id(&f.properties)).collect();
    ids.sort_unstable();
    Ok(Hit::Cluster(ids))
}

/// A pin's frame id, from feature properties. mln-rs stores non-negative
/// integers as unsigned values and negative integers as signed values.
fn id(properties: &PropertyMap) -> Option<i64> {
    match properties.get("id")? {
        Value::Int(i) => Some(*i),
        Value::Uint(u) => i64::try_from(*u).ok(),
        _ => None,
    }
}
