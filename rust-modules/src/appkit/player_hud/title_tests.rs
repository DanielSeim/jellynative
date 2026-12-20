//! The strings sent to the real HUD draw, measured with the shipped font advances.
use super::*;
use nj_machine::machine::Measure;
use crate::ui::draw_census::{capture_runs, TextRun};
use crate::ui::marquee::Clock;

const FM: crate::ui::fixture::FixtureMeasure = crate::ui::fixture::FixtureMeasure;

fn runs(kicker: Kicker, title: &std::ffi::CStr, right: f32, measure: &dyn Measure, paused: bool, clock: &Clock) -> Vec<TextRun> {
    capture_runs(|| draw_player_title(Painter::recording(), kicker, title.as_ptr(), right, measure, paused, clock))
}

#[test]
fn long_hud_titles_fit_before_the_header_clock() {
    let measure = &nj_base::fontcov::advances::ShippedMeasure;
    let long = CString::new("An extraordinarily long episode — Über den Wolken — ".repeat(20)).unwrap();
    for language in nj_platform::i18n::SHIPPED {
        let _lang = nj_platform::i18n::language_on_this_thread_for_test(language);
        let row = TransportRow::new();
        for kicker in [Kicker::Episode(long.as_ptr()), Kicker::Context(long.as_ptr())] {
            let drawn = runs(kicker, &long, TV_TITLE_RIGHT, measure, false, &row.title_clock);
            assert_eq!(drawn.len(), 1);
            let run = &drawn[0];
            assert!(run.text.ends_with('…'), "{}: {run:?}", language.tag());
            assert_eq!(run.at.x, TV_TITLE_LEFT);
            assert!(measure.width_str(&run.text, run.size, run.bold) <= TV_TITLE_RIGHT - TV_TITLE_LEFT + 1.0,
                "{}: HUD title overlaps the clock: {run:?}", language.tag());
        }
    }
}

#[test]
fn short_video_titles_use_the_measured_header_and_trailers_keep_their_own_title() {
    for (kicker, expected) in [(Kicker::Episode(c"S1 · E1 · Pilot".as_ptr()), "Short title — S1 · E1 · Pilot"),
        (Kicker::Context(c"Trailer".as_ptr()), "Short title")] {
        let original = capture_runs(|| draw_title(Painter::recording(), kicker, c"Short title".as_ptr()));
        assert_eq!(original.len(), 2);
        for paused in [false, true] {
            let row = TransportRow::new();
            let bounded = runs(kicker, c"Short title", TV_TITLE_RIGHT, &FM, paused, &row.title_clock);
            assert_eq!(bounded.len(), 1);
            let run = &bounded[0];
            assert_eq!(run.text, expected);
            assert_eq!(run.at.x, TV_TITLE_LEFT);
            assert!(run.at.y >= 31.3 && run.at.y < 106.4);
            assert_eq!(run.size, theme::size::HEADLINE);
            assert!(!run.bold);
            assert_eq!(run.ink, theme::TEXT_PRIMARY);
        }
    }
}

#[test]
fn paused_title_reveals_once_and_resume_restores_ellipsis() {
    let _serial = nj_base::testlock::serial();
    let row = TransportRow::new();
    let long = c"A very long movie title that should slowly reveal its final words after pausing";
    let right = 400.0;
    let paint = |paused| runs(Kicker::Context(c"Movie".as_ptr()), long, right, &FM, paused, &row.title_clock);
    assert!(paint(true)[0].text.ends_with('…'));
    nj_machine::idle::frame_begin(2.0);
    let moving = paint(true);
    assert!(moving[0].at.x < TV_TITLE_LEFT);
    nj_machine::idle::frame_begin(60.0);
    let end = paint(true);
    assert_eq!(end[0].at.x, TV_TITLE_LEFT - (FM.width(long, theme::size::HEADLINE, false) - (right - TV_TITLE_LEFT)));
    assert_eq!(paint(true), end, "the full ending stays visible");
    assert!(paint(false)[0].text.ends_with('…'));
    assert!(paint(true)[0].text.ends_with('…'), "a later pause restarts the reveal");
}

#[test]
fn hidden_titles_restart_and_null_titles_release_the_clock() {
    let _serial = nj_base::testlock::serial();
    let row = TransportRow::new();
    let long = c"A very long movie title that should slowly reveal its final words after pausing";
    let right = 400.0;
    let paint = || runs(Kicker::Context(c"Movie".as_ptr()), long, right, &FM, true, &row.title_clock);
    paint();
    nj_machine::idle::frame_begin(2.0);
    assert!(paint()[0].at.x < TV_TITLE_LEFT);
    row.reset_title();
    assert!(paint()[0].text.ends_with('…'));
    nj_machine::idle::frame_begin(2.0);
    capture_runs(|| draw_player_title(Painter::recording(), Kicker::Context(c"Movie".as_ptr()),
        std::ptr::null(), right, &FM, true, &row.title_clock));
    assert!(paint()[0].text.ends_with('…'));
}
