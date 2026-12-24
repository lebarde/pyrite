//! The few operations on tables of numbers the map needs, each giving the same bits whatever the number
//! of cores: a row is worked out by one of them alone, and what is summed over rows is summed in
//! blocks of a fixed length (`BLOCK`), then block after block.

use pyrite_geom::parallel;

/// Columns of a working table: the dimensions kept and some more, which make the first ones exact.
pub const WIDE: usize = 80;
/// A row of a working table.
pub type Row = [f64; WIDE];

/// Rows summed together (see the head of the file).
const BLOCK: usize = 512;
/// Rows from which the work is shared out between the cores.
const PARALLEL_ROWS: usize = 256;

/// A table mostly made of zeros: for each row, the columns that aren't and their values.
#[derive(Clone, Debug, Default)]
pub struct Sparse {
    /// Where each row starts in `cells`, and where the last ends.
    starts: Vec<usize>,
    cells: Vec<(u32, f32)>,
    columns: usize,
}

impl Sparse {
    /// A table of these rows, the columns under `columns`.
    pub fn new(rows: impl IntoIterator<Item = Vec<(u32, f32)>>, columns: usize) -> Sparse {
        let mut out = Sparse { starts: vec![0], cells: Vec::new(), columns };
        for row in rows {
            out.cells.extend(row.into_iter().filter(|(c, _)| (*c as usize) < columns));
            out.starts.push(out.cells.len());
        }
        out
    }

    /// How many rows.
    pub fn rows(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// Row `i`.
    pub fn row(&self, i: usize) -> &[(u32, f32)] {
        let ends = self.starts.get(i).zip(self.starts.get(i + 1));
        ends.and_then(|(a, b)| self.cells.get(*a..*b)).unwrap_or(&[])
    }

    /// Rows and columns exchanged.
    pub fn transposed(&self) -> Sparse {
        let mut starts = vec![0usize; self.columns + 1];
        for (c, _) in &self.cells {
            if let Some(n) = starts.get_mut(*c as usize + 1) {
                *n += 1;
            }
        }
        let mut sum = 0;
        for n in &mut starts {
            sum += *n;
            *n = sum;
        }
        let mut next = starts.clone();
        let mut cells = vec![(0u32, 0f32); self.cells.len()];
        for i in 0..self.rows() {
            for &(c, v) in self.row(i) {
                let Some(at) = next.get_mut(c as usize) else { continue };
                if let (Some(cell), Ok(i)) = (cells.get_mut(*at), u32::try_from(i)) {
                    *cell = (i, v);
                }
                *at += 1;
            }
        }
        Sparse { starts, cells, columns: self.rows() }
    }

    /// This table times `right`.
    pub fn times(&self, right: &[Row]) -> Vec<Row> {
        let mut out = vec![[0.0; WIDE]; self.rows()];
        parallel::fill(&mut out, PARALLEL_ROWS, &|from: usize, part: &mut [Row]| {
            for (j, row) in part.iter_mut().enumerate() {
                for &(c, v) in self.row(from + j) {
                    if let Some(r) = right.get(c as usize) {
                        add(row, r, f64::from(v));
                    }
                }
            }
        });
        out
    }
}

/// `to` + `by` × `row`.
#[inline]
fn add(to: &mut Row, row: &Row, by: f64) {
    for (t, r) in to.iter_mut().zip(row) {
        *t += by * r;
    }
}

/// How the columns of a table go together: each one times each other.
pub fn gram(table: &[Row]) -> Vec<Row> {
    let blocks: Vec<&[Row]> = table.chunks(BLOCK).collect();
    let sums = parallel::map_from(&blocks, 2, &|block: &&[Row]| {
        let mut sum = vec![[0.0; WIDE]; WIDE];
        for row in *block {
            for (to, by) in sum.iter_mut().zip(row) {
                if *by != 0.0 {
                    add(to, row, *by);
                }
            }
        }
        sum
    });
    let mut out = vec![[0.0; WIDE]; WIDE];
    for sum in sums {
        for (to, row) in out.iter_mut().zip(&sum) {
            add(to, row, 1.0);
        }
    }
    out
}

/// Each row of `table` times the square table `by`.
pub fn turned(table: &[Row], by: &[Row]) -> Vec<Row> {
    let mut out = vec![[0.0; WIDE]; table.len()];
    parallel::fill(&mut out, PARALLEL_ROWS, &|from: usize, part: &mut [Row]| {
        for (to, row) in part.iter_mut().zip(table.iter().skip(from)) {
            for (v, b) in row.iter().zip(by) {
                if *v != 0.0 {
                    add(to, b, *v);
                }
            }
        }
    });
    out
}

/// The directions a symmetric table stretches (its eigenvectors, in the columns of the answer) and by
/// how much, the most first. Jacobi's method: slow for a big table, exact and simple for one this
/// small.
pub fn stretches(table: &[Row]) -> (Vec<Row>, Row) {
    let mut a = table.to_vec();
    let mut v: Vec<Row> = (0..WIDE).map(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 })).collect();
    let at = |a: &[Row], i: usize, j: usize| a.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0);
    let whole: f64 = a.iter().flatten().map(|x| x * x).sum();
    for _ in 0..MAX_SWEEPS {
        let mut off = 0.0;
        for p in 0..WIDE {
            for q in p + 1..WIDE {
                let apq = at(&a, p, q);
                off += apq * apq;
                if apq * apq <= whole * 1e-34 {
                    continue;
                }
                let theta = (at(&a, q, q) - at(&a, p, p)) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let turn = Turn { p, q, c, s: t * c };
                turn.columns(&mut a);
                turn.rows(&mut a);
                turn.columns(&mut v);
            }
        }
        if off <= whole * 1e-26 {
            break;
        }
    }
    let sizes: Vec<f64> = (0..WIDE).map(|i| at(&a, i, i).max(0.0)).collect();
    let mut order: Vec<usize> = (0..WIDE).collect();
    let size = |i: &usize| sizes.get(*i).copied().unwrap_or(0.0);
    order.sort_by(|i, j| size(j).total_cmp(&size(i)).then(i.cmp(j)));
    let sorted =
        |row: &Row| -> Row { std::array::from_fn(|k| order.get(k).and_then(|i| row.get(*i)).copied().unwrap_or(0.0)) };
    (v.iter().map(sorted).collect(), std::array::from_fn(|k| order.get(k).map_or(0.0, size)))
}

