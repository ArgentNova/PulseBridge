use super::*;
impl Sheet<'_> {
    pub(super) unsafe fn chart(
        &mut self,
        [x, y, w, h]: Box4,
        title: &str,
        unit: &str,
        value: impl Fn(&Bucket) -> Option<f64>,
    ) {
        let m = &self.app.monitor;
        let ui = &m.window;
        let t = now();
        let duration = [m.started.elapsed().as_secs().max(1), DAY, 7 * DAY][ui.range]
            .min(m.store.settings.keep.seconds());
        let series: Vec<_> = m
            .store
            .series
            .iter()
            .filter(|b| {
                (ui.range != 0 || b.current)
                    && b.at <= t
                    && t - b.at <= duration
                    && t - b.at < m.store.settings.keep.seconds()
            })
            .filter_map(|b| {
                value(b)
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .map(|v| (b.at, v))
            })
            .collect();
        self.panel([x, y, w, h], self.soft);
        self.text(
            [x + 15, y + 7, w - 125, 35],
            &format!("{title}（{unit}）"),
            16,
            self.ink,
            true,
        );
        self.button(
            [x + w - 104, y + 9, 94, 32],
            if ui.zero { "自适应" } else { "从零显示" },
            Axis,
        );
        let range = ["本次监控", "近 24 小时", "近 7 天"][ui.range];
        if m.store.settings.keep != Keep::Session {
            self.button([x + 9, y + h - 43, 112, 34], &format!("{range}  ›"), Range);
        } else {
            self.text([x + 15, y + h - 43, 100, 34], range, 14, self.muted, false);
        }
        self.right(
            [x + 123, y + h - 43, w - 138, 34],
            if ui.zero {
                "纵轴从零"
            } else {
                "纵轴自适应"
            },
            self.muted,
        );
        let Some(&(peak_at, peak)) = series.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
            self.text(
                [x + 20, y + 50, w - 40, h - 100],
                "此时段暂无可用数据",
                14,
                self.muted,
                false,
            );
            return;
        };
        let min = series.iter().fold(peak, |a, p| a.min(p.1));
        let resolution = match unit {
            "个" => 1.,
            "%" => 0.01,
            _ => 0.1,
        };
        let (lo, hi) = bounds(min, peak, ui.zero, resolution);
        let left = x + 69;
        let right = x + w - 22;
        let top = y + 71;
        let bottom = y + h - 84;
        let precision = match unit {
            "个" => 0,
            "%" => 2,
            _ => 1,
        };
        for i in 0..=3 {
            let py = bottom - (bottom - top) * i / 3;
            let tick = lo + (hi - lo) * f64::from(i) / 3.;
            self.g.line(
                &[(left as f32, py as f32), (right as f32, py as f32)],
                1.,
                self.base,
            );
            self.right(
                [x + 3, py - 12, 59, 24],
                &format!("{tick:.precision$}"),
                self.muted,
            );
        }
        let px = |at| right as f32 - (right - left) as f32 * (t - at) as f32 / duration as f32;
        let py = |v| bottom as f32 - (bottom - top) as f32 * ((v - lo) / (hi - lo)) as f32;
        let mut last = None;
        for (at, v) in series {
            let point = (px(at), py(v));
            if let Some((prev, p)) = last {
                if at >= prev && at - prev < 600 {
                    self.g.line(&[p, point], 2., self.accent);
                }
            }
            self.g.dot(point.0, point.1, 3., self.accent, 1.);
            last = Some((at, point));
        }
        let label_x = (px(peak_at) as i32 - 49).clamp(left, right - 98);
        self.app.text(
            self.dc,
            self.app.rect(label_x, py(peak) as i32 - 27, 98, 22),
            &format!("{peak:.precision$} {unit}"),
            (13, self.accent, true),
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
        );
        self.text(
            [left - 10, bottom + 7, 131, 25],
            &age(t, t.saturating_sub(duration)),
            13,
            self.muted,
            false,
        );
        self.right([right - 65, bottom + 7, 65, 25], "现在", self.muted);
    }
}

// Three equal intervals; keep distinct labels even for a single constant value.
fn bounds(min: f64, max: f64, zero: bool, resolution: f64) -> (f64, f64) {
    let pad = ((max - min) * 0.15).max(resolution);
    let low = if zero { 0. } else { (min - pad).max(0.) };
    let target = ((max + pad - low) / 3.).max(resolution);
    let magnitude = 10_f64.powf(target.log10().floor());
    let step = [1., 2., 5., 10.]
        .into_iter()
        .map(|v| v * magnitude)
        .find(|&v| v >= target)
        .unwrap_or(target);
    let mut lo = (low / step).floor() * step;
    if lo + 3. * step < max {
        lo = (low / resolution).floor() * resolution;
    }
    (lo, lo + 3. * step)
}

#[test]
fn adaptive_and_zero_based_axes_cover_the_samples() {
    for (low, high, unit) in [
        (0., 0., 0.01),
        (0.01, 0.03, 0.01),
        (250., 250., 1.),
        (119.8, 124.8, 0.1),
    ] {
        for zero in [false, true] {
            let (a, b) = bounds(low, high, zero, unit);
            assert!(a >= 0. && a <= low && b >= high && b > a);
            if zero {
                assert_eq!(a, 0.);
            } else if low > 100. {
                assert!(a > 100.);
            }
        }
    }
}
