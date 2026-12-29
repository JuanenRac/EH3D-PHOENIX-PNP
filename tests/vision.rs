// =============================================================================
// EH3D-PHOENIX-PNP - tests/vision.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The vision pipeline on pictures made in memory: the numbers of the small pictures are worked out by hand, the turned rectangle was recalculated with a second program that does not share
//! any code with this one, and the failures, the settings and the simulated camera follow. None of it needs a screen or a camera.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang};
use eh3d_phoenix_pnp::model::{Camera, Offset};
use eh3d_phoenix_pnp::sim::{Rng, SimCamera};
use eh3d_phoenix_pnp::vision::{
    default_file, measure_image, median3, min_area_rect, otsu_level, plan_shots, render, wrap,
    Axis, Filter, Image, Mask, ThresholdMode, VisionConfig, KEYS,
};
use std::collections::HashSet;

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

/// Settings for the small pictures: 0.1 mm per pixel, no filter, a fixed threshold.
fn small() -> VisionConfig {
    VisionConfig {
        mm_per_px: 0.1,
        filter: Filter::None,
        min_area_px: 5,
        max_area_px: 100,
        ..VisionConfig::default()
    }
}

/// A 16 x 16 picture of grey 20 with a part of grey 200 from `x0` up to `x1` and from `y0` up to `y1`.
fn block(x0: usize, y0: usize, x1: usize, y1: usize) -> Image {
    let mut img = Image::new(16, 16, 20);
    img.fill_rect(x0, y0, x1, y1, 200);
    img
}

fn code_of(text: &str) -> Code {
    VisionConfig::parse(text).unwrap_err().code
}

// ---- numbers worked out by hand

#[test]
fn a_block_of_pixels_gives_its_middle_its_sides_and_its_area() {
    // 8 pixels wide and 4 high, from column 6 and from row 2: it covers x from 6 to 14 and y from 2 to 6, so its middle is at 10, 4 and the middle of the 16 x 16 picture is at 8, 8
    let r = measure_image(&small(), &block(6, 2, 14, 6)).unwrap();
    assert_eq!(r.area_px, 32);
    assert_eq!(r.threshold, 128);
    assert!(near(r.centre_px.0, 10.0, 1e-9) && near(r.centre_px.1, 4.0, 1e-9));
    assert!(near(r.long_px, 8.0, 1e-9) && near(r.short_px, 4.0, 1e-9));
    // two pixels to the right of the axis, 0.1 mm each; four pixels above it: the first row is the top, so above is a positive dy
    assert!(near(r.offset.dx_mm, 0.2, 1e-9), "{}", r.offset.dx_mm);
    assert!(near(r.offset.dy_mm, 0.4, 1e-9), "{}", r.offset.dy_mm);
    assert!(near(r.offset.rotation_deg, 0.0, 1e-9));
}

#[test]
fn a_part_lying_up_and_down_is_turned_a_quarter_unless_the_long_side_is_expected_there() {
    // 4 wide and 8 high: the middle is at 9, 7, so 1 pixel to the right and 1 above the axis
    let img = block(7, 3, 11, 11);
    let r = measure_image(&small(), &img).unwrap();
    assert!(near(r.offset.dx_mm, 0.1, 1e-9) && near(r.offset.dy_mm, 0.1, 1e-9));
    assert!(near(r.long_px, 8.0, 1e-9) && near(r.short_px, 4.0, 1e-9));
    assert!(near(r.offset.rotation_deg, 90.0, 1e-9));
    let tall = VisionConfig {
        nominal_long_axis: Axis::Y,
        ..small()
    };
    let r = measure_image(&tall, &img).unwrap();
    assert!(near(r.offset.rotation_deg, 0.0, 1e-9));
}

#[test]
fn a_square_is_known_up_to_a_quarter_turn() {
    let r = measure_image(&small(), &block(4, 4, 10, 10)).unwrap();
    assert!(near(r.long_px, 6.0, 1e-9) && near(r.short_px, 6.0, 1e-9));
    assert!(near(r.offset.rotation_deg, 0.0, 1e-9));
    assert!(near(wrap(50.0, 90.0), -40.0, 1e-12));
    assert!(near(wrap(45.0, 90.0), 45.0, 1e-12));
    assert!(near(wrap(-45.0, 90.0), 45.0, 1e-12));
    assert!(near(wrap(-90.0, 180.0), 90.0, 1e-12));
    assert!(near(wrap(270.0, 180.0), 90.0, 1e-12));
}

#[test]
fn the_smallest_rectangle_of_a_set_of_points_is_found_by_its_hull() {
    // a rectangle of 6 x 2 and one more point inside it
    let points = [(0, 0), (6, 0), (6, 2), (0, 2), (3, 1)];
    let r = min_area_rect(&points).unwrap();
    assert!(near(r.long, 6.0, 1e-9) && near(r.short, 2.0, 1e-9));
    assert!(near(r.centre.0, 3.0, 1e-9) && near(r.centre.1, 1.0, 1e-9));
    // a diamond: its smallest rectangle lies along its sides, a square of side 5 (the diagonals are 10 and 10 but the bounding box along them is 10 x 10 = 100 against 5 x 5 x 2 = 50)
    let diamond = [(5, 0), (10, 5), (5, 10), (0, 5)];
    let d = min_area_rect(&diamond).unwrap();
    let side: f64 = 50.0_f64.sqrt();
    assert!(near(d.long, side, 1e-9) && near(d.short, side, 1e-9));
    // points on a line have no rectangle
    assert!(min_area_rect(&[(0, 0), (1, 1), (2, 2)]).is_none());
    assert!(min_area_rect(&[(0, 0), (1, 1)]).is_none());
}

// ---- the turned rectangle, recalculated with a second program

/// 64 x 64 pixels of 0.1 mm, a part of 4 x 2 mm turned 30 degrees counter-clockwise, 0.5 mm to the right of the axis and 0.3 mm below it.
fn turned_30() -> (VisionConfig, Offset) {
    let cfg = VisionConfig {
        mm_per_px: 0.1,
        image_width: 64,
        image_height: 64,
        sim_part_long_mm: 4.0,
        sim_part_short_mm: 2.0,
        max_area_px: 2000,
        ..VisionConfig::default()
    };
    let truth = Offset {
        dx_mm: 0.5,
        dy_mm: -0.3,
        rotation_deg: 30.0,
    };
    (cfg, truth)
}

