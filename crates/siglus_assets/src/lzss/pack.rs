/// Byte-oriented Siglus LZSS compressor (`12/4` token split, break-even 1).
///
/// The match search is deterministic and format-compatible with the original
/// `Clzss_tree_find` implementation.
pub fn lzss_pack(src: &[u8]) -> Vec<u8> {
    let mut out = vec![0; 8];
    let mut finder = LzssTreeFind::new(src);
    let mut replace_count = 0usize;
    loop {
        if replace_count > 0 {
            finder.advance(replace_count);
            replace_count = 0;
        }
        if finder.position >= src.len() {
            break;
        }
        let flag_pos = out.len();
        out.push(0);
        let mut flags = 0u8;
        for bit in 0..8 {
            if finder.matching_size >= 2 {
                replace_count = finder.matching_size;
                let distance = finder.window_top.wrapping_sub(finder.matching_target) % 4096;
                let token = ((distance as u16) << 4) | ((replace_count - 2) as u16);
                out.extend_from_slice(&token.to_le_bytes());
            } else {
                replace_count = 1;
                flags |= 1 << bit;
                out.push(src[finder.position]);
            }
            if bit != 7 {
                finder.advance(replace_count);
                replace_count = 0;
                if finder.position >= src.len() {
                    break;
                }
            }
        }
        out[flag_pos] = flags;
    }
    let archive_size = u32::try_from(out.len()).expect("LZSS output exceeds u32");
    let original_size = u32::try_from(src.len()).expect("LZSS input exceeds u32");
    out[0..4].copy_from_slice(&archive_size.to_le_bytes());
    out[4..8].copy_from_slice(&original_size.to_le_bytes());
    out
}

#[derive(Clone, Copy)]
struct LzssTreeNode {
    parent: usize,
    small: usize,
    big: usize,
}

struct LzssTreeFind<'a> {
    source: &'a [u8],
    nodes: Vec<LzssTreeNode>,
    root: usize,
    unused: usize,
    position: usize,
    matching_target: usize,
    matching_size: usize,
    window_top: usize,
}

impl<'a> LzssTreeFind<'a> {
    fn new(source: &'a [u8]) -> Self {
        let root = 4096;
        let unused = 4097;
        let mut nodes = vec![
            LzssTreeNode {
                parent: unused,
                small: unused,
                big: unused,
            };
            4098
        ];
        nodes[0].parent = root;
        nodes[root].parent = 0;
        nodes[root].big = 0;
        Self {
            source,
            nodes,
            root,
            unused,
            position: 0,
            matching_target: 0,
            matching_size: 0,
            window_top: 0,
        }
    }

    fn advance(&mut self, count: usize) {
        for _ in 0..count {
            self.position += 1;
            let page = self.position / 4096;
            self.window_top = (self.window_top + 1) % 4096;
            self.disconnect(self.window_top);
            let mut target = self.nodes[self.root].big;
            self.matching_size = 0;
            let matching_limit = (self.source.len() - self.position).min(17);
            if matching_limit == 0 {
                return;
            }
            loop {
                let mut candidate = page * 4096 + target;
                if target > self.position % 4096 {
                    candidate -= 4096;
                }
                let mut matching_count = 0;
                let mut comparison = 0i32;
                while matching_count < matching_limit {
                    comparison = i32::from(self.source[self.position + matching_count])
                        - i32::from(self.source[candidate + matching_count]);
                    if comparison != 0 {
                        break;
                    }
                    matching_count += 1;
                }
                if matching_count > self.matching_size {
                    self.matching_size = matching_count;
                    self.matching_target = target;
                    if matching_count == matching_limit {
                        self.replace(target, self.window_top);
                        break;
                    }
                }
                if self.connect_additional(&mut target, self.window_top, comparison) {
                    break;
                }
            }
        }
    }

    fn disconnect(&mut self, target: usize) {
        let node = self.nodes[target];
        if node.parent == self.unused {
            return;
        }
        let parent = node.parent;
        let next;
        if node.big == self.unused {
            next = node.small;
            self.nodes[next].parent = parent;
            if self.nodes[parent].big == target {
                self.nodes[parent].big = next;
            } else {
                self.nodes[parent].small = next;
            }
            self.nodes[target].parent = self.unused;
        } else if node.small == self.unused {
            next = node.big;
            self.nodes[next].parent = parent;
            if self.nodes[parent].big == target {
                self.nodes[parent].big = next;
            } else {
                self.nodes[parent].small = next;
            }
            self.nodes[target].parent = self.unused;
        } else {
            let mut replacement = node.small;
            while self.nodes[replacement].big != self.unused {
                replacement = self.nodes[replacement].big;
            }
            self.disconnect(replacement);
            self.replace(target, replacement);
        }
    }

    fn replace(&mut self, target: usize, replacement: usize) {
        let target_node = self.nodes[target];
        let parent = target_node.parent;
        if self.nodes[parent].small == target {
            self.nodes[parent].small = replacement;
        } else {
            self.nodes[parent].big = replacement;
        }
        self.nodes[replacement] = target_node;
        self.nodes[target_node.small].parent = replacement;
        self.nodes[target_node.big].parent = replacement;
        self.nodes[target].parent = self.unused;
    }

    fn connect_additional(&mut self, target: &mut usize, next: usize, comparison: i32) -> bool {
        let child = if comparison >= 0 {
            self.nodes[*target].big
        } else {
            self.nodes[*target].small
        };
        if child != self.unused {
            *target = child;
            return false;
        }
        if comparison >= 0 {
            self.nodes[*target].big = next;
        } else {
            self.nodes[*target].small = next;
        }
        self.nodes[next] = LzssTreeNode {
            parent: *target,
            small: self.unused,
            big: self.unused,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::lzss::{lzss_pack, lzss_unpack};

    #[test]
    fn lzss_round_trip() {
        let src = b"abcabcabcabc -- Siglus -- abcabcabcabc";
        assert_eq!(lzss_unpack(&lzss_pack(src)).unwrap(), src);
    }
}
