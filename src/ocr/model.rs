use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub block: i64,
    pub par: i64,
    pub first: usize,
    pub last: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub lines: Vec<Line>,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawWord {
    pub block: i64,
    pub par: i64,
    pub line: i64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
}

pub const COLUMN_GAP: f64 = 2.5;

// ---- tesseract tsv

pub fn parse_tsv(tsv: &str, scale: f64) -> Vec<RawWord> {
    let s = if scale > 0.0 { scale } else { 1.0 };
    tsv.lines()
        .filter_map(|row| {
            let cols: Vec<&str> = row.split('\t').collect();
            if cols.len() < 12 || cols[0] != "5" {
                return None;
            }
            let int = |i: usize| cols[i].trim().parse::<i64>().ok();
            let num = |i: usize| cols[i].trim().parse::<f64>().ok().map(|v| v / s);
            let text = cols[11..].join("\t").trim().to_owned();
            if text.is_empty() {
                return None;
            }
            Some(RawWord {
                block: int(2)?,
                par: int(3)?,
                line: int(4)?,
                x: num(6)?,
                y: num(7)?,
                w: num(8)?,
                h: num(9)?,
                text,
            })
        })
        .collect()
}

fn median_height(words: &[RawWord]) -> f64 {
    let mut hs: Vec<f64> = words.iter().map(|w| w.h).collect();
    hs.sort_by(f64::total_cmp);
    hs.get(hs.len() / 2).copied().unwrap_or(0.0)
}

fn split_columns(words: Vec<RawWord>) -> Vec<Vec<RawWord>> {
    let gap = median_height(&words) * COLUMN_GAP;
    let mut out: Vec<Vec<RawWord>> = Vec::new();
    for w in words {
        match out.last_mut() {
            Some(seg) if seg.last().is_some_and(|p| w.x - (p.x + p.w) <= gap) => seg.push(w),
            _ => out.push(vec![w]),
        }
    }
    out
}

pub fn group_lines(words: Vec<RawWord>) -> Doc {
    let mut groups: BTreeMap<(i64, i64, i64), Vec<RawWord>> = BTreeMap::new();
    for w in words {
        groups.entry((w.block, w.par, w.line)).or_default().push(w);
    }
    let mut doc = Doc::default();
    for seg in groups.into_values().flat_map(split_columns) {
        let Some(head) = seg.first() else {
            continue;
        };
        let x = seg.iter().map(|w| w.x).fold(f64::INFINITY, f64::min);
        let y = seg.iter().map(|w| w.y).fold(f64::INFINITY, f64::min);
        let r = seg
            .iter()
            .map(|w| w.x + w.w)
            .fold(f64::NEG_INFINITY, f64::max);
        let b = seg
            .iter()
            .map(|w| w.y + w.h)
            .fold(f64::NEG_INFINITY, f64::max);
        let index = doc.lines.len();
        let first = doc.words.len();
        doc.lines.push(Line {
            x,
            y,
            w: r - x,
            h: b - y,
            block: head.block,
            par: head.par,
            first,
            last: first + seg.len() - 1,
        });
        doc.words.extend(seg.into_iter().map(|w| Word {
            x: w.x,
            y: w.y,
            w: w.w,
            h: w.h,
            text: w.text,
            line: index,
        }));
    }
    doc
}

// ---- selection

impl Doc {
    pub fn from_tsv(tsv: &str, scale: f64) -> Doc {
        group_lines(parse_tsv(tsv, scale))
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn hit(&self, px: f64, py: f64) -> Option<usize> {
        let gap = |lo: f64, len: f64, p: f64| 0f64.max(lo - p).max(p - lo - len);
        let line = self
            .lines
            .iter()
            .map(|l| (gap(l.y, l.h, py) * 3.0 + gap(l.x, l.w, px), l))
            .min_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        (line.first..=line.last)
            .map(|i| (gap(self.words[i].x, self.words[i].w, px), i))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i)
    }

    pub fn line_span(&self, word: usize) -> Option<(usize, usize)> {
        let l = self.lines.get(self.words.get(word)?.line)?;
        Some((l.first, l.last))
    }

    pub fn unit(&self, word: usize, clicks: u32) -> Option<(usize, usize)> {
        if clicks == 3 {
            self.line_span(word)
        } else {
            self.words.get(word).map(|_| (word, word))
        }
    }

    pub fn text_of(&self, a: usize, b: usize) -> String {
        let mut out = String::new();
        let Some(end) = b.checked_add(1).map(|e| e.min(self.words.len())) else {
            return out;
        };
        for i in a..end {
            let w = &self.words[i];
            if i > a {
                out.push(if w.line != self.words[i - 1].line {
                    '\n'
                } else {
                    ' '
                });
            }
            out.push_str(&w.text);
        }
        out
    }

    pub fn all_text(&self) -> String {
        match self.words.len() {
            0 => String::new(),
            n => self.text_of(0, n - 1),
        }
    }
}

pub fn extend(anchor: (usize, usize), unit: (usize, usize)) -> (usize, usize) {
    (anchor.0.min(unit.0), anchor.1.max(unit.1))
}

pub fn click_cycle(clicks: i32) -> u32 {
    (clicks.max(1) as u32 - 1) % 3 + 1
}