// the program that recalculated it counts the pixels whose middle is inside the rectangle, takes the corners of those pixels and tries each side of their convex hull
// as the side of the rectangle of the smallest area; none of the pixels is closer than 0.003 pixels to an edge, so the count does not depend on the rounding of the machine
const AREA_30: usize = 798;
const LONG_30: f64 = 41.179_531_883_617_21;
const SHORT_30: f64 = 21.333_974_349_343_855;
const TURN_30: f64 = 29.744_881_296_942_22;

#[test]
fn a_part_turned_30_degrees_in_64_by_64_pixels_is_measured_as_the_second_program_says() {
    let (cfg, truth) = turned_30();
    let img = render(&cfg, truth, &mut Rng::new(1));
    let r = measure_image(&cfg, &img).unwrap();
    assert_eq!(r.area_px, AREA_30);
    assert!(near(r.long_px, LONG_30, 1e-6), "{}", r.long_px);
    assert!(near(r.short_px, SHORT_30, 1e-6), "{}", r.short_px);
    assert!(
        near(r.offset.rotation_deg, TURN_30, 1e-6),
        "{}",
        r.offset.rotation_deg
    );
    // the middle: 5 pixels to the right of the axis and 3 below it, so the middle of the rectangle is at 37, 35 in a picture whose axis is at 32, 32
    assert!(near(r.centre_px.0, 37.0, 1e-6), "{}", r.centre_px.0);
    assert!(near(r.centre_px.1, 35.0, 1e-6), "{}", r.centre_px.1);
    assert!(near(r.offset.dx_mm, 0.5, 1e-6) && near(r.offset.dy_mm, -0.3, 1e-6));
}

#[test]
fn the_error_of_the_measure_is_inside_what_one_pixel_allows() {
    // The edge of a part is a staircase of pixels, so the side of the smallest rectangle can lean by up to one pixel over the long side: atan(1 / 40) = 1.43 degrees for a
    // part 40 pixels long (the second program tried 120 places and turns and the worst was 1.40 degrees), and the middle can be off by up to half a pixel on each axis, 0.05 mm.
    let (cfg, base) = turned_30();
    let limit_deg: f64 = (1.0_f64 / 40.0).atan().to_degrees();
    let mut worst_deg: f64 = 0.0;
    let mut turns = vec![
        -85.0, -60.0, -45.0, -30.0, -10.0, 0.0, 10.0, 45.0, 60.0, 85.0,
    ];
    turns.push(base.rotation_deg);
    for turn in turns {
        for (dx, dy) in [(0.0, 0.0), (0.37, -0.21), (-0.44, 0.13)] {
            let truth = Offset {
                dx_mm: dx,
                dy_mm: dy,
                rotation_deg: turn,
            };
            let img = render(&cfg, truth, &mut Rng::new(7));
            let r = measure_image(&cfg, &img).unwrap();
            let miss: f64 = wrap(r.offset.rotation_deg - turn, 180.0).abs();
            worst_deg = worst_deg.max(miss);
            assert!(miss <= limit_deg + 0.1, "turn {turn}: {miss} degrees");
            assert!(
                near(r.offset.dx_mm, dx, 0.05),
                "turn {turn}: {}",
                r.offset.dx_mm
            );
            assert!(
                near(r.offset.dy_mm, dy, 0.05),
                "turn {turn}: {}",
                r.offset.dy_mm
            );
        }
    }
    assert!(worst_deg > 0.0, "the turned parts are not exact");
}

#[test]
fn a_noise_that_does_not_reach_the_threshold_changes_nothing() {
    // the background is 30 and the part 200, the threshold 128: a noise of up to 60 levels moves them to 90 and 140 at the most, on the right side of the threshold
    let (cfg, truth) = turned_30();
    let clean = measure_image(&cfg, &render(&cfg, truth, &mut Rng::new(3))).unwrap();
    let noisy_cfg = VisionConfig {
        sim_noise_levels: 60,
        ..cfg.clone()
    };
    for seed in [1, 2, 3] {
        let img = render(&noisy_cfg, truth, &mut Rng::new(seed));
        assert_eq!(
            measure_image(&noisy_cfg, &img).unwrap(),
            clean,
            "seed {seed}"
        );
    }
}

#[test]
fn a_noise_that_crosses_the_threshold_is_taken_out_by_the_filter_and_otsu() {
    let (cfg, truth) = turned_30();
    let hard = VisionConfig {
        sim_noise_levels: 100,
        filter: Filter::Median3,
        threshold_mode: ThresholdMode::Otsu,
        ..cfg
    };
    for seed in 1..=4 {
        let img = render(&hard, truth, &mut Rng::new(seed));
        let r = measure_image(&hard, &img).unwrap();
        let miss: f64 = wrap(r.offset.rotation_deg - 30.0, 180.0).abs();
        assert!(miss <= 2.0, "seed {seed}: {miss} degrees");
        assert!(
            near(r.offset.dx_mm, 0.5, 0.06),
            "seed {seed}: {}",
            r.offset.dx_mm
        );
        assert!(
            near(r.offset.dy_mm, -0.3, 0.06),
            "seed {seed}: {}",
            r.offset.dy_mm
        );
    }
}

#[test]
fn the_same_seed_gives_the_same_picture_and_another_seed_another() {
    let (cfg, truth) = turned_30();
    let noisy = VisionConfig {
        sim_noise_levels: 40,
        ..cfg
    };
    let a = render(&noisy, truth, &mut Rng::new(11));
    assert_eq!(a, render(&noisy, truth, &mut Rng::new(11)));
    assert_ne!(a, render(&noisy, truth, &mut Rng::new(12)));
    // the same part without noise is the same whatever the seed
    let clean = VisionConfig {
        sim_noise_levels: 0,
        ..noisy
    };
    assert_eq!(
        render(&clean, truth, &mut Rng::new(1)),
        render(&clean, truth, &mut Rng::new(2))
    );
}

