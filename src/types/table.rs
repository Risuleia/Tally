pub struct TableState<C: ColumnSpec, const N: usize> {
    pub cols: TableColumns<C, N>,
    pub sort: TableSort<C>,
}

impl<C: ColumnSpec, const N: usize> TableState<C, N> {
    pub fn new(default_mask: u16, default_sort: C) -> Self {
        Self {
            cols: TableColumns::new(default_mask),
            sort: TableSort::new(default_sort, default_sort.default_sort_dir()),
        }
    }
}

pub trait ColumnSpec: Copy + Eq + 'static {
    const ALL: &'static [Self];
    const LOCKED: Self;

    fn index(self) -> usize;
    fn label(self) -> &'static str;
    fn default_width(self) -> f32;
    fn min_width(self) -> f32;
    fn fixed_width(self) -> Option<f32> {
        None
    }

    #[inline]
    fn bit(self) -> u16 {
        1u16 << self.index()
    }

    fn default_sort_dir(self) -> SortDir {
        SortDir::Asc
    }
}

pub struct TableColumns<C: ColumnSpec, const N: usize> {
    pub mask: u16,
    pub widths: [f32; N],
    pub resizing: Option<(C, f32, f32)>,
}

impl<C: ColumnSpec, const N: usize> TableColumns<C, N> {
    pub fn new(default_mask: u16) -> Self {
        let mut widths = [0.0; N];
        for &col in C::ALL {
            widths[col.index()] = col.fixed_width().unwrap_or_else(|| col.default_width());
        }
        Self { mask: default_mask, widths, resizing: None }
    }

    #[inline]
    pub fn width(&self, col: C) -> f32 {
        col.fixed_width().unwrap_or(self.widths[col.index()])
    }

    pub fn active(&self) -> Vec<C> {
        C::ALL.iter().copied().filter(|&c| (self.mask & c.bit()) != 0).collect()
    }

    pub fn toggle(&mut self, col: C) {
        if col != C::LOCKED {
            self.mask ^= col.bit();
        }
    }

    pub fn begin_resize(&mut self, col: C, start_x: f32) {
        if col.fixed_width().is_none() {
            self.resizing = Some((col, start_x, self.width(col)));
        }
    }

    pub fn update_resize(&mut self, x: f32) -> bool {
        let Some((col, start_x, start_w)) = self.resizing else {
            return false;
        };
        let next = (start_w + (x - start_x)).max(col.min_width());
        let slot = &mut self.widths[col.index()];
        if (*slot - next).abs() < 0.01 {
            return false;
        }
        *slot = next;
        true
    }

    pub fn end_resize(&mut self) -> bool {
        self.resizing.take().is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSort<S> {
    pub by: S,
    pub dir: SortDir,
}

impl<S: Copy + Eq + ColumnSpec> TableSort<S> {
    pub const fn new(by: S, dir: SortDir) -> Self {
        Self { by, dir }
    }

    pub fn select(&mut self, next: S, default_dir: SortDir) {
        if self.by == next {
            self.dir = self.dir.toggle();
        } else {
            self.by = next;
            self.dir = default_dir;
        }
    }

    pub fn toggle(&mut self, col: S) -> SortDir {
        if self.by == col {
            self.dir = self.dir.toggle();
        } else {
            self.by = col;
            self.dir = col.default_sort_dir();
        }

        self.dir
    }
}
