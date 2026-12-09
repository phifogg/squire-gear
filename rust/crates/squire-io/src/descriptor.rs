//! HID report descriptors: the top-level collections of a node, so a node is opened only when every one of them
//! is vendor-defined.

/// (usage page, usage) of each top-level collection in a HID report descriptor. A truncated descriptor gives
/// what was complete; nested collections are not top-level; a 4-byte usage carries its own page.
pub fn descriptor_collections(descriptor: &[u8]) -> Vec<(u16, u16)> {
    let mut result = Vec::new();
    let (mut page, mut usage, mut usage_size, mut depth) = (0u32, None::<u32>, 0usize, 0usize);
    let mut stack = Vec::new();
    let mut i = 0;
    while i < descriptor.len() {
        let prefix = descriptor[i];
        if prefix == 0xfe {
            // long item: [FE, size, tag, data...]
            i += 3 + usize::from(descriptor.get(i + 1).copied().unwrap_or(0));
            continue;
        }
        let size = [0, 1, 2, 4][usize::from(prefix & 0x03)];
        let data = &descriptor[(i + 1).min(descriptor.len())..(i + 1 + size).min(descriptor.len())];
        let value = data.iter().rev().fold(0u32, |v, b| (v << 8) | u32::from(*b));
        let (kind, tag) = ((prefix >> 2) & 0x03, prefix >> 4);
        i += 1 + size;
        match kind {
            1 => match tag {
                // global
                0x0 => page = value,
                0xa => stack.push(page),
                0xb => page = stack.pop().unwrap_or(page),
                _ => {}
            },
            2 => {
                // local
                if tag == 0x0 && usage.is_none() {
                    (usage, usage_size) = (Some(value), size);
                }
            }
            0 => {
                // main
                if tag == 0xa {
                    if depth == 0 {
                        result.push(match usage {
                            Some(u) if usage_size == 4 => ((u >> 16) as u16, (u & 0xffff) as u16),
                            _ => (page as u16, usage.unwrap_or(0) as u16),
                        });
                    }
                    depth += 1;
                } else if tag == 0xc {
                    depth = depth.saturating_sub(1);
                }
                usage = None; // local items end at every main item
            }
            _ => {}
        }
    }
    result
}