#[test]
fn a_part_turned_a_quarter_looks_the_same_as_one_not_turned_only_for_a_square() {
    let cfg = VisionConfig {
        mm_per_px: 0.1,
        sim_part_long_mm: 3.0,
        sim_part_short_mm: 3.0,
        ..VisionConfig::default()
    };
    // a square of 30 x 30 pixels turned 50 degrees is a square turned -40
    let truth = Offset {
        rotation_deg: 50.0,
        ..Offset::default()
    };
    let r = measure_image(&cfg, &render(&cfg, truth, &mut Rng::new(1))).unwrap();
    let miss: f64 = wrap(r.offset.rotation_deg + 40.0, 90.0).abs();
    assert!(miss <= 2.5, "{}", r.offset.rotation_deg);
}

// ---- the steps one by one

#[test]
fn otsu_finds_the_lowest_level_that_separates_two_greys() {
    // a picture of two greys, 20 and 200: every level from 20 to 199 separates them equally well, the lowest wins
    let img = block(6, 2, 14, 6);
    assert_eq!(otsu_level(&img, &Mask::None), Some(20));
    // a picture of one grey has no level
    assert_eq!(otsu_level(&Image::new(8, 8, 90), &Mask::None), None);
    let mut cfg = small();
    cfg.threshold_mode = ThresholdMode::Otsu;
    let r = measure_image(&cfg, &img).unwrap();
    assert_eq!((r.threshold, r.area_px), (20, 32));
    let flat = measure_image(&cfg, &Image::new(16, 16, 90)).unwrap_err();
    assert_eq!(flat.code, Code::VisionNotFound);
}

#[test]
fn otsu_looks_only_inside_the_mask() {
    // a part of 200 on 20, and a corner of 255 that the mask leaves out: with it the level would separate 255 from the rest
    let mut img = block(6, 2, 14, 6);
    img.fill_rect(0, 12, 4, 16, 255);
    let mask = Mask::Rect {
        x0: 0,
        y0: 0,
        x1: 16,
        y1: 10,
    };
    assert_eq!(otsu_level(&img, &mask), Some(20));
}

#[test]
fn a_dark_part_on_a_light_background_is_found_the_same() {
    let mut img = Image::new(16, 16, 220);
    img.fill_rect(6, 2, 14, 6, 30);
    let cfg = VisionConfig {
        part_is_dark: true,
        ..small()
    };
    let r = measure_image(&cfg, &img).unwrap();
    assert_eq!(r.area_px, 32);
    assert!(near(r.offset.dx_mm, 0.2, 1e-9) && near(r.offset.dy_mm, 0.4, 1e-9));
    // looked for as a bright part, it is the background that is found, and it is too large to be a part
    let bright = measure_image(&small(), &img).unwrap_err();
    assert_eq!(bright.code, Code::VisionAreaOutOfRange);
}

#[test]
fn the_median_takes_out_a_lone_pixel_and_keeps_a_straight_edge() {
    let mut img = Image::new(9, 9, 50);
    img.set(4, 4, 255);
    img.set(0, 0, 255);
    assert_eq!(median3(&img), Image::new(9, 9, 50));
    let mut step = Image::new(8, 8, 0);
    step.fill_rect(4, 0, 8, 8, 200);
    assert_eq!(median3(&step), step);
    // a hole of one pixel inside the part is filled
    let mut part = block(4, 4, 12, 12);
    part.set(8, 8, 20);
    assert_eq!(median3(&part).get(8, 8), 200);
}

#[test]
fn the_filter_gives_a_speck_in_the_part_back_to_it() {
    let mut img = block(2, 2, 14, 14);
    img.set(8, 8, 20);
    let cfg = VisionConfig {
        max_area_px: 200,
        ..small()
    };
    let r = measure_image(&cfg, &img).unwrap();
    // without the filter the hole is not part of the spot (143 of the 144 pixels); with it the hole is filled but the four corners of the block are rounded off, because each corner has 4 of its 9 pixels in the part (144 - 4)
    assert_eq!(r.area_px, 143);
    let filtered = VisionConfig {
        filter: Filter::Median3,
        ..cfg
    };
    assert_eq!(measure_image(&filtered, &img).unwrap().area_px, 140);
}

#[test]
fn a_mask_leaves_out_what_is_outside_it() {
    let mut img = block(6, 2, 14, 6);
    img.fill_rect(1, 10, 6, 15, 200);
    let two = measure_image(&small(), &img).unwrap_err();
    assert_eq!(two.code, Code::VisionSeveralSpots);
    let top = VisionConfig {
        mask: Mask::Rect {
            x0: 0,
            y0: 0,
            x1: 16,
            y1: 8,
        },
        ..small()
    };
    assert_eq!(measure_image(&top, &img).unwrap().area_px, 32);
    // a circle of radius 6 around the middle of the part: the middle of the pixel in the corner of the other block is further
    let round = VisionConfig {
        mask: Mask::Circle {
            cx: 10.0,
            cy: 4.0,
            r: 6.0,
        },
        ..small()
    };
    assert_eq!(measure_image(&round, &img).unwrap().area_px, 32);
    // a mask that holds none of the part finds nothing
    let away = VisionConfig {
        mask: Mask::Rect {
            x0: 0,
            y0: 0,
            x1: 4,
            y1: 8,
        },
        ..small()
    };
    assert_eq!(
        measure_image(&away, &img).unwrap_err().code,
        Code::VisionNotFound
    );
}

// ---- the failures

#[test]
fn a_picture_with_no_part_gives_the_code_37() {
    let e = measure_image(&small(), &Image::new(16, 16, 20)).unwrap_err();
    assert_eq!(e.code, Code::VisionNotFound);
    assert_eq!(e.code.label(), "PHOENIX-PNP-037");
    assert!(
        e.detail.contains("no spot of at least 5 pixels"),
        "{}",
        e.detail
    );
    // a speck smaller than the least area is noise, not a part
    let mut speck = Image::new(16, 16, 20);
    speck.set(3, 3, 255);
    speck.set(4, 3, 255);
    let e = measure_image(&small(), &speck).unwrap_err();
    assert_eq!(e.code, Code::VisionNotFound);
    assert!(e.detail.contains("the largest has 2"), "{}", e.detail);
    let empty = Image {
        width: 0,
        height: 0,
        pixels: Vec::new(),
    };
    assert_eq!(
        measure_image(&small(), &empty).unwrap_err().code,
        Code::VisionNotFound
    );
}

