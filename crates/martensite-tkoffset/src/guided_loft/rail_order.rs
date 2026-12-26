// SPDX-License-Identifier: GPL-2.0-only
//! The cyclic order of the rails around the sections: the common parameter puts rail
//! `k` of this order at `s = k` on every section (#697).
use super::loft_outcome::GuidedLoftDecline;
use super::rail_track::RailTrack;
use super::station_layout::StationGeometry;

/// The rail order and, per station, the walk offset of each ordered rail from the first
/// one (`keys[j][k]` in `[0, 1)`, with a closing `1.0` appended).
pub(super) struct RailOrder {
    pub(super) cyclic: Vec<usize>,
    pub(super) keys: Vec<Vec<f64>>,
}

/// The order of the rails along the walk of the first station, starting at the first
/// rail; every station must show the same order with distinct contacts.
pub(super) fn order_rails(
    tracks: &[RailTrack],
    stations: &[StationGeometry],
    tolerance: f64,
) -> Result<RailOrder, GuidedLoftDecline> {
    let mut cyclic: Vec<usize> = (0..tracks.len()).collect();
    cyclic.sort_by(|a, b| {
        walk_offset(tracks, *a, 0)
            .total_cmp(&walk_offset(tracks, *b, 0))
            .then(a.cmp(b))
    });
    let mut keys = Vec::with_capacity(stations.len());
    for (station_index, station) in stations.iter().enumerate() {
        let mut station_keys: Vec<f64> = cyclic
            .iter()
            .map(|rail| walk_offset(tracks, *rail, station_index))
            .collect();
        station_keys.push(1.0);
        let separation = tolerance / station.path.length();
        if let Some(position) =
            (1..station_keys.len()).find(|k| station_keys[*k] - station_keys[k - 1] <= separation)
        {
            let rail = tracks[cyclic[position % cyclic.len()]].name.clone();
            return Err(GuidedLoftDecline::RailOrderMismatch {
                rail,
                station: station.name.clone(),
            });
        }
        keys.push(station_keys);
    }
    Ok(RailOrder { cyclic, keys })
}

/// The walk fraction from the first rail's contact to rail `rail`'s contact.
fn walk_offset(tracks: &[RailTrack], rail: usize, station: usize) -> f64 {
    (tracks[rail].fractions[station] - tracks[0].fractions[station]).rem_euclid(1.0)
}
