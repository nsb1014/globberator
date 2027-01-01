//! Reserve explicitly driven joints and ancestors from spring motion.
pub(super) fn reserve(
    mut bone: usize,
    reason: &'static str,
    parents: &[Option<usize>],
    owners: &mut [Option<&'static str>],
) {
    // A parent rotation moves every descendant in export space, even when
    // the descendant's authored local channel is left byte-for-byte intact.
    while owners[bone].is_none() {
        owners[bone] = Some(reason);
        let Some(parent) = parents[bone] else { break };
        bone = parent;
    }
}