#[test]
fn a_spot_too_large_is_the_code_38_and_the_limits_are_inclusive() {
    let big = block(2, 2, 14, 14);
    let e = measure_image(&small(), &big).unwrap_err();
    assert_eq!(e.code, Code::VisionAreaOutOfRange);
    assert_eq!(e.code.label(), "PHOENIX-PNP-038");
    assert!(e.detail.contains("144 pixels"), "{}", e.detail);
    let exact = VisionConfig {
        min_area_px: 144,
        max_area_px: 144,
        ..small()
    };
    assert_eq!(measure_image(&exact, &big).unwrap().area_px, 144);
    let one_less = VisionConfig {
        max_area_px: 143,
        ..exact
    };
    assert_eq!(
        measure_image(&one_less, &big).unwrap_err().code,
        Code::VisionAreaOutOfRange
    );
}

#[test]
fn two_spots_are_the_code_39_and_touching_corners_are_one() {
    let mut two = block(2, 2, 7, 7);
    two.fill_rect(9, 9, 14, 14, 200);
    let e = measure_image(&small(), &two).unwrap_err();
    assert_eq!(e.code, Code::VisionSeveralSpots);
    assert_eq!(e.code.label(), "PHOENIX-PNP-039");
    assert!(e.detail.starts_with("2 spots"), "{}", e.detail);
    // two blocks that touch by a corner are one spot (the pixels are joined along the diagonals too)
    let mut joined = block(2, 2, 7, 7);
    joined.fill_rect(7, 7, 12, 12, 200);
    let r = measure_image(&small(), &joined).unwrap();
    assert_eq!(r.area_px, 50);
}

#[test]
fn the_codes_37_to_39_have_a_meaning_in_every_language() {
    for (code, number) in [
        (Code::VisionNotFound, "PHOENIX-PNP-037"),
        (Code::VisionAreaOutOfRange, "PHOENIX-PNP-038"),
        (Code::VisionSeveralSpots, "PHOENIX-PNP-039"),
    ] {
        assert_eq!(code.label(), number);
        let mut seen = HashSet::new();
        for lang in Lang::ALL {
            let m = code.message(lang);
            assert!(!m.is_empty());
            seen.insert(m);
        }
        assert_eq!(seen.len(), 8, "{number}");
    }
    assert!(Code::ALL.len() >= 39);
    assert_eq!(
        Code::VisionNotFound.message(Lang::Pt),
        "A visão não encontrou a peça na imagem"
    );
    assert_eq!(
        Code::VisionSeveralSpots.message(Lang::Pt),
        "A visão encontrou mais de uma mancha que pode ser a peça"
    );
    assert!(Code::VisionAreaOutOfRange
        .message(Lang::Es)
        .contains("área"));
}

// ---- the settings file

#[test]
fn the_default_file_is_the_default_and_the_example_is_the_default_file() {
    assert_eq!(
        VisionConfig::parse(default_file()).unwrap(),
        VisionConfig::default()
    );
    assert_eq!(VisionConfig::parse("").unwrap(), VisionConfig::default());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/vision.cfg");
    let example = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(example, default_file());
}

#[test]
fn the_default_file_names_every_key_and_nothing_else() {
    let mut in_file: Vec<&str> = default_file()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, _)| k.trim())
        .collect();
    let mut known: Vec<&str> = KEYS.to_vec();
    in_file.sort_unstable();
    known.sort_unstable();
    known.dedup();
    assert_eq!(known.len(), KEYS.len(), "a key is listed twice");
    assert_eq!(in_file, known);
}

#[test]
fn a_file_sets_every_step() {
    let text = "threshold_mode = otsu\nthreshold = 99\npart_is_dark = yes\nfilter = none\nfilter_passes = 3\nmask = circle 64 64 30\nmin_area_px = 10\nmax_area_px = 900\nnominal_long_axis = Y\nsquare_ratio = 1.5\nmm_per_px = 0.02\nimage_width = 200\nimage_height = 100\nsim_part_long_mm = 3\nsim_part_short_mm = 1\nsim_background = 200\nsim_foreground = 20\nsim_noise_levels = 15\n";
    let c = VisionConfig::parse(text).unwrap();
    assert_eq!(c.threshold_mode, ThresholdMode::Otsu);
    assert_eq!((c.threshold, c.part_is_dark), (99, true));
    assert_eq!((c.filter, c.filter_passes), (Filter::None, 3));
    assert_eq!(
        c.mask,
        Mask::Circle {
            cx: 64.0,
            cy: 64.0,
            r: 30.0
        }
    );
    assert_eq!((c.min_area_px, c.max_area_px), (10, 900));
    assert_eq!(c.nominal_long_axis, Axis::Y);
    assert!(near(c.square_ratio, 1.5, 1e-12) && near(c.mm_per_px, 0.02, 1e-12));
    assert_eq!((c.image_width, c.image_height), (200, 100));
    assert_eq!(
        (c.sim_background, c.sim_foreground, c.sim_noise_levels),
        (200, 20, 15)
    );
    let rect = VisionConfig::parse("mask = rect 1 2 30 40").unwrap();
    assert_eq!(
        rect.mask,
        Mask::Rect {
            x0: 1,
            y0: 2,
            x1: 30,
            y1: 40
        }
    );
    assert_eq!(VisionConfig::parse("mask = NONE").unwrap().mask, Mask::None);
}

