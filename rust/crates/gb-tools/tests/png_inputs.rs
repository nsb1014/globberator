//! Equivalent reference silhouettes, generated in memory in each common PNG
//! encoding. The RGB/alpha values are checked independently of the PNG reader.
mod common;
use gb_render::Image;
use png::{BitDepth as D, ColorType as C};
use serde_json::json;

fn fixture(color: C, depth: D, trns: bool) -> (Vec<u8>, Vec<[u8; 4]>) {
    let alpha = trns || matches!(color, C::GrayscaleAlpha | C::Rgba);
    let gray = matches!(color, C::Grayscale | C::GrayscaleAlpha);
    let (fg, bg) = match (gray, depth) {
        (true, D::One) => ([0; 3], [255; 3]),
        (true, _) => ([37; 3], [217; 3]),
        _ => ([18, 37, 79], [203, 217, 241]),
    };
    let ids = [1usize, 0, 1, 1, 1, 1]; // 3x2, one foreground pixel at (1,0)
    let palette = [fg, bg];
    let pixels: Vec<_> = ids.iter().map(|&i| {
        let [r, g, b] = palette[i];
        [r, g, b, if !alpha { 255 } else if i == 0 { 128 } else { 0 }]
    }).collect();
    let raw: Vec<u8> = if depth == D::One {
        vec![0b1010_0000, 0b1110_0000]
    } else if color == C::Indexed {
        ids.iter().map(|&v| v as u8).collect()
    } else {
        pixels.iter().flat_map(|p| {
            let values = match color {
                C::Rgb => p[..3].to_vec(), C::Rgba => p.to_vec(),
                C::Grayscale => vec![p[0]], C::GrayscaleAlpha => vec![p[0], p[3]],
                _ => unreachable!(),
            };
            if depth == D::Sixteen { values.into_iter().flat_map(|c| [c, 93]).collect() } else { values }
        }).collect()
    };
    let mut encoded = vec![];
    {
        let mut enc = png::Encoder::new(&mut encoded, 3, 2);
        enc.set_color(color);
        enc.set_depth(depth);
        if color == C::Indexed { enc.set_palette(palette.concat()); }
        if trns { enc.set_trns(vec![128, 0]); }
        enc.write_header().unwrap().write_image_data(&raw).unwrap();
    }
    (encoded, pixels)
}

#[test]
fn same_png_through_rgba_measure_and_overlay() {
    let dir = common::scratch("png-layouts");
    let png = dir.join("image.png");
    let spec = dir.join("spec.json");
    let fit = dir.join("fit.json");
    // Keep the landmark outside the picture; compare the actual annotation
    // canvas, not just a helper's return value.
    common::write_json(&fit, &json!({"draft":true,"sources":[{"view":"front","origin":[0,0,0],
        "originPixels":[-50,-50],"unitsPerPixel":1,"flipX":false,"imageSize":[3,2]}],
        "observations":[{"view":0,"bone":"tip","landmark":"tip","before":[0,0,0],"after":[0,0,0],"pixel":[-50,-50]}]}));
    for (i, (color, depth, trns)) in [
        (C::Rgb, D::Eight, false), (C::Rgba, D::Eight, false),
        (C::Grayscale, D::Eight, false), (C::GrayscaleAlpha, D::Eight, false),
        (C::Indexed, D::Eight, false), (C::Indexed, D::Eight, true),
        (C::Grayscale, D::One, false), (C::Rgb, D::Sixteen, false),
        (C::Indexed, D::One, true),
    ].into_iter().enumerate() {
        let (bytes, pixels) = fixture(color, depth, trns);
        std::fs::write(&png, &bytes).unwrap();
        let (w, h, rgba) = Image::load_png(&bytes).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(rgba, pixels.concat(), "straight RGB and alpha: {color:?}/{depth:?}");

        common::write_json(&spec, &json!({"image":"image.png","view":"front"}));
        let result = common::cli(&["reference", "measure", "--spec", spec.to_str().unwrap()]).unwrap();
        assert_eq!(result["bounds"], json!([1,0,2,1]));
        assert_eq!(result["foregroundPixels"], 1);
        assert_eq!(result["mask"]["mode"], if pixels[0][3] < 128 { "alpha" } else { "dark" });
        // Distinguish a real alpha channel from alpha synthesized for RGBA readout.
        common::write_json(&spec, &json!({"image":"image.png","view":"front","mask":{"mode":"alpha"}}));
        let by_alpha = common::cli(&["reference", "measure", "--spec", spec.to_str().unwrap()]);
        if pixels[0][3] == 255 {
            let e=by_alpha.unwrap_err();
            let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
            assert_eq!((d.code,d.path.as_str()),("reference.alphaMode","/mask/mode"));
            assert_eq!(d.received,Some(json!("alpha")));
            assert_eq!(d.allowed["enum"],json!(["dark","light"]));
        }
        else { assert_eq!(by_alpha.unwrap()["foregroundPixels"], 1); }

        let out = dir.join(format!("overlay-{i}.png"));
        common::cli(&["reference","overlay","--fit",fit.to_str().unwrap(),"--view","front",
            "--image",png.to_str().unwrap(),"--out",out.to_str().unwrap()]).unwrap();
        let (ow,oh,rendered) = Image::load_png(&std::fs::read(out).unwrap()).unwrap();
        assert_eq!((ow,oh),(3,2+48));
        for (src, dst) in pixels.iter().zip(rendered.chunks_exact(4)) {
            let a = src[3] as u32;
            for k in 0..3 { assert_eq!(dst[k] as u32, (src[k] as u32 * a + 255 * (255-a) + 127)/255); }
            assert_eq!(dst[3],255);
        }
    }
}

