//! A screen as the golden fixtures record it (`tests/golden/README.md`): each row's text without
//! trailing whitespace, and every cell's colours and attributes.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::core::num::js_trim_end;
use crate::ui::draw::rgb_of;

const DEFAULT_COLOR: &str = "------";

/// The attribute flags in the order the fixtures write them.
const FLAGS: [(char, Modifier); 6] = [
    ('b', Modifier::BOLD),
    ('d', Modifier::DIM),
    ('i', Modifier::ITALIC),
    ('u', Modifier::UNDERLINED),
    ('s', Modifier::CROSSED_OUT),
    ('r', Modifier::REVERSED),
];

/// How many differences `diff` lists before it stops.
const MAX_DIFFERENCES: usize = 20;

fn recorded(modifier: Modifier) -> Modifier {
    FLAGS
        .iter()
        .filter(|(_, flag)| modifier.contains(*flag))
        .fold(Modifier::empty(), |all, (_, flag)| all | *flag)
}

fn color_text(color: Option<u32>) -> String {
    color.map_or_else(|| DEFAULT_COLOR.to_string(), |rgb| format!("{rgb:06x}"))
}

fn flags_text(modifier: Modifier) -> String {
    let flags: String = FLAGS
        .iter()
        .filter(|(_, flag)| modifier.contains(*flag))
        .map(|(letter, _)| letter)
        .collect();
    if flags.is_empty() {
        "-".to_string()
    } else {
        flags
    }
}

