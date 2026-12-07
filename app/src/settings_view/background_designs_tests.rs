use super::*;

#[test]
fn the_largest_frame_fills_the_narrow_side_and_is_centred() {
    let wide = largest_frame(vec2f(400., 100.), 2.);
    assert_eq!(wide, RectF::new(vec2f(100., 0.), vec2f(200., 100.)));

    let tall = largest_frame(vec2f(100., 400.), 2.);
    assert_eq!(tall, RectF::new(vec2f(0., 175.), vec2f(100., 50.)));
}

#[test]
fn frames_stay_inside_the_image() {
    let image_size = vec2f(400., 200.);
    let frame = RectF::new(vec2f(350., -20.), vec2f(100., 50.));
    assert_eq!(
        kept_inside(frame, image_size),
        RectF::new(vec2f(300., 0.), vec2f(100., 50.))
    );
}

#[test]
fn resizing_keeps_the_centre_and_the_limits() {
    let largest = largest_frame(vec2f(400., 200.), 2.);
    let half = RectF::new(vec2f(100., 50.), vec2f(200., 100.));

    assert_eq!(
        resized(half, 0.25, largest),
        RectF::new(vec2f(150., 75.), vec2f(100., 50.))
    );

    assert_eq!(resized(half, 10., largest), largest);

    let tiny = resized(half, 0., largest);
    assert!((tiny.width() - largest.width() * MIN_FRAME_SHARE).abs() < 0.001);
}

#[test]
fn crops_are_whole_pixels_inside_the_image() {
    let image_size = vec2f(100., 50.);
    let frame = RectF::new(vec2f(10.4, 5.6), vec2f(30.2, 20.7));
    assert_eq!(pixel_crop(frame, image_size), [10, 6, 30, 21]);

    let overflowing = RectF::new(vec2f(90., 40.), vec2f(30., 30.));
    assert_eq!(pixel_crop(overflowing, image_size), [90, 40, 10, 10]);
}

#[test]
fn images_are_stored_cropped_or_whole() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.png");
    image::RgbImage::new(40, 20).save(&source).unwrap();
    let designs = dir.path().join("designs");

    let cropped = store_image(&source, Some([10, 0, 20, 20]), &designs).unwrap();
    assert_eq!(
        cropped.extension().and_then(|extension| extension.to_str()),
        Some("jpg")
    );
    assert_eq!(image::image_dimensions(&cropped).unwrap(), (20, 20));

    let whole = store_image(&source, None, &designs).unwrap();
    assert_eq!(image::image_dimensions(&whole).unwrap(), (40, 20));
}

#[test]
fn only_gifs_count_as_animated() {
    assert!(is_animated(Path::new("party.GIF")));
    assert!(!is_animated(Path::new("photo.jpg")));
}
