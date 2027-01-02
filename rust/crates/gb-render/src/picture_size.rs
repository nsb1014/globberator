//! Checked picture planning. Pixel bounds protect image dimensions, not
//! scene complexity, wall-clock time, or the number of seconds of a video.
use anyhow::Result;
use gb_core::diagnostic::Diagnostic;
use serde_json::json;

pub const MAX_PIXELS: usize = 50_331_648;

fn with_limit(w: usize, h: usize, limit: usize, option: &str) -> Result<usize> {
    let pixels = w.checked_mul(h);
    if !(w > 0 && h > 0 && pixels.is_some_and(|n| n <= limit)) {
        return Err(Diagnostic::error("picture.pixelLimit", "picture", "--size",
            format!("{option} dimensions are outside the supported pixel count"),
            Some(json!({"width":w,"height":h,"pixels":pixels,"picture":option})),
            json!({"width":{"minimum":1},"height":{"minimum":1},"pixels":{"maximum":limit}})).into());
    }
    Ok(pixels.unwrap())
}
pub fn picture(w: usize, h: usize, option: &str) -> Result<usize> {
    with_limit(w,h,MAX_PIXELS,option)
}

pub fn raster(w: usize, h: usize, ss: usize) -> Result<()> {
    picture(w,h,"--size")?;
    let valid = w.checked_mul(ss).zip(h.checked_mul(ss))
        .and_then(|(w,h)| w.checked_mul(h))
        // Preserve the checked addressability of one six-f32 sample per AA location.
        .and_then(|n| n.checked_mul(24)).is_some_and(|n| n <= isize::MAX as usize);
    if !(ss>0 && valid) {
        return Err(Diagnostic::error("picture.addressability","picture","--size",
            "Supersampled dimensions exceed addressable picture size",
            Some(json!({"width":w,"height":h,"supersampling":ss})),
            json!({"supersampling":{"minimum":1},"sampleBytes":24,"maximumBytes":isize::MAX})).into());
    }
    Ok(())
}
pub fn sheet(w: usize,h: usize,count: usize,cols: usize,title: bool) -> Result<(usize,usize)> {
    if !(count > 0 && cols > 0) {
        return Err(Diagnostic::error("picture.emptySheet","contactSheet","--views",
            "Contact sheet dimensions must be nonzero",
            Some(json!({"tiles":count,"columns":cols})),
            json!({"tiles":{"minimum":1},"columns":{"minimum":1}})).into());
    }
    picture(w,h,"contact sheet tile")?;
    let header = if title {28} else {0};
    let w2 = w.checked_mul(cols.min(count));
    let h2 = h.checked_mul(count.div_ceil(cols)).and_then(|n| n.checked_add(header));
    let (w2,h2) = w2.zip(h2).ok_or_else(|| Diagnostic::error(
        "picture.sheetOverflow","contactSheet","--size","Contact sheet dimensions overflow",
        Some(json!({"tiles":count,"width":w,"height":h,"columns":cols,"header":header})),
        json!({"pixels":{"maximum":MAX_PIXELS}})))?;
    picture(w2,h2,"contact sheet")?;
    Ok((w2,h2))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_and_one_over() {
        assert_eq!(with_limit(4,3,12,"--size").unwrap(),12);
        let e=with_limit(13,1,12,"--size").unwrap_err();
        let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("picture.pixelLimit","--size"));
        assert_eq!(d.received,Some(json!({"width":13,"height":1,"pixels":13,"picture":"--size"})));
        assert_eq!(d.allowed["pixels"]["maximum"],12);
        assert!(picture(usize::MAX,2,"--size").is_err());
        assert!(picture(0,1,"--size").is_err());
        assert!(raster(8000,6000,2).is_ok());
        assert_eq!(picture(MAX_PIXELS,1,"--size").unwrap(),MAX_PIXELS);
        assert!(picture(MAX_PIXELS+1,1,"--size").is_err());
        assert_eq!(sheet(3,4,5,2,true).unwrap(),(6,40));
        assert!(sheet(usize::MAX,2,2,2,false).is_err());
        assert!(sheet(1,1,0,0,false).is_err());
    }
}
