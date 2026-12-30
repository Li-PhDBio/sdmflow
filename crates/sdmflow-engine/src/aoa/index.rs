//! Median-split k-d tree. A same-fold subtree is invisible during the training
//! query, but every point remains available to new data and density queries.
use super::{squared, Point};

const LEAF: usize = 16;

pub(super) fn build(points: &mut [Point], axis: usize, width: usize) {
    let middle = points.len() / 2;
    if points.len() > LEAF {
        let (left, _, right) =
            points.select_nth_unstable_by(middle, |a, b| a.x[axis].total_cmp(&b.x[axis]));
        let next = (axis + 1) % width;
        build(left, next, width);
        build(right, next, width);
    }
    let id = points[middle].fold;
    points[middle].uniform = points.iter().all(|p| p.fold == id);
}

struct Query<'a> {
    target: &'a [f64],
    excluded: Option<usize>,
    radius: Option<super::Neighborhood>,
    best2: f64,
    count: usize,
}

impl Query<'_> {
    fn consider(&mut self, point: &Point) {
        if self.excluded == Some(point.fold) {
            return;
        }
        let d2 = squared(&point.x, self.target);
        self.best2 = self.best2.min(d2);
        if self.radius.is_some_and(|r| r.includes(d2.sqrt())) {
            self.count += 1;
        }
    }

    fn visit(&mut self, points: &[Point], axis: usize) {
        if self.best2 == 0. && self.radius.is_none() {
            return;
        }
        let mid = points.len() / 2;
        let point = &points[mid];
        if point.uniform && self.excluded == Some(point.fold) {
            return;
        }
        if points.len() <= LEAF {
            for p in points {
                self.consider(p);
            }
            return;
        }
        self.consider(point);
        let delta = self.target[axis] - point.x[axis];
        let left = &points[..mid];
        let right = &points[mid + 1..];
        let (near, far) = if delta < 0. {
            (left, right)
        } else {
            (right, left)
        };
        let next = (axis + 1) % self.target.len();
        self.visit(near, next);
        if delta * delta < self.best2 || self.radius.is_some_and(|r| r.includes(delta.abs())) {
            self.visit(far, next);
        }
    }
}

pub(super) fn query(
    points: &[Point],
    x: &[f64],
    excluded: Option<usize>,
    radius: Option<super::Neighborhood>,
) -> (f64, usize) {
    let mut query = Query {
        target: x,
        excluded,
        radius,
        best2: f64::INFINITY,
        count: 0,
    };
    query.visit(points, 0);
    (query.best2.sqrt(), query.count)
}