#[test]
fn preflight_uses_normalized_layout_and_independent_consumer_limits() {
    use gb_render::png_input::{DecodedPng, PngLimits};
    let (bytes, _) = fixture(C::Indexed, D::One, true);
    let read = |max_pixels, max_bytes, size| DecodedPng::read(&bytes[..], PngLimits {
        max_pixels:Some(max_pixels), max_decoded_bytes:Some(max_bytes), expected_size:Some(size), still_only:true
    });
    assert!(read(6, 24, [3,2]).is_ok());
    let e=read(5,24,[3,2]).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngPixelBudget","/image/dimensions"));
    assert_eq!(d.received,Some(json!({"width":3,"height":2,"pixels":6})));
    assert_eq!(d.allowed["pixels"]["maximum"],5);
    let e=read(6,23,[3,2]).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngByteBudget","/image/decodedBytes"));
    assert_eq!(d.received,Some(json!(24)));
    assert_eq!(d.allowed["maximum"],23);
    let e=read(6,24,[2,3]).err().unwrap();
    let d=e.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngDimensions","/image/dimensions"));
    assert_eq!(d.received,Some(json!([3,2])));
    assert_eq!(d.allowed["const"],json!([2,3]));
}

#[test]
fn still_only_is_an_overlay_policy_not_a_global_format_change() {
    use gb_render::png_input::{DecodedPng, PngLimits};
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(C::Grayscale);
        encoder.set_depth(D::Eight);
        encoder.set_animated(2, 0).unwrap();
        let mut frames = encoder.write_header().unwrap();
        frames.write_image_data(&[35, 217]).unwrap();
        frames.write_image_data(&[217, 35]).unwrap();
    }
    assert_eq!(Image::load_png(&bytes).unwrap().2, [35,35,35,255,217,217,217,255]);
    let err = DecodedPng::read(&bytes[..], PngLimits { still_only:true, ..Default::default() }).err().unwrap();
    let d=err.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngAnimated","/image/animation"));
    assert_eq!(d.received,Some(json!({"frames":2})));
    assert_eq!(d.allowed["animated"],false);
}

#[test]
fn reference_png_errors_identify_the_input_and_expected_layout() {
    let dir = common::scratch("png-diagnostics");
    let spec = dir.join("measure.json");
    let fit = dir.join("fit.json");
    let png = dir.join("source.png");
    let out = dir.join("overlay.png");
    // An ordinary non-image file accidentally supplied as a reference.
    std::fs::write(&png, b"This is not an image.").unwrap();
    common::write_json(&spec, &json!({"image":"source.png","view":"front"}));
    let error=common::cli(&["reference","measure","--spec",spec.to_str().unwrap()]).unwrap_err();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngHeader","/image/header"));
    assert_eq!(d.allowed["format"],"PNG");
    assert_eq!(std::fs::read(&png).unwrap(),b"This is not an image.");

    common::write_json(&fit, &json!({"draft":true,"sources":[{"view":"front","origin":[0,0,0],
        "originPixels":[-50,-50],"unitsPerPixel":1,"flipX":false,"imageSize":[3,2]}],
        "observations":[{"view":0,"bone":"tip","landmark":"tip","before":[0,0,0],"after":[0,0,0],"pixel":[-50,-50]}]}));
    let overlay = || common::cli(&["reference","overlay","--fit",fit.to_str().unwrap(),
        "--view","front","--image",png.to_str().unwrap(),"--out",out.to_str().unwrap()]).unwrap_err();
    Image::new(2,3,[129;3]).save(&png).unwrap();
    let error = overlay();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngDimensions","/image/dimensions"));
    assert_eq!(d.received,Some(json!([2,3])));
    assert_eq!(d.allowed["const"],json!([3,2]));
    assert!(!out.exists());

    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 3, 2);
        encoder.set_color(C::Grayscale);
        encoder.set_depth(D::Eight);
        encoder.set_animated(2,0).unwrap();
        let mut frames = encoder.write_header().unwrap();
        frames.write_image_data(&[100;6]).unwrap();
        frames.write_image_data(&[200;6]).unwrap();
    }
    std::fs::write(&png, bytes).unwrap();
    let error = overlay();
    let d=error.downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap();
    assert_eq!((d.code,d.path.as_str()),("image.pngAnimated","/image/animation"));
    assert_eq!(d.received,Some(json!({"frames":2})));
    assert_eq!(d.allowed["animated"],false);
    assert!(!out.exists());
}
