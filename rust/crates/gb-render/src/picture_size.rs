//! Checked picture planning. Pixel bounds protect image dimensions, not
//! scene complexity, wall-clock time, or the number of seconds of a video.
use anyhow::{anyhow, ensure, Result};

pub const MAX_PIXELS: usize = 50_331_648;

fn with_limit(w: usize, h: usize, limit: usize, option: &str) -> Result<usize> {
    let pixels = w.checked_mul(h);
    ensure!(w > 0 && h > 0 && pixels.is_some_and(|n| n <= limit),
        "{option} requested {w}x{h} pixels ({}); expected a nonzero picture of at most {limit} pixels; lower the size or use fewer views/frames",
        pixels.map_or_else(|| "pixel count overflow".into(),|n| n.to_string()));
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
    ensure!(ss>0 && valid, "--size {w}x{h} with {ss}x supersampling exceeds addressable picture size; limit {} bytes; lower --size",isize::MAX);
    Ok(())
}
pub fn sheet(w: usize,h: usize,count: usize,cols: usize,title: bool) -> Result<(usize,usize)> {
    ensure!(count > 0 && cols > 0, "contact sheet needs nonzero views/frames and columns; got {count} tiles and {cols} columns");
    picture(w,h,"contact sheet tile")?;
    let header = if title {28} else {0};
    let w2 = w.checked_mul(cols.min(count));
    let h2 = h.checked_mul(count.div_ceil(cols)).and_then(|n| n.checked_add(header));
    let (w2,h2) = w2.zip(h2).ok_or_else(|| anyhow!(
        "contact sheet requested {count} tiles of {w}x{h}, {cols} columns; dimension overflow, limit {MAX_PIXELS} pixels; lower --size or use fewer views/frames"
    ))?;
    picture(w2,h2,"contact sheet")?;
    Ok((w2,h2))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_and_one_over() {
        assert_eq!(with_limit(4,3,12,"--size").unwrap(),12);
        assert!(with_limit(13,1,12,"--size").unwrap_err().to_string().contains("13x1"));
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
