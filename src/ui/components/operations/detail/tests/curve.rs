use super::{placed, plotted, slopes, STEPS};

#[test]
fn a_dip_is_softened_and_points_average_only_what_came_before() {
    let values = plotted(&[100, 100, 100, 100, 0, 100]);
    assert_eq!(values[4], 80.0);
    assert_eq!(values[5], 80.0);
    assert_eq!(values[0], 100.0);
    assert_eq!(plotted(&[10, 20]), [10.0, 15.0]);
}

#[test]
fn a_drawn_point_keeps_its_value_when_later_samples_arrive_or_old_ones_go() {
    let samples: Vec<u64> = (0..80).map(|index| (index * 37 % 11) as u64).collect();
    let before = plotted(&samples[10..75]);
    let after = plotted(&samples[11..76]);
    assert_eq!(before.len(), STEPS + 2);
    assert_eq!(before[1..], after[..STEPS + 1]);
}

#[test]
fn the_newest_grows_out_of_the_one_before_until_the_plot_is_full() {
    let values = [10.0, 20.0, 40.0];
    assert_eq!(placed(&values, 0.0), [(0.0, 10.0), (1.0, 20.0)]);
    assert_eq!(placed(&values, 0.5)[2], (1.5, 30.0));
    assert_eq!(placed(&values, 1.0)[2], (2.0, 40.0));
}

#[test]
fn a_full_plot_slides_one_step_left_with_each_sample() {
    let values = vec![1.0; STEPS + 2];
    let start = placed(&values, 0.0);
    let end = placed(&values, 1.0);
    assert_eq!((start[0].0, start[STEPS + 1].0), (0.0, STEPS as f32 + 1.0));
    assert_eq!((end[0].0, end[STEPS + 1].0), (-1.0, STEPS as f32));
    // The full plot just grown and the first slide meet without a jump.
    let grown = placed(&values[..STEPS + 1], 1.0);
    assert_eq!(grown[STEPS].0, start[STEPS].0);
}

#[test]
fn the_curve_is_flat_at_peaks_and_follows_a_steady_rise() {
    let xs = [0.0, 5.0, 10.0, 15.0, 20.0, 25.0];
    let slopes = slopes(&xs, &[0.0, 10.0, 0.0, 10.0, 20.0, 30.0]);
    assert_eq!(slopes[0], 2.0);
    assert_eq!((slopes[1], slopes[2]), (0.0, 0.0));
    assert_eq!((slopes[4], slopes[5]), (2.0, 2.0));
}
