//! FLACs with invented audio: bytes that start with a frame sync, and a
//! non-zero STREAMINFO MD5, with the odd layouts the cover rule must leave as
//! they are. Nothing here decodes; the "audio" is noise. Included with
//! `#[path]` by several crates.
#![allow(dead_code)]

use std::path::Path;

/// One invented track.
#[derive(Debug, Clone)]
pub struct Flac {
    pub tags: Vec<(String, String)>,
    /// Sizes of the padding blocks, placed in turn: the first before the
    /// comment block, the rest after every other block.
    pub paddings: Vec<usize>,
    /// A SEEKTABLE whose length is no multiple of a seek point's.
    pub odd_seektable: bool,
    /// An APPLICATION block and one of a type the format does not define.
    pub unknown_blocks: bool,
    /// A comment that is not UTF-8.
    pub latin1_comment: bool,
    pub id3_prefix: bool,
    /// An embedded picture of this type.
    pub picture: Option<u32>,
    pub audio: Vec<u8>,
    /// How long STREAMINFO says the track is.
    pub seconds: u64,
}

impl Default for Flac {
    fn default() -> Flac {
        Flac::numbered(1)
    }
}

impl Flac {
    /// Track `n`, with audio of its own.
    pub fn numbered(n: u8) -> Flac {
        let mut audio = vec![0xFF, 0xF8];
        audio.extend((0..4000u32).map(|i| (i.wrapping_mul(31) + u32::from(n)) as u8));
        Flac {
            tags: vec![
                ("ARTIST".into(), "The Invented".into()),
                ("ALBUM".into(), "Night Drive".into()),
                ("TITLE".into(), format!("Track {n}")),
                ("TRACKNUMBER".into(), n.to_string()),
            ],
            paddings: vec![512],
            odd_seektable: false,
            unknown_blocks: false,
            latin1_comment: false,
            id3_prefix: false,
            picture: None,
            audio,
            seconds: 1,
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut blocks: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut info = Vec::new();
        info.extend_from_slice(&4096u16.to_be_bytes());
        info.extend_from_slice(&4096u16.to_be_bytes());
        info.extend_from_slice(&[0; 6]);
        let packed: u64 = (44100u64 << 44) | (1 << 41) | (15 << 36) | (44100 * self.seconds);
        info.extend_from_slice(&packed.to_be_bytes());
        info.extend_from_slice(&[7; 16]);
        blocks.push((0, info));
        if self.odd_seektable {
            blocks.push((3, vec![0x11; 23]));
        }
        let mut paddings = self.paddings.iter();
        if let Some(&first) = paddings.next() {
            blocks.push((1, vec![0; first]));
        }
        let mut comments: Vec<Vec<u8>> = self
            .tags
            .iter()
            .map(|(k, v)| format!("{k}={v}").into_bytes())
            .collect();
        if self.latin1_comment {
            comments.push(b"COMMENT=caf\xe9".to_vec());
        }
        let vendor = b"invented";
        let mut vc = Vec::new();
        vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        vc.extend_from_slice(vendor);
        vc.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for c in comments {
            vc.extend_from_slice(&(c.len() as u32).to_le_bytes());
            vc.extend_from_slice(&c);
        }
        blocks.push((4, vc));
        if self.unknown_blocks {
            blocks.push((2, b"abcdinvented application data".to_vec()));
            blocks.push((42, vec![9; 17]));
        }
        if let Some(kind) = self.picture {
            blocks.push((6, picture_block(kind)));
        }
        for &size in paddings {
            blocks.push((1, vec![0; size]));
        }
        let mut out = Vec::new();
        if self.id3_prefix {
            out.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x0a");
            out.extend_from_slice(&[0; 10]);
        }
        out.extend_from_slice(b"fLaC");
        let n = blocks.len();
        for (i, (code, body)) in blocks.into_iter().enumerate() {
            out.push(if i + 1 == n { code | 0x80 } else { code });
            out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
            out.extend_from_slice(&body);
        }
        out.extend_from_slice(&self.audio);
        out
    }

    pub fn write(&self, path: &Path) {
        std::fs::write(path, self.bytes()).unwrap();
    }
}

/// The body of a PICTURE block of type `kind`.
pub fn picture_block(kind: u32) -> Vec<u8> {
    let data = b"not really a picture";
    let mime = b"image/jpeg";
    let mut out = Vec::new();
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&(mime.len() as u32).to_be_bytes());
    out.extend_from_slice(mime);
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// The odd layouts that can still be rebuilt exactly, by name.
pub fn odd_layouts() -> Vec<(&'static str, Flac)> {
    let base = Flac::numbered(1);
    vec![
        ("plain", base.clone()),
        (
            "no padding",
            Flac {
                paddings: vec![],
                ..base.clone()
            },
        ),
        (
            "large padding",
            Flac {
                paddings: vec![100_000],
                ..base.clone()
            },
        ),
        (
            "several paddings",
            Flac {
                paddings: vec![16, 0, 2048],
                ..base.clone()
            },
        ),
        (
            "odd seektable",
            Flac {
                odd_seektable: true,
                ..base.clone()
            },
        ),
        (
            "unknown blocks",
            Flac {
                unknown_blocks: true,
                ..base.clone()
            },
        ),
        (
            "comment not UTF-8",
            Flac {
                latin1_comment: true,
                ..base
            },
        ),
    ]
}
