use super::*;

struct File(PathBuf, BTreeMap<Field, String>);

impl Captured for File {
    fn path(&self) -> &Path {
        &self.0
    }

    fn directory(&self) -> bool {
        false
    }

    fn regular(&self) -> bool {
        true
    }

    fn fields(&self) -> &BTreeMap<Field, String> {
        &self.1
    }
}

/// The names of `tracks`, each with its disc and its track, as counters follow them.
fn by_track(tracks: &[(String, Option<u32>, u32)], descending: bool) -> Vec<String> {
    let entries: Vec<_> = tracks
        .iter()
        .map(|(name, disc, track)| {
            let mut media = BTreeMap::from([(Field::Track, track.to_string())]);
            media.extend(disc.map(|disc| (Field::Disc, disc.to_string())));
            Some(Entry {
                source: Arc::new(File(name.into(), BTreeMap::new())),
                media: Some(Arc::new(Media::Read(media))),
            })
        })
        .collect();
    let order = Numbering {
        order: Order::Track,
        descending,
        ..Numbering::default()
    };
    let mut units: Vec<_> = (0..tracks.len()).map(|row| vec![row]).collect();
    numbering(order, &entries, &mut units);
    units.iter().map(|unit| tracks[unit[0]].0.clone()).collect()
}

#[test]
fn tracks_keep_one_order_when_some_have_no_disc() {
    let track = |name: &str, disc, track| (name.to_owned(), disc, track);
    let [x, y, z] = [
        track("x", Some(1), 5),
        track("y", None, 3),
        track("z", Some(2), 1),
    ];
    for tracks in [
        [&x, &y, &z],
        [&x, &z, &y],
        [&y, &x, &z],
        [&y, &z, &x],
        [&z, &x, &y],
        [&z, &y, &x],
    ] {
        let tracks = tracks.map(Clone::clone);
        assert_eq!(by_track(&tracks, false), ["y", "x", "z"]);
        assert_eq!(by_track(&tracks, true), ["z", "x", "y"]);
    }
}

#[test]
fn many_tracks_of_mixed_discs_are_ordered_whatever_the_list() {
    // A fixed sequence, so that a failure comes back.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for _ in 0..50 {
        // No two alike: the place in the list would tell those apart.
        let mut all: Vec<_> = [None, Some(1), Some(2), Some(10)]
            .into_iter()
            .flat_map(|disc| (1..=100).map(move |track| (format!("{disc:?} {track}"), disc, track)))
            .collect();
        for last in (1..all.len()).rev() {
            all.swap(last, random(last + 1));
        }
        all.truncate(200);
        let mut expected = all.clone();
        expected.sort_by_key(|(_, disc, track)| (*disc, *track));
        let expected: Vec<_> = expected.into_iter().map(|(name, ..)| name).collect();
        assert_eq!(by_track(&all, false), expected);
    }
}
