//! Responsive grid math of the main window. Pure (no Win32), unit-tested.
//!
//! Every page fills the room between its margins, at every width: there is no
//! width cap and no centred column, so a maximized window on a wide or
//! ultrawide screen is never a strip with empty bands beside it. The page
//! instead gets more columns as it grows, decided from the width in DIPs
//! (device-independent pixels, 96 per inch), so the same breakpoints hold at
//! every display scale:
//!
//! * Overview: summary cards in 2 columns from 1100, 3 from 1700, 4 from 2300,
//!   5 (one row) from 2900;
//! * Settings pages: cards in 2 columns from 1300, 3 from 2000, 4 from 2700;
//! * Metrics: its ordered list in the same columns, filled top to bottom and
//!   then left to right (`place_down`), so the order reads like newspaper columns;
//! * Insights pages: 60 / 40 split from 1300 (headline, visual and chart on
//!   the left, the items list on the right);
//! * on Overview a summary card alone in its row (the last odd card) spans
//!   the whole row; a setting card alone in (or short of) its last row keeps
//!   the cell width of its siblings, left-aligned (`place_cells`);
//! * columns never get narrower than they were at the first breakpoint of
//!   their page.
//!
//! Layout runs on resize, navigation and data change only, never per frame.

/// Overview summary cards: 2 columns from here ...
pub const SUMMARY_2: i32 = 1100;
/// ... 3 columns from here ...
pub const SUMMARY_3: i32 = 1700;
/// ... 4 from here ...
pub const SUMMARY_4: i32 = 2300;
/// ... and all 5 in one row from here.
pub const SUMMARY_5: i32 = 2900;
/// Settings cards: 2 columns from here ...
pub const SETTINGS_2: i32 = 1300;
/// ... 3 from here ...
pub const SETTINGS_3: i32 = 2000;
/// ... 4 from here.
pub const SETTINGS_4: i32 = 2700;
/// Insights panels: two columns from here.
pub const INSIGHTS_2: i32 = 1300;
/// Gap between cards of a grid, both ways (DIP).
pub const GAP_DIP: i32 = 8;
/// Gap between the two columns of an Insights page (DIP).
pub const SPLIT_GAP_DIP: i32 = 12;
/// Share of the Insights page width the left column takes (percent).
pub const SPLIT_LEFT_PCT: i32 = 60;
/// Chart plot height range on wide windows (DIP) and its share of the column width (percent).
pub const PLOT_MIN_DIP: i32 = 160;
pub const PLOT_MAX_DIP: i32 = 320;
pub const PLOT_PCT: i32 = 22;

/// How a page uses the width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Overview: full-width cards on top, a grid of summary cards.
    Overview,
    /// A list of setting cards that flow in columns.
    Settings,
    /// An Insights panel: two columns when wide.
    Insights,
    /// A list with ordering semantics (Metrics): columns filled top to bottom.
    List,
    /// The Monitor pages and the Server Room: their own layout, the whole width.
    Fill,
}

