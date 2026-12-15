// All dimensions are logical pixels. Do not change the engine page: mouse, TSF
// and numeric selection must still use the same original indexes after wrapping.
use std::ops::Range;

const OUTER: f32 = 10.; // 4px padding and 1px border on each side
const GAP: f32 = 2.;
const PREFIX: f32 = 31.; // horizontal padding + digit slot + internal gap

#[derive(Default)]
pub struct CandidateLayout {
    pub rows: Vec<Range<usize>>,
    pub cells: Vec<f32>,
    pub width: f32,
    pub height: f32,
}

impl CandidateLayout {
    pub fn fit(mut cells: Vec<f32>, font: f32, bounds: (f32, f32)) -> Self {
        let available = (bounds.0.floor() - OUTER).max(1.);
        let stride = font + 14. + GAP;
        let max_rows = ((bounds.1.floor() - OUTER + GAP) / stride).floor().max(1.) as usize;
        let min_cols = cells.len().div_ceil(max_rows).max(1) as f32;
        // Even if every choice is huge, the last row must fit. Only the view
        // ellipsizes individual cells; never shorten the committed strings.
        let cap = ((available + GAP) / min_cols - GAP).floor().max(1.);
        let mut rows = Vec::new();
        let mut start = 0;
        let mut used = 0_f32;
        let mut width = 0_f32;
        for (i, cell) in cells.iter_mut().enumerate() {
            *cell = (cell.ceil() + PREFIX).min(cap);
            if i > start && used + GAP + *cell > available {
                rows.push(start..i);
                start = i;
                used = 0.;
            }
            if i > start {
                used += GAP;
            }
            used += *cell;
            width = width.max(used);
        }
        if start < cells.len() {
            rows.push(start..cells.len());
        }
        let height = OUTER + rows.len() as f32 * stride - GAP;
        Self {
            rows,
            cells,
            width: width + OUTER,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_menu_stays_on_one_line() {
        let l = CandidateLayout::fit(vec![16.; 5], 16., (1366., 720.));
        assert_eq!(l.rows, [0..5]);
        assert_eq!((l.width, l.height), (253., 40.));
    }

    #[test]
    fn long_choices_keep_every_number_visible_in_order() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
            for font in 14..=22 {
                for count in 5..=9 {
                    for pattern in [
                        vec![3000.; count],
                        (0..count)
                            .map(|i| if i % 2 == 0 { 2000. } else { 33.5 })
                            .collect(),
                    ] {
                        let l = CandidateLayout::fit(
                            pattern,
                            font as f32,
                            (1279. / scale, 711. / scale),
                        );
                        assert!(l.rows.len() > 1);
                        assert!((l.width * scale).ceil() <= 1279.);
                        assert!((l.height * scale).ceil() <= 711.);
                        assert_eq!(
                            l.rows.iter().cloned().flatten().collect::<Vec<_>>(),
                            (0..count).collect::<Vec<_>>()
                        );
                        for r in &l.rows {
                            let used =
                                l.cells[r.clone()].iter().sum::<f32>() + GAP * (r.len() - 1) as f32;
                            assert!(used + OUTER <= l.width);
                            assert!(
                                l.cells[r.clone()]
                                    .iter()
                                    .all(|&w| w >= PREFIX + font as f32)
                            );
                        }
                    }
                }
            }
        }
    }
}
