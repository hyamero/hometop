//! The wallpapers: pixel art that plays a short loop of drawn frames, robots, characters and
//! builders, each 87 × 20 pixels with its own time of day.
//!
//! A reel's frames are packed as its first frame in full, three bytes a pixel row by row, then for
//! each later frame a little-endian `u16` count of the pixels it changes against the first and, for
//! each, its `u16` index and three bytes of colour.

pub const WIDTH: usize = 87;
pub const HEIGHT: usize = 20;
const PIXELS: usize = WIDTH * HEIGHT;

pub struct Reel {
    pub id: &'static str,
    pub name: &'static str,
    pub caption: &'static str,
    /// How long each step of `sequence` shows.
    pub slot_ms: u32,
    /// The frames in the order they play, some held for several steps.
    pub sequence: &'static [u8],
    packed: &'static [u8],
}

pub const REELS: [Reel; 10] = [
    Reel {
        id: "sandcastle",
        name: "Sandcastle · beach crew",
        caption: "racing the tide · the crabs run the site",
        slot_ms: 450,
        sequence: &[0, 1, 0, 1, 0, 2, 0, 1],
        packed: include_bytes!("reels/sandcastle.bin"),
    },
    Reel {
        id: "zip",
        name: "Zip · night courier",
        caption: "rides the rain · the noodle sign never quite stays on",
        slot_ms: 300,
        sequence: &[0, 1, 0, 1, 0, 1, 0, 1, 2, 1, 2, 3],
        packed: include_bytes!("reels/zip.bin"),
    },
    Reel {
        id: "orbit-dock",
        name: "Orbit dock · spacewalk crew",
        caption: "swinging the last wing into place · sunrise over the rim",
        slot_ms: 500,
        sequence: &[0, 1],
        packed: include_bytes!("reels/orbit-dock.bin"),
    },
    Reel {
        id: "smoulder",
        name: "Smoulder · hoard keeper",
        caption: "fast asleep on the gold · please do not wake the dragon",
        slot_ms: 800,
        sequence: &[0, 1, 2, 3, 4, 5],
        packed: include_bytes!("reels/smoulder.bin"),
    },
    Reel {
        id: "clockwork",
        name: "Clockwork · gear crew",
        caption: "oiling the big gears · the pendulum keeps time",
        slot_ms: 500,
        sequence: &[0, 1],
        packed: include_bytes!("reels/clockwork.bin"),
    },
    Reel {
        id: "bathy",
        name: "Bathy · deep diver",
        caption: "walks the trench floor · something else down here has a light",
        slot_ms: 600,
        sequence: &[0, 1, 0, 1, 0, 2, 0, 1],
        packed: include_bytes!("reels/bathy.bin"),
    },
    Reel {
        id: "kage",
        name: "Kage · ronin",
        caption: "keeps watch under the big moon · the scarf will not keep still",
        slot_ms: 450,
        sequence: &[0, 1, 0, 1, 0, 1, 2, 1],
        packed: include_bytes!("reels/kage.bin"),
    },
    Reel {
        id: "lava-forge",
        name: "Lava forge · foundry crew",
        caption: "casting beams straight from the flow · cracks pulse",
        slot_ms: 450,
        sequence: &[0, 1],
        packed: include_bytes!("reels/lava-forge.bin"),
    },
    Reel {
        id: "event-horizon",
        name: "Event horizon · dish crew",
        caption: "building a dish to listen to the dark · the disk lights it",
        slot_ms: 550,
        sequence: &[0, 1],
        packed: include_bytes!("reels/event-horizon.bin"),
    },
    Reel {
        id: "big-one",
        name: "Big one · assembly line",
        caption: "the small bots finish the big one · its eye flickers on",
        slot_ms: 350,
        sequence: &[0, 1, 0, 2, 0, 2, 0, 1],
        packed: include_bytes!("reels/big-one.bin"),
    },
];