#[cfg(test)]
fn sc(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

/// Pixels to DIPs.
pub fn dip(px: i32, dpi: u32) -> i32 {
    px * 96 / dpi.max(1) as i32
}

/// Width in px of the content of a page, given the px available between the
/// page margins: all of it, for every class (no cap, no centred column).
pub fn content_w(_class: Class, avail: i32, _dpi: u32) -> i32 {
    avail
}

/// Number of columns the grid cards of a `class` page flow in, for a content
/// column `w` px wide.
pub fn card_cols(class: Class, w: i32, dpi: u32) -> usize {
    let d = dip(w, dpi);
    match class {
        Class::Overview if d >= SUMMARY_5 => 5,
        Class::Overview if d >= SUMMARY_4 => 4,
        Class::Overview if d >= SUMMARY_3 => 3,
        Class::Overview if d >= SUMMARY_2 => 2,
        Class::Settings | Class::Insights | Class::List => list_cols(w, dpi),
        _ => 1,
    }
}

/// Columns of setting cards (and of the Metrics list) for a content column `w` px wide.
pub fn list_cols(w: i32, dpi: u32) -> usize {
    match dip(w, dpi) {
        d if d >= SETTINGS_4 => 4,
        d if d >= SETTINGS_3 => 3,
        d if d >= SETTINGS_2 => 2,
        _ => 1,
    }
}

/// Gap between grid cards in px (horizontal and vertical) for `cols` columns:
/// the old 4 DIP between stacked cards, `GAP_DIP` between cards of a grid.
pub fn gap(cols: usize, dpi: u32) -> i32 {
    let v = if cols > 1 { GAP_DIP } else { 4 };
    (v * dpi as i32 + 48) / 96
}

/// Left and right column of an Insights page `w` px wide: (left width, gap,
/// right width), or None when the page stays one column.
pub fn insight_split(w: i32, dpi: u32) -> Option<(i32, i32, i32)> {
    if dip(w, dpi) < INSIGHTS_2 {
        return None;
    }
    let g = (SPLIT_GAP_DIP * dpi as i32 + 48) / 96;
    let left = (w - g) * SPLIT_LEFT_PCT / 100;
    Some((left, g, w - g - left))
}

/// Height of a chart plot in DIP for a column `col_dip` wide: it grows with the
/// column, clamped to `PLOT_MIN_DIP ..= PLOT_MAX_DIP`.
pub fn plot_h_dip(col_dip: i32) -> i32 {
    (col_dip * PLOT_PCT / 100).clamp(PLOT_MIN_DIP, PLOT_MAX_DIP)
}

/// Horizontal spans `(l, r)` of `n` equal columns in `l..r` with `gap` between
/// them. The remainder pixels go to the first columns so the last one ends
/// exactly at `r`.
pub fn columns(l: i32, r: i32, n: usize, gap: i32) -> Vec<(i32, i32)> {
    let n = n.max(1) as i32;
    let total = (r - l - gap * (n - 1)).max(n);
    let (base, extra) = (total / n, total % n);
    let mut x = l;
    (0..n)
        .map(|i| {
            let w = base + i32::from(i < extra);
            let c = (x, x + w);
            x += w + gap;
            c
        })
        .collect()
}

/// Rectangle `(l, t, r, b)` of a placed card.
pub type Cell = (i32, i32, i32, i32);

/// Flow items of the given `heights` into `n` equal columns in `l..r`, row by
/// row, left to right, starting at `y`. All items of a row get the height of
/// the tallest. Returns the cells in item order (which is the reading order,
/// so the order controls are added in is the keyboard focus order) and the
/// bottom of the last row (no trailing gap).
/// A last row with fewer items than columns spans the row (the Overview
/// summaries; see `place_cells` for the Settings grid, where it does not).
pub fn place(l: i32, r: i32, n: usize, gap: i32, y: i32, heights: &[i32]) -> (Vec<Cell>, i32) {
    place_cells(l, r, n, gap, y, heights, true)
}

/// `place`, with `stretch` choosing what a short last row does: true spreads
/// its items over the whole row; false keeps them the width of a full row's
/// cells, left-aligned under the columns above (setting cards: a lone "Font"
/// card is one cell wide like its siblings, not a band across the page).
pub fn place_cells(l: i32, r: i32, n: usize, gap: i32, y: i32, heights: &[i32], stretch: bool) -> (Vec<Cell>, i32) {
    let n = n.max(1);
    let cols = columns(l, r, n, gap);
    let mut cells = Vec::with_capacity(heights.len());
    let mut top = y;
    let mut bottom = y;
    for row in heights.chunks(n) {
        let h = row.iter().copied().max().unwrap_or(0);
        let spans = if row.len() < n && stretch { columns(l, r, row.len(), gap) } else { cols[..row.len()].to_vec() };
        for sp in spans {
            cells.push((sp.0, top, sp.1, top + h));
        }
        bottom = top + h;
        top = bottom + gap;
    }
    (cells, bottom)
}

/// Flow `n_items` cards, all `h` tall, into `n` columns in `l..r` top to
/// bottom and then left to right (newspaper columns), starting at `y`: an
/// ordered list keeps "up" and "down" meaning up and down, and its order is
/// still the item (and focus) order. Fewer items than columns share the row.
/// Returns the cells in item order and the bottom of the tallest column.
pub fn place_down(l: i32, r: i32, n: usize, gap: i32, y: i32, n_items: usize, h: i32) -> (Vec<Cell>, i32) {
    if n_items == 0 {
        return (Vec::new(), y);
    }
    let n = n.clamp(1, n_items);
    let rows = n_items.div_ceil(n);
    // as few columns as the rows need (7 items in 4 columns of 2 rows: 4, not 3 + an empty one)
    let n = n_items.div_ceil(rows);
    let cols = columns(l, r, n, gap);
    let cells = (0..n_items)
        .map(|i| {
            let (c, row) = (i / rows, (i % rows) as i32);
            let t = y + row * (h + gap);
            (cols[c].0, t, cols[c].1, t + h)
        })
        .collect();
    (cells, y + rows as i32 * (h + gap) - gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_fills_the_room() {
        for class in [Class::Overview, Class::Settings, Class::Insights, Class::List, Class::Fill] {
            for (avail, dpi) in [(900, 96), (1050, 96), (1200, 96), (3112, 96), (5000, 96), (4800, 144), (6400, 192)] {
                assert_eq!(content_w(class, avail, dpi), avail, "{class:?} {avail} px at {dpi} dpi");
            }
        }
    }

    #[test]
    fn column_count_by_width() {
        let n = |c, w| card_cols(c, w, 96);
        // Overview summary cards: 1 / 2 / 3 / 4 / 5
        assert_eq!(n(Class::Overview, 1099), 1);
        assert_eq!(n(Class::Overview, 1100), 2);
        assert_eq!(n(Class::Overview, 1699), 2);
        assert_eq!(n(Class::Overview, 1700), 3);
        assert_eq!(n(Class::Overview, 2299), 3);
        assert_eq!(n(Class::Overview, 2300), 4);
        assert_eq!(n(Class::Overview, 2900), 5);
        assert_eq!(n(Class::Overview, 3600), 5);
        // settings cards (and the Metrics list): 1 / 2 / 3 / 4
        assert_eq!(n(Class::Settings, 1299), 1);
        assert_eq!(n(Class::Settings, 1300), 2);
        assert_eq!(n(Class::Settings, 1999), 2);
        assert_eq!(n(Class::Settings, 2000), 3);
        assert_eq!(n(Class::Settings, 2700), 4);
        assert_eq!(n(Class::List, 3000), 4);
        assert_eq!(n(Class::List, 1000), 1);
        // the Monitor pages and the Server Room lay themselves out
        assert_eq!(n(Class::Fill, 2000), 1);
        assert_eq!(list_cols(1950, 144), 2); // 1300 DIP at 150 %
        assert_eq!(list_cols(1949, 144), 1);
    }

    /// Wider windows get more columns, never narrower cards than the first
    /// breakpoint of the page gave (text that fit there fits everywhere).
    #[test]
    fn cards_never_get_narrower_than_at_the_first_break() {
        for dpi in [96u32, 120, 144, 192] {
            for (class, first) in [(Class::Overview, SUMMARY_2), (Class::Settings, SETTINGS_2), (Class::List, SETTINGS_2)] {
                let min_at = |d: i32| {
                    let w = sc(d, dpi);
                    let n = card_cols(class, w, dpi);
                    columns(0, w, n, gap(n, dpi)).iter().map(|c| c.1 - c.0).min().unwrap()
                };
                let floor = min_at(first);
                for d in (first..=3600).step_by(2) {
                    assert!(min_at(d) >= floor - 1, "{class:?} {dpi} dpi {d} DIP: {} px < {floor} px", min_at(d));
                }
            }
        }
    }

    /// The window on the owner's PC (3456 x 1424 px, maximized) and every width
    /// to 3600 DIP at 100 / 150 / 200 %: the cards of every grid page reach the
    /// right margin (no empty band past them), start at the left margin and
    /// never overlap.
    #[test]
    fn grid_pages_fill_wide_windows() {
        for dpi in [96u32, 144, 192] {
            // 3456 px client at 100 %, less the expanded pane (296) and the margins (2 x 24)
            for d in (624..=3600).step_by(2).chain([3456 - 16 - 296 - 48]) {
                let avail = sc(d, dpi);
                let (l, r) = (sc(320, dpi), sc(320, dpi) + content_w(Class::Settings, avail, dpi));
                for (class, items) in [(Class::Overview, 5usize), (Class::Settings, 7), (Class::Settings, 12), (Class::Insights, 1), (Class::List, 9)] {
                    let n = card_cols(class, r - l, dpi);
                    let g = gap(n, dpi);
                    let (cells, _) = match class {
                        Class::List => place_down(l, r, n, g, 0, items, 64),
                        Class::Settings => place_cells(l, r, n, g, 0, &vec![64; items], false),
                        _ => place(l, r, n, g, 0, &vec![64; items]),
                    };
                    let ctx = format!("{class:?} {items} cards, {d} DIP at {dpi} dpi");
                    let right = cells.iter().map(|c| c.2).max().unwrap();
                    let left = cells.iter().map(|c| c.0).min().unwrap();
                    assert_eq!(right, r, "{ctx}: right edge");
                    assert_eq!(left, l, "{ctx}: left edge");
                    for (i, a) in cells.iter().enumerate() {
                        assert!(a.2 > a.0, "{ctx}: empty card");
                        for b in &cells[i + 1..] {
                            assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1, "{ctx}: {a:?} overlaps {b:?}");
                        }
                    }
                    // every row is filled edge to edge (a lone summary card spans it);
                    // a short last row of setting cards keeps the cell width of the rows above
                    let mut tops: Vec<i32> = cells.iter().map(|c| c.1).collect();
                    tops.sort_unstable();
                    tops.dedup();
                    let last = tops.last().copied();
                    if class != Class::List {
                        for t in tops {
                            let row: Vec<&Cell> = cells.iter().filter(|c| c.1 == t).collect();
                            if class == Class::Settings && Some(t) == last && row.len() < n {
                                for (c, full) in row.iter().zip(&cells[..n]) {
                                    assert_eq!((c.0, c.2), (full.0, full.2), "{ctx}: last row cell under its column");
                                }
                            } else {
                                assert_eq!(row.iter().map(|c| c.2).max(), Some(r), "{ctx}: row at {t}");
                            }
                        }
                    }
                }
                if let Some((lw, g, rw)) = insight_split(r - l, dpi) {
                    assert_eq!(lw + g + rw, r - l);
                }
            }
        }
    }

    #[test]
    fn ordered_list_fills_columns_top_to_bottom() {
        // 9 metrics in 4 columns: 3 rows, so 3 columns (no empty fourth)
        let (c, bottom) = place_down(0, 1000, 4, 8, 10, 9, 64);
        assert_eq!(c.len(), 9);
        assert_eq!((c[0].0, c[0].1), (0, 10));
        assert_eq!(c[1].0, 0);
        assert_eq!(c[1].1, 10 + 72);
        assert_eq!(c[3].1, 10);
        assert!(c[3].0 > c[2].2);
        assert_eq!(c[8].2, 1000);
        assert_eq!(bottom, 10 + 3 * 72 - 8);
        // one column is the plain list
        let (c, bottom) = place_down(0, 500, 1, 4, 0, 3, 64);
        assert_eq!(c, vec![(0, 0, 500, 64), (0, 68, 500, 132), (0, 136, 500, 200)]);
        assert_eq!(bottom, 200);
        // fewer items than columns share the row
        let (c, _) = place_down(0, 1000, 4, 8, 0, 2, 64);
        assert_eq!((c[0].0, c[1].2), (0, 1000));
        assert_eq!(place_down(0, 1000, 3, 8, 5, 0, 64), (vec![], 5));
    }

    #[test]
    fn breakpoints_are_in_dips_at_every_scale() {
        // 1100 DIP is 1650 px at 150 % and 2200 px at 200 %
        assert_eq!(card_cols(Class::Overview, 1649, 144), 1);
        assert_eq!(card_cols(Class::Overview, 1650, 144), 2);
        assert_eq!(card_cols(Class::Overview, 2199, 192), 1);
        assert_eq!(card_cols(Class::Overview, 2200, 192), 2);
        // 1300 DIP at 125 % is 1625 px
        assert_eq!(card_cols(Class::Settings, 1624, 120), 1);
        assert_eq!(card_cols(Class::Settings, 1625, 120), 2);
    }

    #[test]
    fn columns_tile_the_row() {
        for (w, n, gap) in [(1000, 2, 8), (1001, 2, 8), (1999, 3, 12), (661, 3, 8), (500, 1, 4), (7, 3, 0)] {
            let cols = columns(100, 100 + w, n, gap);
            assert_eq!(cols.len(), n);
            assert_eq!(cols[0].0, 100);
            assert_eq!(cols[n - 1].1, 100 + w);
            for p in cols.windows(2) {
                assert_eq!(p[1].0 - p[0].1, gap);
            }
            let widths: Vec<i32> = cols.iter().map(|c| c.1 - c.0).collect();
            let (lo, hi) = (*widths.iter().min().unwrap(), *widths.iter().max().unwrap());
            assert!(hi - lo <= 1, "columns differ by more than a pixel: {widths:?}");
        }
    }

    #[test]
    fn rows_have_equal_height() {
        // 5 cards in 2 columns: rows (64, 64), (92, 64), (64)
        let (cells, bottom) = place(24, 1024, 2, 8, 0, &[64, 64, 92, 64, 64]);
        assert_eq!(cells.len(), 5);
        let h = |c: &Cell| c.3 - c.1;
        assert_eq!(h(&cells[0]), 64);
        assert_eq!(h(&cells[1]), 64);
        // the shorter card of a row grows to the tallest
        assert_eq!(h(&cells[2]), 92);
        assert_eq!(h(&cells[3]), 92);
        assert_eq!(cells[2].1, cells[3].1);
        assert_eq!(cells[4].1, 64 + 8 + 92 + 8);
        assert_eq!(bottom, cells[4].3);
        // rows are `gap` apart
        assert_eq!(cells[2].1 - cells[0].3, 8);
        // a lone last card spans the row
        assert_eq!((cells[4].0, cells[4].2), (24, 1024));
    }

    #[test]
    fn single_column_stacks_like_before() {
        let (cells, bottom) = place(24, 1024, 1, 4, 10, &[64, 64, 64]);
        assert_eq!(cells[0], (24, 10, 1024, 74));
        assert_eq!(cells[1], (24, 78, 1024, 142));
        assert_eq!(cells[2], (24, 146, 1024, 210));
        assert_eq!(bottom, 210);
        assert_eq!(place(0, 100, 3, 8, 5, &[]), (vec![], 5));
    }

    #[test]
    fn focus_order_is_row_by_row_left_to_right() {
        // items are added to the window in item order, so that order is the Tab order:
        // it must read top to bottom, then left to right inside a row
        for n in 1..=3 {
            let heights: Vec<i32> = (0..11).map(|i| 64 + (i % 3) * 4).collect();
            let (cells, _) = place(24, 2024, n, 8, 0, &heights);
            for p in cells.windows(2) {
                let (a, b) = (p[0], p[1]);
                assert!(b.1 > a.1 || (b.1 == a.1 && b.0 > a.2), "{a:?} then {b:?} is not reading order");
            }
        }
    }

    #[test]
    fn last_odd_card_spans_the_row() {
        let w = |c: &Cell| c.2 - c.0;
        // 2 columns: a card alone in its section, and the odd last card
        let (c, _) = place(0, 1000, 2, 8, 0, &[64]);
        assert_eq!(c, vec![(0, 0, 1000, 64)]);
        let (c, _) = place(0, 1000, 2, 8, 0, &[64, 64, 64]);
        assert_eq!((c[2].0, c[2].2), (0, 1000));
        assert_eq!(w(&c[0]), 496);
        // 3 columns: a last row of 1 spans the row, of 2 splits it in half
        let (c, _) = place(0, 1000, 3, 8, 0, &[92; 4]);
        assert_eq!(c[3], (0, 100, 1000, 192));
        let (c, _) = place(0, 1000, 3, 8, 0, &[92; 5]);
        assert_eq!((c[3].0, c[3].2, c[4].0, c[4].2), (0, 496, 504, 1000));
        // full rows are untouched
        let (c, _) = place(0, 1000, 3, 8, 0, &[92; 6]);
        assert!(c.iter().all(|x| (x.2 - x.0 - 328).abs() <= 1));
        // the shorter last row keeps the row height and the gap
        assert_eq!(c[3].1 - c[0].3, 8);
    }

    /// Settings: a lone (or short) last row keeps the cell width of its
    /// siblings, left-aligned under the columns above, at every width and scale.
    #[test]
    fn lone_last_setting_card_keeps_the_cell_width() {
        let w = |c: &Cell| c.2 - c.0;
        let (c, _) = place_cells(0, 1000, 2, 8, 0, &[64; 3], false);
        assert_eq!(c[2], (0, 72, 496, 136));
        assert_eq!(w(&c[2]), w(&c[0]));
        let (c, _) = place_cells(0, 1000, 3, 8, 0, &[92; 5], false);
        assert_eq!((c[3].0, c[3].2, c[4].0, c[4].2), (c[0].0, c[0].2, c[1].0, c[1].2));
        for dpi in [96u32, 120, 144, 192] {
            for d in (624..=3600).step_by(2) {
                let (l, r) = (sc(24, dpi), sc(24 + d, dpi));
                let n = card_cols(Class::Settings, r - l, dpi);
                let g = gap(n, dpi);
                for items in 1..=13usize {
                    let (cells, _) = place_cells(l, r, n, g, 0, &vec![64; items], false);
                    let cols = columns(l, r, n, g);
                    for (i, c) in cells.iter().enumerate() {
                        assert_eq!((c.0, c.2), cols[i % n], "{d} DIP at {dpi} dpi, {items} cards: card {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn grid_cells_never_overlap() {
        let (cells, _) = place(0, 1000, 3, 8, 0, &[50, 80, 50, 50, 70, 50, 90]);
        for (i, a) in cells.iter().enumerate() {
            for b in &cells[i + 1..] {
                let apart = a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn insights_split_at_1300() {
        assert_eq!(insight_split(1299, 96), None);
        let (l, g, r) = insight_split(1300, 96).unwrap();
        assert_eq!(g, 12);
        assert_eq!(l + g + r, 1300);
        assert_eq!(l, (1300 - 12) * 60 / 100);
        assert!(l > r);
        // 2000 DIP at 200 % is 4000 px
        let (l, g, r) = insight_split(4000, 192).unwrap();
        assert_eq!(l + g + r, 4000);
        assert_eq!(g, 24);
        assert_eq!(insight_split(2599, 192), None);
        assert!(insight_split(2600, 192).is_some());
    }

    #[test]
    fn chart_height_scales_with_the_column_and_is_clamped() {
        assert_eq!(plot_h_dip(100), 160);
        assert_eq!(plot_h_dip(773), 170);
        assert_eq!(plot_h_dip(1000), 220);
        assert_eq!(plot_h_dip(1193), 262);
        assert_eq!(plot_h_dip(3000), 320);
        let mut last = 0;
        for w in (200..2400).step_by(50) {
            let h = plot_h_dip(w);
            assert!((160..=320).contains(&h));
            assert!(h >= last);
            last = h;
        }
    }
}
