//! Scanline flood fill on a blocked mask, 4-connected, recording the filled runs (`src/geometry/flood.ts`).

/// What a flood fill found.
#[derive(Debug, Clone, PartialEq)]
pub struct FloodResult {
    /// 1 where filled.
    pub mark: Vec<u8>,
    /// Filled runs as flat `y, x0, x1` triples (x1 inclusive), exactly `span_count` of them.
    pub spans: Vec<i32>,
    /// How many runs.
    pub span_count: usize,
    /// Number of filled pixels.
    pub count: usize,
    /// True when the fill reached the first or last row or column.
    pub touches_edge: bool,
}

/// Fills from (sx, sy) through every pixel where `blocked` is 0. The start must be free.
pub fn flood_spans(blocked: &[u8], w: usize, h: usize, sx: i64, sy: i64) -> FloodResult {
    let mut mark = vec![0u8; w * h];
    let mut spans: Vec<i32> = Vec::new();
    let mut count = 0usize;
    let mut touches_edge = false;
    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 || blocked[sy as usize * w + sx as usize] != 0 {
        return FloodResult { mark, spans, span_count: 0, count, touches_edge };
    }
    let mut stack: Vec<(usize, usize)> = vec![(sx as usize, sy as usize)];
    while let Some((x, y)) = stack.pop() {
        let row = y * w;
        if blocked[row + x] != 0 || mark[row + x] != 0 {
            continue;
        }
        let mut a = x;
        while a > 0 && blocked[row + a - 1] == 0 && mark[row + a - 1] == 0 {
            a -= 1;
        }
        let mut b = x;
        while b < w - 1 && blocked[row + b + 1] == 0 && mark[row + b + 1] == 0 {
            b += 1;
        }
        mark[row + a..row + b + 1].fill(1);
        count += b - a + 1;
        spans.extend([y as i32, a as i32, b as i32]);
        if a == 0 || b == w - 1 || y == 0 || y == h - 1 {
            touches_edge = true;
        }
        for dir in [-1i64, 1] {
            let ny = y as i64 + dir;
            if ny < 0 || ny >= h as i64 {
                continue;
            }
            let nrow = ny as usize * w;
            let mut in_run = false;
            for xx in a..=b {
                let free = blocked[nrow + xx] == 0 && mark[nrow + xx] == 0;
                if free && !in_run {
                    stack.push((xx, ny as usize));
                    in_run = true;
                } else if !free {
                    in_run = false;
                }
            }
        }
    }
    let span_count = spans.len() / 3;
    FloodResult { mark, spans, span_count, count, touches_edge }
}
