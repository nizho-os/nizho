//! The square code: black on white, four modules of white round it, every module a whole number
//! of device pixels.

use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};

/// The same black as the drawn code.
const INK: u8 = 0x11;

pub struct Code {
    qr: QrCode,
}

impl Code {
    pub fn new(text: &str) -> Option<Code> {
        let segments = QrSegment::make_segments(text);
        // Version 3 up, so the code keeps its size when the address is a little shorter or longer.
        QrCode::encode_segments_advanced(&segments, QrCodeEcc::Medium, Version::new(3), Version::MAX, None, true)
            .ok()
            .map(|qr| Code { qr })
    }

    pub fn modules(&self) -> usize {
        self.qr.size() as usize
    }

    /// Device pixels per module and the white margin, for a square `side` pixels wide.
    pub fn geometry(&self, side: usize) -> (usize, usize) {
        let module = side / (self.modules() + 8);
        (module, (side - module * self.modules()) / 2)
    }

    /// RGB, `side` by `side`.
    pub fn pixels(&self, side: usize) -> Vec<u8> {
        let (module, margin) = self.geometry(side);
        let mut out = vec![0xff; side * side * 3];
        let n = self.modules();
        for y in 0..n * module {
            for x in 0..n * module {
                if self.qr.get_module((x / module) as i32, (y / module) as i32) {
                    let at = ((y + margin) * side + x + margin) * 3;
                    out[at..at + 3].fill(INK);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_modules_and_four_of_them_round_the_edge() {
        for url in ["http://10.0.0.1:40000/#k7qm4xpt9wrd5hcv3tnk", "http://192.168.100.200:60999/#k7qm4xpt9wrd5hcv3tnk"] {
            let code = Code::new(url).unwrap();
            for side in [296, 370, 444, 592] {
                let (module, margin) = code.geometry(side);
                assert!(module >= 4, "{side}: {module}");
                assert!(margin >= 4 * module, "{side}: {margin} < {}", 4 * module);
                let px = code.pixels(side);
                assert_eq!(px.len(), side * side * 3);
                assert_eq!(px[0], 0xff);
            }
        }
    }
}
