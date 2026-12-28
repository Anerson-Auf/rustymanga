use super::*;

pub(super) const MAX_COVERS: usize = 48;

pub(super) struct Grid {
    pub columns: usize,
    pub size: f32,
    pub capacity: usize,
}

impl Grid {
    pub fn fit(width: f32, height: f32, dense: bool) -> Self {
        let pitch = if dense { 127. } else { 161. };
        let columns = ((width - 30.) / pitch).floor().clamp(3., 12.) as usize;
        let size = ((width - 52. - 14. * (columns - 1) as f32) / columns as f32).floor();
        // Keep the partially visible row populated too, with a bound on live cover textures.
        let rows = (height / (size * 1.43 + 83.)).ceil() as usize;
        Self {
            columns,
            size,
            capacity: columns * rows.clamp(2, MAX_COVERS / columns),
        }
    }
}

impl Shell {
    pub(super) fn fit_grid(&mut self, width: f32, height: f32, cx: &mut Cx) -> Grid {
        // The tab strip changes the scrollable viewport, not catalog page boundaries.
        let header = if width < 966. { 230. } else { 190. };
        let grid = Grid::fit(width, height - header, self.library.collection.dense);
        if self.active.is_none()
            && self.per_page != grid.capacity
            && !matches!(
                self.section,
                Section::Home | Section::Downloads | Section::Sources
            )
            && !(self.section == Section::Picks && self.books.personal.overview())
        {
            self.per_page = grid.capacity;
            self.offset = self.offset / self.per_page * self.per_page;
            self.resize_covers(cx);
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::Grid;
    #[test]
    fn fills_rows_at_common_sizes() {
        let wide = Grid::fit(1920., 797., false);
        assert_eq!((wide.columns, wide.capacity), (11, 33));
        for w in [560., 600., 1152., 1366., 1920., 2560., 3840.] {
            for dense in [true, false] {
                for h in [220., 520., 796., 1440., 2160.] {
                    let grid = Grid::fit(w, h, dense);
                    assert_eq!(grid.capacity % grid.columns, 0);
                    assert!(grid.capacity <= 48);
                    assert!(
                        grid.size * grid.columns as f32 + 14. * (grid.columns - 1) as f32
                            <= w - 40.
                    );
                }
            }
        }
    }
}