/// Most passes of Jacobi's method (it takes some ten).
const MAX_SWEEPS: usize = 40;

/// A rotation of two axes, `p` and `q`, by an angle of cosine `c` and sine `s`.
struct Turn {
    p: usize,
    q: usize,
    c: f64,
    s: f64,
}

impl Turn {
    fn pair(&self, x: f64, y: f64) -> (f64, f64) {
        (self.c * x - self.s * y, self.s * x + self.c * y)
    }

    fn columns(&self, table: &mut [Row]) {
        for row in table {
            let (Some(&x), Some(&y)) = (row.get(self.p), row.get(self.q)) else { continue };
            let (x, y) = self.pair(x, y);
            if let Some(c) = row.get_mut(self.p) {
                *c = x;
            }
            if let Some(c) = row.get_mut(self.q) {
                *c = y;
            }
        }
    }

    fn rows(&self, table: &mut [Row]) {
        // `p` < `q`: the two rows are in two parts of the table.
        let Some((before, after)) = table.split_at_mut_checked(self.q) else { return };
        let (Some(a), Some(b)) = (before.get_mut(self.p), after.first_mut()) else { return };
        for (x, y) in a.iter_mut().zip(b) {
            (*x, *y) = self.pair(*x, *y);
        }
    }
}

/// `table` with its columns made square to one another and of length 1; those that say nothing more
/// than the others become zeros.
pub fn squared(table: &[Row]) -> Vec<Row> {
    let (mut turn, sizes) = stretches(&gram(table));
    let most = sizes.first().copied().unwrap_or(0.0);
    for row in &mut turn {
        for (v, size) in row.iter_mut().zip(&sizes) {
            *v = if *size > most * 1e-12 && *size > 0.0 { *v / size.sqrt() } else { 0.0 };
        }
    }
    turned(table, &turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(rows: usize) -> Vec<Row> {
        let number = |i: usize, j: usize| (crate::words::mix((i * WIDE + j) as u64) % 2000) as f64 / 1000.0 - 1.0;
        (0..rows).map(|i| std::array::from_fn(|j| number(i, j))).collect()
    }

    #[test]
    fn squared_columns_are_square_and_of_length_one() {
        let g = gram(&squared(&some(700)));
        for (i, row) in g.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((v - want).abs() < 1e-9, "{i} {j} {v}");
            }
        }
        // Fewer rows than columns: the columns left over are zeros, not noise.
        let few = gram(&squared(&some(5)));
        let ones = few.iter().enumerate().filter(|(i, r)| (r[*i] - 1.0).abs() < 1e-9).count();
        assert_eq!(ones, 5);
        assert!(squared(&[]).is_empty());
    }

    #[test]
    fn stretches_are_those_of_the_table() {
        let g = gram(&some(300));
        let (v, sizes) = stretches(&g);
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]));
        // g × v = v × size, for the first.
        for (row, to) in g.iter().zip(&v) {
            let got: f64 = row.iter().zip(&v).map(|(a, r)| a * r[0]).sum();
            assert!((got - to[0] * sizes[0]).abs() < 1e-6 * sizes[0]);
        }
    }

    #[test]
    fn a_table_times_another_is_what_it_says() {
        let s = Sparse::new([vec![(0, 2.0), (2, 1.0)], vec![], vec![(1, 3.0), (9, 1.0)]], 3);
        let right = some(3);
        let got = s.times(&right);
        assert_eq!(got[0][5], 2.0 * right[0][5] + right[2][5]);
        assert_eq!(got[1][5], 0.0);
        assert_eq!(got[2][5], 3.0 * right[1][5]);
        let t = s.transposed();
        assert_eq!((t.rows(), t.row(0), t.row(1), t.row(2)), (3, &[(0, 2.0)][..], &[(2, 3.0)][..], &[(0, 1.0)][..]));
    }
}