#[test]
fn a_bad_file_is_refused_with_its_code_and_its_line() {
    assert_eq!(code_of("nonsense"), Code::ConfigSyntax);
    assert_eq!(code_of("colour = red"), Code::ConfigUnknownKey);
    assert_eq!(
        code_of("threshold = 1\nthreshold = 2"),
        Code::ConfigDuplicateKey
    );
    assert_eq!(code_of("threshold = 256"), Code::ConfigOutOfRange);
    assert_eq!(code_of("threshold = -1"), Code::ConfigOutOfRange);
    assert_eq!(code_of("threshold = 1.5"), Code::ConfigBadValue);
    assert_eq!(code_of("mm_per_px = 0"), Code::ConfigOutOfRange);
    assert_eq!(code_of("mm_per_px = NaN"), Code::ConfigBadValue);
    assert_eq!(code_of("filter_passes = 6"), Code::ConfigOutOfRange);
    assert_eq!(code_of("filter = gauss"), Code::ConfigBadValue);
    assert_eq!(code_of("threshold_mode = adaptive"), Code::ConfigBadValue);
    assert_eq!(code_of("part_is_dark = maybe"), Code::ConfigBadValue);
    assert_eq!(code_of("nominal_long_axis = z"), Code::ConfigBadValue);
    assert_eq!(code_of("square_ratio = 0.9"), Code::ConfigOutOfRange);
    assert_eq!(code_of("image_width = 15"), Code::ConfigOutOfRange);
    assert_eq!(code_of("image_height = 1025"), Code::ConfigOutOfRange);
    assert_eq!(code_of("sim_noise_levels = 128"), Code::ConfigOutOfRange);
    assert_eq!(code_of("sim_part_long_mm = 51"), Code::ConfigOutOfRange);
    assert_eq!(code_of("schema_version = 2"), Code::ConfigSchemaNewer);
    for mask in [
        "mask = rect 1 2 3",
        "mask = rect 5 2 3 9",
        "mask = rect 1 2 3 2",
        "mask = rect -1 2 3 4",
        "mask = rect 1.5 2 3 4",
        "mask = circle 5 5",
        "mask = circle 5 5 0.2",
        "mask = circle a b c",
        "mask = none 1",
        "mask = ellipse 1 2 3 4",
        "mask =",
    ] {
        assert_eq!(code_of(mask), Code::ConfigBadValue, "{mask}");
    }
    let e = VisionConfig::parse("# a comment\n\nthreshold = 300\n").unwrap_err();
    assert!(e.detail.contains("line 3"), "{}", e.detail);
    let long = format!("threshold = {}", "9".repeat(2000));
    assert_eq!(code_of(&long), Code::ConfigSyntax);
    assert_eq!(code_of(&"#".repeat(70_000)), Code::FileTooBig);
}

#[test]
fn settings_that_do_not_fit_together_are_refused() {
    assert_eq!(
        code_of("min_area_px = 500\nmax_area_px = 100"),
        Code::UnsafeSetting
    );
    assert_eq!(
        code_of("sim_part_long_mm = 1\nsim_part_short_mm = 2"),
        Code::UnsafeSetting
    );
    assert_eq!(
        code_of("sim_background = 90\nsim_foreground = 90"),
        Code::UnsafeSetting
    );
    // the least area may be equal to the largest
    assert!(VisionConfig::parse("min_area_px = 100\nmax_area_px = 100").is_ok());
}

// ---- the simulated camera

fn pipeline_camera(extra: &str) -> SimCamera {
    let cfg = MachineConfig::parse(&format!("vision = pipeline\n{extra}")).unwrap();
    SimCamera::from_config(&cfg)
}

#[test]
fn the_machine_setting_chooses_where_the_camera_reads_from() {
    assert!(!SimCamera::from_config(&MachineConfig::default()).uses_vision());
    assert!(pipeline_camera("").uses_vision());
    assert_eq!(
        MachineConfig::parse("vision = OFF").unwrap().vision.name(),
        "off"
    );
    assert_eq!(
        MachineConfig::parse("vision = pipeline")
            .unwrap()
            .vision
            .name(),
        "pipeline"
    );
    assert_eq!(
        MachineConfig::parse("vision = laser").unwrap_err().code,
        Code::ConfigBadValue
    );
    // the settings of the pipeline are given only to a camera that uses it
    let mut direct = SimCamera::from_config(&MachineConfig::default());
    direct.set_vision(VisionConfig::default());
    assert!(!direct.uses_vision());
}

#[test]
fn the_camera_that_measures_a_picture_finds_the_offset_and_the_correction_takes_it_away() {
    let mut camera =
        pipeline_camera("sim_align_dx_mm = 0.3\nsim_align_dy_mm = -0.2\nsim_align_deg = 5\n");
    let seen = camera.measure(0).unwrap();
    // 0.05 mm per pixel: half a pixel is 0.025 mm, and the turn of a part 32 pixels long is known to atan(1 / 32) = 1.8 degrees
    assert!(near(seen.dx_mm, 0.3, 0.03), "{}", seen.dx_mm);
    assert!(near(seen.dy_mm, -0.2, 0.03), "{}", seen.dy_mm);
    assert!(near(seen.rotation_deg, 5.0, 1.9), "{}", seen.rotation_deg);
    camera.apply(seen);
    let again = camera.measure(0).unwrap();
    assert!(
        again.dx_mm.abs() <= 0.05 && again.dy_mm.abs() <= 0.05,
        "{again:?}"
    );
    assert!(again.rotation_deg.abs() <= 3.7, "{again:?}");
    // a new part is under the camera: it is seen where the first one was
    camera.clear();
    let fresh = camera.measure(0).unwrap();
    assert!(near(fresh.dx_mm, 0.3, 0.03));
}

#[test]
fn a_camera_that_sees_nothing_gives_the_codes_of_the_vision() {
    // a part 0.3 mm to the right is seen; one 40 mm away is out of the picture (6.4 mm wide)
    let mut far = pipeline_camera("sim_align_dx_mm = 40\n");
    assert_eq!(far.measure(0).unwrap_err().code, Code::VisionNotFound);
    // a part that is almost all out of the picture leaves a spot smaller than the least area: it is noise
    let mut edge = pipeline_camera("sim_align_dx_mm = 3.9\n");
    assert_eq!(edge.measure(0).unwrap_err().code, Code::VisionNotFound);
    // the chance of failing and the failures a test chooses still give no reading, and they are not the failures of the vision
    let mut chance = pipeline_camera("sim_camera_fail_rate = 1\n");
    assert_eq!(chance.measure(0).unwrap_err().code, Code::SimFault);
    let mut forced = pipeline_camera("");
    forced.force_fail(2);
    assert!(forced.measure(0).is_ok());
    assert_eq!(forced.measure(0).unwrap_err().code, Code::SimFault);
    assert!(forced.measure(0).is_ok());
}