fn rgb(bytes: &[u8]) -> u32 {
    u32::from(bytes[0]) << 16 | u32::from(bytes[1]) << 8 | u32::from(bytes[2])
}

fn u16_at(bytes: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
}

impl Reel {
    /// Every frame, row-major `WIDTH` × `HEIGHT` colours as `0xRRGGBB`.
    pub fn frames(&self) -> Vec<Vec<u32>> {
        let (first, mut rest) = self.packed.split_at(PIXELS * 3);
        let first: Vec<u32> = first
            .as_chunks::<3>()
            .0
            .iter()
            .map(|pixel| rgb(pixel))
            .collect();
        let mut frames = vec![first.clone()];
        while !rest.is_empty() {
            let count = u16_at(rest);
            let (changes, after) = rest[2..].split_at(count * 5);
            let mut frame = first.clone();
            for change in changes.as_chunks::<5>().0 {
                frame[u16_at(change)] = rgb(&change[2..]);
            }
            frames.push(frame);
            rest = after;
        }
        frames
    }

    fn step(&self, ms: f64) -> usize {
        (ms / f64::from(self.slot_ms)).floor() as usize
    }

    /// Which frame shows `ms` into the loop.
    pub fn frame_at(&self, ms: f64) -> usize {
        usize::from(self.sequence[self.step(ms) % self.sequence.len()])
    }