/// One row of `value*count` runs, which must cover `columns` cells.
fn runs<T: Clone>(
    line: &str,
    columns: u16,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Vec<T>, String> {
    let mut cells = Vec::with_capacity(usize::from(columns));
    for run in line.split(' ') {
        let (value, count) = run
            .split_once('*')
            .ok_or_else(|| format!("bad run {run:?}"))?;
        let count: usize = count.parse().map_err(|_| format!("bad count in {run:?}"))?;
        let value = parse(value).ok_or_else(|| format!("bad value in {run:?}"))?;
        cells.extend(std::iter::repeat_n(value, count));
    }
    if cells.len() != usize::from(columns) {
        return Err(format!(
            "{line:?} covers {} cells, not {columns}",
            cells.len()
        ));
    }
    Ok(cells)
}

/// The inverse of `runs`: one row as `value*count` runs.
fn run_text<T: PartialEq>(row: &[T], text: impl Fn(&T) -> String) -> String {
    row.chunk_by(|a, b| a == b)
        .map(|run| format!("{}*{}", text(&run[0]), run.len()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_color(value: &str) -> Option<Option<u32>> {
    if value == DEFAULT_COLOR {
        return Some(None);
    }
    let hex = value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit());
    hex.then(|| u32::from_str_radix(value, 16).ok())
        .flatten()
        .map(Some)
}

fn parse_flags(value: &str) -> Option<Modifier> {
    if value == "-" {
        return Some(Modifier::empty());
    }
    value.chars().try_fold(Modifier::empty(), |all, letter| {
        let (_, flag) = FLAGS.iter().find(|(known, _)| *known == letter)?;
        Some(all | *flag)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub columns: u16,
    pub rows: u16,
    pub text: Vec<String>,
    pub fg: Vec<Vec<Option<u32>>>,
    pub bg: Vec<Vec<Option<u32>>>,
    pub attrs: Vec<Vec<Modifier>>,
}

impl Screen {
    pub fn from_buffer(buf: &Buffer) -> Screen {
        let Rect {
            width: columns,
            height: rows,
            ..
        } = buf.area;
        let mut screen = Screen {
            columns,
            rows,
            text: Vec::with_capacity(usize::from(rows)),
            fg: Vec::with_capacity(usize::from(rows)),
            bg: Vec::with_capacity(usize::from(rows)),
            attrs: Vec::with_capacity(usize::from(rows)),
        };
        let width = usize::from(columns);
        for y in 0..usize::from(rows) {
            let row = &buf.content[y * width..(y + 1) * width];
            let text: String = row.iter().map(|cell| cell.symbol()).collect();
            screen.text.push(js_trim_end(&text).to_string());
            screen
                .fg
                .push(row.iter().map(|cell| rgb_of(cell.fg)).collect());
            screen
                .bg
                .push(row.iter().map(|cell| rgb_of(cell.bg)).collect());
            screen
                .attrs
                .push(row.iter().map(|cell| recorded(cell.modifier)).collect());
        }
        screen
    }

    pub fn parse_golden(source: &str) -> Result<Screen, String> {
        let mut lines = source.split('\n');
        let header = lines.next().unwrap_or_default();
        let size = header
            .split_once(' ')
            .and_then(|(columns, rows)| Some((columns.parse().ok()?, rows.parse().ok()?)));
        let Some((columns, rows)) = size else {
            return Err(format!("bad header {header:?}"));
        };
        let mut block = |name: &str| -> Result<Vec<&str>, String> {
            let block: Vec<&str> = lines.by_ref().take(usize::from(rows)).collect();
            if block.len() == usize::from(rows) {
                Ok(block)
            } else {
                Err(format!(
                    "the {name} block has {} rows, not {rows}",
                    block.len()
                ))
            }
        };
        let text = block("text")?.into_iter().map(str::to_string).collect();
        let colors = |block: Vec<&str>| -> Result<Vec<Vec<Option<u32>>>, String> {
            block
                .into_iter()
                .map(|line| runs(line, columns, parse_color))
                .collect()
        };
        let fg = colors(block("foreground")?)?;
        let bg = colors(block("background")?)?;
        let attrs = block("attribute")?
            .into_iter()
            .map(|line| runs(line, columns, parse_flags))
            .collect::<Result<_, _>>()?;
        Ok(Screen {
            columns,
            rows,
            text,
            fg,
            bg,
            attrs,
        })
    }

    /// The file `parse_golden` reads back: the README's encoding, a newline after every line.
    pub fn to_golden(&self) -> String {
        let mut out = format!("{} {}\n", self.columns, self.rows);
        for row in &self.text {
            out.push_str(row);
            out.push('\n');
        }
        for colors in [&self.fg, &self.bg] {
            for row in colors {
                out.push_str(&run_text(row, |color| color_text(*color)));
                out.push('\n');
            }
        }
        for row in &self.attrs {
            out.push_str(&run_text(row, |flags| flags_text(*flags)));
            out.push('\n');
        }
        out
    }

    /// The first differences between two screens, each a line a person can read; empty when they
    /// are the same.
    pub fn diff(&self, other: &Screen) -> Vec<String> {
        if (self.columns, self.rows) != (other.columns, other.rows) {
            return vec![format!(
                "size {}x{} != {}x{}",
                self.columns, self.rows, other.columns, other.rows
            )];
        }
        let mut out = Vec::new();
        for y in 0..usize::from(self.rows) {
            if self.text[y] != other.text[y] {
                out.push(format!(
                    "row {y} text {:?} != {:?}",
                    self.text[y], other.text[y]
                ));
            }
            for x in 0..usize::from(self.columns) {
                let colors = [("fg", &self.fg, &other.fg), ("bg", &self.bg, &other.bg)];
                for (name, ours, theirs) in colors {
                    if ours[y][x] != theirs[y][x] {
                        let (a, b) = (color_text(ours[y][x]), color_text(theirs[y][x]));
                        out.push(format!("({x}, {y}) {name} {a} != {b}"));
                    }
                }
                if self.attrs[y][x] != other.attrs[y][x] {
                    let (a, b) = (flags_text(self.attrs[y][x]), flags_text(other.attrs[y][x]));
                    out.push(format!("({x}, {y}) attributes {a} != {b}"));
                }
            }
            if out.len() >= MAX_DIFFERENCES {
                out.truncate(MAX_DIFFERENCES);
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::draw::tests::screen;
    use crate::ui::draw::{Ink, set_cell, write};

    const GOLDEN: &str = "2 2
日
a
ff0000*2
------*1 00ff00*1
------*2
------*1 0a0a0a*1
b*2
-*1 bs*1
";

    fn drawn() -> Buffer {
        let mut buf = screen(2, 2);
        let red = Ink {
            fg: Some(0xff0000),
            bg: None,
            modifier: Modifier::BOLD,
        };
        write(&mut buf, 0, 0, "日", &red, 2);
        write(&mut buf, 0, 1, "a", &Ink::default(), 2);
        let marked = Ink {
            fg: Some(0x00ff00),
            bg: Some(0x0a0a0a),
            modifier: Modifier::BOLD | Modifier::CROSSED_OUT,
        };
        set_cell(&mut buf, 1, 1, ' ', &marked);
        buf
    }

    #[test]
    fn golden_round_trip() {
        let golden = Screen::parse_golden(GOLDEN).unwrap();
        let screen = Screen::from_buffer(&drawn());
        assert_eq!(golden.diff(&screen), Vec::<String>::new());
        assert_eq!(golden, screen);
        assert_eq!(screen.text, ["日", "a"]);
        assert_eq!(screen.fg[0], [Some(0xff0000), Some(0xff0000)]);
        assert_eq!(
            screen.attrs[1],
            [Modifier::empty(), Modifier::BOLD | Modifier::CROSSED_OUT]
        );
    }

    #[test]
    fn diff_names_the_mismatching_cells() {
        let golden = Screen::parse_golden(GOLDEN).unwrap();
        let mut buf = drawn();
        set_cell(&mut buf, 1, 1, 'x', &Ink::default());
        let diff = golden.diff(&Screen::from_buffer(&buf));
        assert_eq!(diff.len(), 4, "{diff:#?}");
        assert!(diff[0].contains("row 1"), "{diff:#?}");
        assert!(
            diff.iter().skip(1).all(|line| line.contains("(1, 1)")),
            "{diff:#?}"
        );
        let small = Screen::from_buffer(&screen(1, 2));
        assert_eq!(golden.diff(&small).len(), 1);
    }

    #[test]
    fn text_trims_js_whitespace() {
        let mut buf = screen(4, 1);
        write(&mut buf, 0, 0, "a\u{feff}\u{a0}", &Ink::default(), 4);
        assert_eq!(Screen::from_buffer(&buf).text, ["a"]);
    }

    #[test]
    fn parse_golden_rejects_bad_counts() {
        assert!(Screen::parse_golden("2 1\nab\nff0000*1\n------*2\n-*2\n").is_err());
        assert!(Screen::parse_golden("2 1\nab\nff0000*2\n------*2\n").is_err());
        assert!(Screen::parse_golden("2 1\nab\nfg*2\n------*2\n-*2\n").is_err());
        assert!(Screen::parse_golden("2 1\nab\nff0000*2\n------*2\nq*2\n").is_err());
    }

    #[test]
    fn parses_every_screen_fixture() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/screens");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let source = std::fs::read_to_string(&path).unwrap();
            let screen = Screen::parse_golden(&source)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert_eq!(screen.text.len(), usize::from(screen.rows));
            count += 1;
        }
        assert!(count > 0);
    }

    #[test]
    fn every_golden_round_trips_through_to_golden() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/screens");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let source = std::fs::read_to_string(&path).unwrap();
            let screen = Screen::parse_golden(&source).unwrap();
            assert_eq!(
                Screen::parse_golden(&screen.to_golden()).unwrap(),
                screen,
                "{path:?}"
            );
            assert_eq!(screen.to_golden(), source, "{path:?} byte-identical");
        }
    }
}