#[test]
fn the_picture_of_each_look_comes_from_the_seed_and_the_number_of_the_look() {
    let noisy = VisionConfig {
        sim_noise_levels: 100,
        filter: Filter::None,
        ..VisionConfig::default()
    };
    let (mut a, mut b) = (
        pipeline_camera(
            "sim_seed = 5
",
        ),
        pipeline_camera(
            "sim_seed = 5
",
        ),
    );
    a.set_vision(noisy.clone());
    b.set_vision(noisy.clone());
    for _ in 0..3 {
        assert_eq!(a.measure(0).ok(), b.measure(0).ok());
    }
    // another seed draws other pictures
    let mut c = pipeline_camera(
        "sim_seed = 6
",
    );
    c.set_vision(noisy);
    let mut d = pipeline_camera(
        "sim_seed = 5
",
    );
    d.set_vision(VisionConfig {
        sim_noise_levels: 100,
        filter: Filter::None,
        ..VisionConfig::default()
    });
    let same = (0..3).all(|_| c.measure(0).ok() == d.measure(0).ok());
    assert!(!same);
}

#[test]
fn the_shots_for_a_part_bigger_than_the_camera_are_planned() {
    // a part that fits has one picture in its middle
    let one = plan_shots((6.0, 4.0), (6.4, 4.8), 0.2).unwrap();
    assert_eq!((one.columns, one.rows, one.shots), (1, 1, vec![(0.0, 0.0)]));
    // 20 x 10 mm with a picture of 8 x 6 mm sharing a quarter: three across, two down, turned at the second row
    let plan = plan_shots((20.0, 10.0), (8.0, 6.0), 0.25).unwrap();
    assert_eq!((plan.columns, plan.rows), (3, 2));
    assert_eq!(
        plan.shots,
        vec![
            (-6.0, -2.0),
            (0.0, -2.0),
            (6.0, -2.0),
            (6.0, 2.0),
            (0.0, 2.0),
            (-6.0, 2.0)
        ]
    );
    // the pictures reach both edges and neighbours share what was asked or more, whatever the sizes
    let mut rng = Rng::new(9);
    let mut between = move |lo: f64, hi: f64| {
        lo + (hi - lo) * ((rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64)
    };
    for _ in 0..200 {
        let part = (between(0.5, 30.0), between(0.5, 30.0));
        let field = (between(4.0, 20.0), between(4.0, 20.0));
        let overlap = between(0.0, 0.5);
        let plan = plan_shots(part, field, overlap).unwrap();
        assert_eq!(plan.shots.len() as u32, plan.columns * plan.rows);
        let xs: Vec<f64> = plan.shots[..plan.columns as usize]
            .iter()
            .map(|s| s.0)
            .collect();
        if plan.columns > 1 {
            assert!(near(xs[0] - field.0 / 2.0, -part.0 / 2.0, 1e-9));
            assert!(near(xs[xs.len() - 1] + field.0 / 2.0, part.0 / 2.0, 1e-9));
            for w in xs.windows(2) {
                assert!(w[1] - w[0] <= field.0 * (1.0 - overlap) + 1e-6, "{xs:?}");
            }
        }
    }
    for (part, field, overlap) in [
        ((0.0, 1.0), (5.0, 5.0), 0.2),
        ((1.0, f64::NAN), (5.0, 5.0), 0.2),
        ((1.0, 1.0), (5.0, -5.0), 0.2),
        ((1.0, 1.0), (5.0, 5.0), 0.95),
        ((1000.0, 1000.0), (1.0, 1.0), 0.0),
        ((1e12, 1.0), (1.0, 1.0), 0.0),
    ] {
        assert_eq!(plan_shots(part, field, overlap), None, "{part:?} {field:?}");
    }
}

#[test]
fn the_command_of_the_shots_says_where_each_picture_is_and_ends_with_1_over_the_most() {
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
            .arg("camera-shots")
            .args(args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };
    let (code, said) = run(&["1", "0.5"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("1 pictures (1 across, 1 down)"), "{said}");
    assert!(said.contains("\n1,0.000,0.000"), "{said}");
    let (code, said) = run(&["40", "40"]);
    assert_eq!(code, 1, "{said}");
    assert_eq!(run(&["1"]).0, 2);
    assert_eq!(run(&["0", "1"]).0, 1);
    assert_eq!(run(&["1", "x"]).0, 1);
}

#[test]
fn a_code_on_a_reel_is_read() {
    use eh3d_phoenix_pnp::reelcode::{parse, MAX_CODE_BYTES, MAX_QUANTITY};
    let text = "[)>\u{1e}06\u{1d}Pcustomer-7\u{1d}1PRC0603FR-0710KL\u{1d}30P311-10.0KHRCT-ND\u{1d}Q4000\u{1d}1T1234567\u{1d}10D2412\u{1d}4LCN\u{1e}\u{4}";
    let c = parse(text).unwrap();
    assert!(c.structured);
    assert_eq!(c.maker_part.as_deref(), Some("RC0603FR-0710KL"));
    assert_eq!(c.customer_part.as_deref(), Some("customer-7"));
    assert_eq!(c.seller_part.as_deref(), Some("311-10.0KHRCT-ND"));
    assert_eq!(c.quantity, Some(4000));
    assert_eq!(c.lot.as_deref(), Some("1234567"));
    assert_eq!(c.date_code.as_deref(), Some("2412"));
    assert_eq!(c.country.as_deref(), Some("CN"));
    // the part is found by any of its numbers, with no regard to case
    assert!(c.is_part("rc0603fr-0710kl"));
    assert!(c.is_part("CUSTOMER-7"));
    assert!(!c.is_part("RC0603FR-0710KX"));
    assert!(!c.is_part(" "));
    // a text that is only a part number is the part of the maker
    let plain = parse("  C25804\n").unwrap();
    assert!(!plain.structured);
    assert_eq!(plain.maker_part.as_deref(), Some("C25804"));
    assert_eq!(plain.quantity, None);
    // what is not a code is refused with its reason, and nothing is taken from it
    assert!(parse("").is_err());
    assert!(parse("two words").is_err());
    assert!(parse("[)>\u{1e}06\u{1d}Q10").is_err());
    assert!(parse("[)>\u{1e}06\u{1d}1PX\u{1d}Qmany").is_err());
    assert!(parse("[)>\u{1e}06\u{1d}1PX\u{1d}Q0").is_err());
    assert!(parse(&format!("[)>\u{1e}06\u{1d}1PX\u{1d}Q{}", MAX_QUANTITY + 1)).is_err());
    assert!(parse(&format!("P{}", "a".repeat(MAX_CODE_BYTES))).is_err());
    let many = (0..41).map(|i| format!("\u{1d}Z{i}")).collect::<String>();
    assert!(parse(&format!("[)>\u{1e}06\u{1d}1PX{many}")).is_err());
}

use eh3d_phoenix_pnp::vision::{find_loose_parts, find_spots, find_tape_holes, slot_occupied};

/// Settings for the pictures of loose parts: parts between 5 and 60 pixels.
fn loose() -> VisionConfig {
    VisionConfig {
        max_area_px: 60,
        ..small()
    }
}

#[test]
fn a_loose_part_is_found_among_others() {
    let mut img = Image::new(40, 30, 20);
    img.fill_rect(5, 5, 10, 9, 200); // a part of 20 pixels, far from the middle
    img.fill_rect(20, 10, 26, 14, 200); // a part of 24 pixels, near the middle
    img.fill_rect(12, 20, 24, 28, 200); // two parts that touch: 96 pixels
    img.fill_rect(0, 0, 4, 4, 200); // a part cut by the edge of the picture
    img.fill_rect(33, 3, 35, 5, 200); // a speck of 4 pixels: not a part
    let found = find_loose_parts(&loose(), &img).unwrap();
    assert_eq!(found.pickable.len(), 2);
    assert_eq!(
        (found.touching, found.cut_by_edge, found.unreadable),
        (1, 1, 0)
    );
    // the one nearest to the middle of the picture is first, and is measured like any part
    let first = &found.pickable[0];
    assert!(near(first.centre_px.0, 23.0, 1e-6) && near(first.centre_px.1, 12.0, 1e-6));
    assert!(near(first.offset.dx_mm, 0.3, 1e-9) && near(first.offset.dy_mm, 0.3, 1e-9));
    assert_eq!(first.area_px, 24);
    assert_eq!(found.pickable[1].area_px, 20);
    // the spots are the same ones, with the nearest first, and a speck is under the smallest area
    let spots = find_spots(&loose(), &img).unwrap();
    assert_eq!(spots.len(), 4);
    assert_eq!(spots[0].area_px, 24);
    assert!(spots.iter().any(|s| s.touches_edge && s.area_px == 16));
}

#[test]
fn a_picture_without_parts_or_without_pixels_gives_no_part_and_no_panic() {
    let empty = Image::new(40, 30, 20);
    let found = find_loose_parts(&loose(), &empty).unwrap();
    assert!(found.pickable.is_empty() && found.touching == 0);
    assert!(find_loose_parts(&loose(), &Image::new(0, 0, 0)).is_err());
    // the same picture gives the same answer
    let mut img = Image::new(40, 30, 20);
    img.fill_rect(5, 5, 10, 9, 200);
    assert_eq!(
        find_loose_parts(&loose(), &img).unwrap(),
        find_loose_parts(&loose(), &img).unwrap()
    );
}

#[test]
fn the_holes_of_a_tape_are_found() {
    let cfg = VisionConfig {
        part_is_dark: true,
        min_area_px: 3,
        max_area_px: 30,
        ..small()
    };
    let mut tape = Image::new(60, 12, 200);
    for x in [5usize, 15, 25, 35] {
        tape.fill_rect(x, 4, x + 3, 7, 20); // a hole of 9 pixels
    }
    tape.fill_rect(57, 4, 60, 7, 20); // a hole cut by the edge of the picture
    let holes = find_tape_holes(&cfg, &tape).unwrap();
    assert_eq!(holes.centres_px.len(), 4);
    assert!(near(holes.centres_px[0].0, 6.5, 1e-9));
    // the holes are 10 pixels apart and a pixel is 0.1 mm
    assert!(near(holes.pitch_mm.unwrap(), 1.0, 1e-9));
    // one hole has no pitch, and no hole is no hole
    let mut one = Image::new(60, 12, 200);
    one.fill_rect(5, 4, 8, 7, 20);
    let seen = find_tape_holes(&cfg, &one).unwrap();
    assert_eq!(seen.centres_px.len(), 1);
    assert!(seen.pitch_mm.is_none());
    let none = find_tape_holes(&cfg, &Image::new(60, 12, 200)).unwrap();
    assert!(none.centres_px.is_empty() && none.pitch_mm.is_none());
}

#[test]
fn the_place_of_a_changer_is_full_when_enough_of_it_is_the_colour_of_a_nozzle() {
    let cfg = small();
    let mut img = Image::new(20, 10, 20);
    img.fill_rect(2, 2, 8, 8, 200); // a nozzle of 36 pixels in a place of 100
    assert!(slot_occupied(&cfg, &img, (0, 0, 10, 10), 0.3).unwrap());
    assert!(!slot_occupied(&cfg, &img, (0, 0, 10, 10), 0.5).unwrap());
    assert!(!slot_occupied(&cfg, &img, (10, 0, 20, 10), 0.1).unwrap());
    // a place outside the picture, an empty one and a fraction that is not between 0 and 1 are refused
    assert!(slot_occupied(&cfg, &img, (5, 5, 5, 9), 0.3).is_err());
    assert!(slot_occupied(&cfg, &img, (0, 0, 21, 10), 0.3).is_err());
    assert!(slot_occupied(&cfg, &img, (0, 0, 10, 10), 0.0).is_err());
    assert!(slot_occupied(&cfg, &img, (0, 0, 10, 10), 1.5).is_err());
    assert!(slot_occupied(&cfg, &img, (0, 0, 10, 10), f64::NAN).is_err());
}

#[test]
fn a_part_bigger_than_the_picture_is_measured_from_the_joined_pictures() {
    use eh3d_phoenix_pnp::vision::{measure_joined, render_tiles, MAX_TILES};
    let cfg = VisionConfig {
        sim_part_long_mm: 20.0,
        sim_part_short_mm: 10.0,
        ..VisionConfig::default()
    };
    // the picture is 6.4 mm wide; the plan leaves 1 mm around the part
    let plan = plan_shots((22.0, 12.0), (6.4, 6.4), 0.2).unwrap();
    for (dx, dy, turn) in [(0.0, 0.0, 0.0), (0.4, -0.3, 2.0), (-0.6, 0.3, -3.0)] {
        let truth = Offset {
            dx_mm: dx,
            dy_mm: dy,
            rotation_deg: turn,
        };
        let tiles = render_tiles(&cfg, &plan, truth, &mut Rng::new(3)).unwrap();
        assert_eq!(tiles.len(), plan.shots.len());
        let joined = measure_joined(&cfg, &tiles).unwrap();
        assert!(near(joined.offset.dx_mm, dx, 0.1), "{joined:?}");
        assert!(near(joined.offset.dy_mm, dy, 0.1), "{joined:?}");
        assert!(near(joined.offset.rotation_deg, turn, 0.3), "{joined:?}");
        assert!(near(joined.long_mm, 20.0, 0.2), "{joined:?}");
        assert!(near(joined.short_mm, 10.0, 0.2), "{joined:?}");
        assert!(joined.tiles_with_part > 1);
    }
    // no more pictures than the limit are drawn
    let many = plan_shots((100.0, 100.0), (6.4, 6.4), 0.2).unwrap();
    assert!(many.shots.len() > MAX_TILES);
    assert!(render_tiles(&cfg, &many, Offset::default(), &mut Rng::new(3)).is_none());
}

#[test]
fn a_part_that_is_not_seen_whole_is_refused_by_the_joined_pictures() {
    use eh3d_phoenix_pnp::vision::{measure_joined, render_tiles};
    let cfg = VisionConfig {
        sim_part_long_mm: 20.0,
        sim_part_short_mm: 10.0,
        ..VisionConfig::default()
    };
    // no margin and a part that hangs 2 mm to the right: its end is past the last picture
    let plan = plan_shots((20.0, 10.0), (6.4, 6.4), 0.2).unwrap();
    let truth = Offset {
        dx_mm: 2.0,
        ..Offset::default()
    };
    let tiles = render_tiles(&cfg, &plan, truth, &mut Rng::new(3)).unwrap();
    let error = measure_joined(&cfg, &tiles).unwrap_err();
    assert_eq!(error.code, Code::VisionAreaOutOfRange);
    // pictures with no part, no picture, and settings that cannot be joined
    let empty = vec![eh3d_phoenix_pnp::vision::Tile {
        right_px: 0,
        up_px: 0,
        image: Image::new(64, 64, 30),
    }];
    assert_eq!(
        measure_joined(&cfg, &empty).unwrap_err().code,
        Code::VisionNotFound
    );
    assert!(measure_joined(&cfg, &[]).is_err());
    for refused in [
        VisionConfig {
            threshold_mode: ThresholdMode::Otsu,
            ..cfg.clone()
        },
        VisionConfig {
            mask: Mask::Rect {
                x0: 0,
                y0: 0,
                x1: 8,
                y1: 8,
            },
            ..cfg.clone()
        },
    ] {
        assert_eq!(
            measure_joined(&refused, &empty).unwrap_err().code,
            Code::UnsafeSetting
        );
    }
}

#[test]
fn the_settings_of_the_look_are_the_ones_of_the_part_then_of_its_package() {
    use eh3d_phoenix_pnp::vision::{Profiles, VisionConfig};
    let base = VisionConfig::default();
    let table = "package,value,key,setting\nQFN-32,,threshold,90\nQFN-32,MCU,threshold,70\nqfn-32,,min_area_px,500\n";
    let p = Profiles::parse(table, &base).unwrap();
    assert_eq!(p.for_part("qfn-32", "mcu").threshold, 70);
    assert_eq!(p.for_part("QFN-32", "other").threshold, 90);
    assert_eq!(p.for_part("QFN-32", "MCU").min_area_px, 500);
    assert_eq!(p.for_part("0402", "10k"), base);
    for wrong in [
        "package,key,setting\n",
        "package,value,key,setting\n,,threshold,1\n",
        "package,value,key,setting\nA,,mm_per_px,1\n",
        "package,value,key,setting\nA,,threshold,900\n",
        "package,value,key,setting\nA,,nothing,1\n",
        "package,value,key,setting\nA,,threshold,1\na,,threshold,2\n",
        "package,value,key,setting\nA,,min_area_px,9000\n",
    ] {
        assert!(Profiles::parse(wrong, &base).is_err(), "{wrong}");
    }
}

#[test]
fn parts_that_lie_loose_in_one_picture_are_drawn_and_found() {
    use eh3d_phoenix_pnp::vision::{find_loose_parts, render_loose, VisionConfig};
    let cfg = VisionConfig::default();
    let at = |dx_mm: f64, dy_mm: f64| Offset {
        dx_mm,
        dy_mm,
        rotation_deg: 0.0,
    };
    let picture = render_loose(
        &cfg,
        &[at(-1.5, 1.5), at(1.5, -1.5)],
        &mut eh3d_phoenix_pnp::sim::Rng::new(1),
    );
    let found = find_loose_parts(&cfg, &picture).unwrap();
    assert_eq!((found.pickable.len(), found.touching), (2, 0));
}