    /// How long after `ms` the frame next changes, skipping the steps that hold it.
    pub fn next_change_ms(&self, ms: f64) -> f64 {
        let step = self.step(ms);
        let shown = self.frame_at(ms);
        let held = (1..self.sequence.len())
            .find(|ahead| usize::from(self.sequence[(step + ahead) % self.sequence.len()]) != shown)
            .unwrap_or(self.sequence.len());
        ((step + held) as f64 * f64::from(self.slot_ms) - ms).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    /// The handoff's `frames.json`: per frame, 20 rows of 87 `rrggbb` pixels.
    fn handoff(id: &str) -> Vec<Vec<u32>> {
        let path = root().join(format!("tests/fixtures/reels/{id}.json"));
        let text = std::fs::read_to_string(&path).expect("a reel fixture");
        let json: Value = serde_json::from_str(&text).expect("fixture JSON");
        json["frames"]
            .as_array()
            .expect("frames")
            .iter()
            .map(|frame| {
                let rows = frame.as_array().expect("rows");
                assert_eq!(rows.len(), HEIGHT, "{id}");
                rows.iter()
                    .flat_map(|row| {
                        let row = row.as_str().expect("a row");
                        assert_eq!(row.len(), WIDTH * 6, "{id}");
                        (0..WIDTH).map(move |x| {
                            u32::from_str_radix(&row[x * 6..x * 6 + 6], 16).expect("hex")
                        })
                    })
                    .collect()
            })
            .collect()
    }

    fn pack(frames: &[Vec<u32>]) -> Vec<u8> {
        let colour = |out: &mut Vec<u8>, pixel: u32| out.extend(&pixel.to_be_bytes()[1..]);
        let mut out = Vec::new();
        for &pixel in &frames[0] {
            colour(&mut out, pixel);
        }
        for frame in &frames[1..] {
            let changed: Vec<usize> = (0..PIXELS)
                .filter(|&at| frame[at] != frames[0][at])
                .collect();
            out.extend((changed.len() as u16).to_le_bytes());
            for at in changed {
                out.extend((at as u16).to_le_bytes());
                colour(&mut out, frame[at]);
            }
        }
        out
    }

    /// `HOMETOP_BLESS=1` packs the fixtures into `src/wallpaper/reels`, to be picked up by the next
    /// build.
    #[test]
    fn every_frame_matches_the_handoff_cell_by_cell() {
        let bless = std::env::var_os("HOMETOP_BLESS").is_some();
        for reel in &REELS {
            let expected = handoff(reel.id);
            if bless {
                let path = root().join(format!("src/wallpaper/reels/{}.bin", reel.id));
                std::fs::write(path, pack(&expected)).expect("write the packed reel");
                continue;
            }
            let frames = reel.frames();
            assert_eq!(frames.len(), expected.len(), "{}", reel.id);
            let last = *reel.sequence.iter().max().expect("a sequence");
            assert_eq!(usize::from(last) + 1, frames.len(), "{}", reel.id);
            for (index, (frame, want)) in frames.iter().zip(&expected).enumerate() {
                for row in 0..HEIGHT / 2 {
                    for x in 0..WIDTH {
                        let cell = |pixels: &[u32]| {
                            let top = pixels[row * 2 * WIDTH + x];
                            (top, pixels[(row * 2 + 1) * WIDTH + x])
                        };
                        assert_eq!(
                            cell(frame),
                            cell(want),
                            "{} frame {index} cell ({x}, {row})",
                            reel.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_loop_steps_by_its_slot_and_wakes_only_when_the_frame_changes() {
        let kage = REELS.iter().find(|reel| reel.id == "kage").expect("kage");
        let shown: Vec<usize> = (0..10)
            .map(|step| kage.frame_at(step as f64 * 450.0))
            .collect();
        assert_eq!(shown, [0, 1, 0, 1, 0, 1, 2, 1, 0, 1]);
        assert_eq!(kage.frame_at(449.0), 0);
        assert_eq!(kage.next_change_ms(100.0), 350.0);

        let held = Reel {
            sequence: &[0, 0, 0, 1],
            ..REELS[0]
        };
        assert_eq!(held.next_change_ms(0.0), 3.0 * 450.0);
        assert_eq!(held.next_change_ms(3.0 * 450.0 + 50.0), 400.0);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// Every way to play three frames in up to six steps.
        fn sequences() -> Vec<&'static [u8]> {
            (1..=6u32)
                .flat_map(|len| {
                    (0..3usize.pow(len)).map(move |code| {
                        let steps: Vec<u8> = (0..len)
                            .map(|at| (code / 3usize.pow(at) % 3) as u8)
                            .collect();
                        &*Vec::leak(steps)
                    })
                })
                .collect()
        }

        #[test]
        fn a_reel_wakes_when_its_frame_next_changes_but_never_sooner_than_a_millisecond() {
            for sequence in sequences() {
                for slot_ms in [1, 7, 450] {
                    let reel = Reel {
                        sequence,
                        slot_ms,
                        ..REELS[0]
                    };
                    let slot = f64::from(slot_ms);
                    let loop_ms = slot * sequence.len() as f64;
                    for ms in [
                        0.0,
                        0.5,
                        slot - 0.5,
                        slot,
                        loop_ms - 0.25,
                        loop_ms,
                        3.0 * loop_ms + slot * 1.5,
                    ] {
                        let shown = reel.frame_at(ms);
                        let steady = sequence.iter().all(|&frame| usize::from(frame) == shown);
                        let step_start = (ms / slot).floor() * slot;
                        let change = if steady {
                            step_start + loop_ms
                        } else {
                            let mut at = step_start + slot;
                            while reel.frame_at(at) == shown {
                                at += slot;
                            }
                            at
                        };
                        let soonest = ms + 1.0;
                        assert_eq!(
                            ms + reel.next_change_ms(ms),
                            change.max(soonest),
                            "{sequence:?} every {slot_ms} ms, at {ms}"
                        );
                    }
                }
            }
        }

        proptest! {
            #[test]
            fn the_shipped_reels_wake_when_their_frame_changes(index in 0..REELS.len(), ms in 0u32..200_000) {
                let reel = &REELS[index];
                let ms = f64::from(ms);
                let shown = reel.frame_at(ms);
                let wake = ms + reel.next_change_ms(ms);
                prop_assert!(wake > ms);
                prop_assert_eq!(reel.frame_at(wake - 1e-6), shown);
                let steady = reel.sequence.iter().all(|&frame| usize::from(frame) == shown);
                prop_assert_eq!(reel.frame_at(wake) == shown, steady);
            }
        }
    }
}