pub fn stats(text: &str) -> (usize, usize) {
    (text.split('\n').count(), text.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    #[allow(clippy::too_many_arguments)]
    fn row(b: i64, p: i64, l: i64, x: i64, y: i64, w: i64, h: i64, t: &str) -> String {
        format!("5\t1\t{b}\t{p}\t{l}\t1\t{x}\t{y}\t{w}\t{h}\t95.0\t{t}")
    }

    fn tsv(rows: &[String]) -> String {
        let mut s = String::from(HEAD);
        s.push_str("\n1\t1\t0\t0\t0\t0\t0\t0\t500\t300\t-1\t\n");
        for r in rows {
            s.push_str(r);
            s.push('\n');
        }
        s
    }

    #[test]
    fn parses_words_and_scales() {
        let t = tsv(&[
            row(1, 1, 1, 30, 60, 90, 30, "Hello"),
            row(1, 1, 1, 150, 60, 60, 30, "  "),
            "4\t1\t1\t1\t1\t0\t30\t60\t300\t30\t-1\t".into(),
            row(1, 1, 1, 150, 60, 120, 30, " world "),
        ]);
        let ws = parse_tsv(&t, 3.0);
        assert_eq!(ws.len(), 2);
        assert_eq!(ws[0].text, "Hello");
        assert_eq!(ws[0].x, 10.0);
        assert_eq!(ws[0].h, 10.0);
        assert_eq!(ws[1].text, "world");
        assert_eq!(ws[1].w, 40.0);
    }

    #[test]
    fn keeps_tabs_inside_text_and_skips_short_rows() {
        let t = format!(
            "{}\n5\t1\t1\t1\t1\t1\t0\t0\t5\n",
            row(1, 1, 1, 0, 0, 10, 10, "a\tb")
        );
        let ws = parse_tsv(&t, 1.0);
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].text, "a\tb");
    }

    #[test]
    fn groups_in_reading_order() {
        let t = tsv(&[
            row(2, 1, 1, 0, 100, 40, 10, "second"),
            row(1, 1, 2, 0, 20, 40, 10, "b"),
            row(1, 1, 1, 0, 0, 40, 10, "a1"),
            row(1, 1, 1, 50, 0, 40, 10, "a2"),
        ]);
        let d = Doc::from_tsv(&t, 1.0);
        assert_eq!(d.lines.len(), 3);
        assert_eq!(d.all_text(), "a1 a2\nb\nsecond");
        assert_eq!(d.lines[0].first, 0);
        assert_eq!(d.lines[0].last, 1);
        assert_eq!(d.lines[0].w, 90.0);
        assert_eq!(d.words[3].line, 2);
        assert_eq!(d.lines[2].block, 2);
    }

    #[test]
    fn splits_columns_on_wide_gaps() {
        let t = tsv(&[
            row(1, 1, 1, 0, 0, 40, 10, "left"),
            row(1, 1, 1, 45, 0, 40, 10, "col"),
            row(1, 1, 1, 110, 0, 40, 12, "near"),
            row(1, 1, 1, 300, 0, 40, 10, "right"),
        ]);
        let d = Doc::from_tsv(&t, 1.0);
        assert_eq!(d.lines.len(), 2);
        assert_eq!(d.all_text(), "left col near\nright");
        assert_eq!(d.lines[1].x, 300.0);
        assert_eq!(d.lines[1].first, 3);
    }

    #[test]
    fn median_uses_upper_middle() {
        let ws = parse_tsv(
            &tsv(&[
                row(1, 1, 1, 0, 0, 10, 4, "a"),
                row(1, 1, 1, 0, 0, 10, 20, "b"),
            ]),
            1.0,
        );
        assert_eq!(median_height(&ws), 20.0);
    }

    #[test]
    fn hit_prefers_vertical_match() {
        let d = Doc::from_tsv(
            &tsv(&[
                row(1, 1, 1, 0, 0, 40, 10, "a"),
                row(1, 1, 1, 50, 0, 40, 10, "b"),
                row(1, 1, 2, 0, 20, 40, 10, "c"),
            ]),
            1.0,
        );
        assert_eq!(d.hit(70.0, 5.0), Some(1));
        assert_eq!(d.hit(60.0, 25.0), Some(2));
        assert_eq!(d.hit(-10.0, -10.0), Some(0));
        assert_eq!(d.hit(44.0, 4.0), Some(0));
        assert_eq!(Doc::default().hit(0.0, 0.0), None);
    }

    #[test]
    fn selection_units_and_text() {
        let d = Doc::from_tsv(
            &tsv(&[
                row(1, 1, 1, 0, 0, 40, 10, "one"),
                row(1, 1, 1, 50, 0, 40, 10, "two"),
                row(1, 1, 2, 0, 20, 40, 10, "three"),
            ]),
            1.0,
        );
        assert_eq!(d.unit(1, 1), Some((1, 1)));
        assert_eq!(d.unit(1, 3), Some((0, 1)));
        assert_eq!(d.unit(9, 1), None);
        assert_eq!(d.text_of(1, 2), "two\nthree");
        assert_eq!(d.text_of(0, 99), "one two\nthree");
        assert_eq!(extend((2, 2), (0, 1)), (0, 2));
        assert_eq!(stats("two\nthree"), (2, 9));
    }

    #[test]
    fn click_counts_cycle() {
        assert_eq!(click_cycle(1), 1);
        assert_eq!(click_cycle(3), 3);
        assert_eq!(click_cycle(4), 1);
        assert_eq!(click_cycle(0), 1);
    }
}
