//! WebKitGTK version rules (Linux). Pure, so they are tested on any machine.

/// Whether Orbit turns off WebKitGTK's DMA-BUF renderer for this WebKitGTK version. Up to 2.52 that fixes blank web views
/// on NVIDIA and in VMs and keeps memory low. From 2.54 the fallback drops plain page content from see-through windows,
/// so every Orbit window, the full-screen first-run tour included, came up empty and caught every click (#137).
pub fn dmabuf_off(major: u32, minor: u32) -> bool {
    (major, minor) < (2, 54)
}

#[cfg(test)]
mod tests {
    use super::dmabuf_off;

    #[test]
    fn only_webkitgtk_before_2_54_turns_the_dmabuf_renderer_off() {
        assert!(dmabuf_off(2, 44));
        assert!(dmabuf_off(2, 52)); // Ubuntu 24.04 today: draws either way
        assert!(!dmabuf_off(2, 54)); // Arch and Manjaro: blank windows with it off
        assert!(!dmabuf_off(2, 56));
        assert!(!dmabuf_off(3, 0));
    }
}
